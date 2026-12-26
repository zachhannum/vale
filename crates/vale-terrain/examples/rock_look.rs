use std::f64::consts::{FRAC_PI_2, TAU};
use std::path::PathBuf;

use image::{Rgb, RgbImage};
use vale_terrain::{
    CELL, CoarseHeights, Elevation, FOLDS_EROSION, FOLDS_FOLD_M, FOLDS_HEIGHT_M, FOLDS_INTENSITY,
    FOLDS_LENGTH, FoldsSpec, FoldsStroke, Heightmap, MEET, REPEAT, SET, Window, ErodeBrush, Erosion, WindowHeights, face_dir, unwarp,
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

const LAYERS: [[[f64; 3]; 8]; 2] = [
    [[250.0, 228.0, 160.0], [120.0, 200.0, 235.0], [244.0, 185.0, 105.0], [65.0, 150.0, 215.0],
     [226.0, 135.0, 85.0], [70.0, 105.0, 190.0], [188.0, 95.0, 75.0], [105.0, 85.0, 160.0]],
    [[235.0, 215.0, 235.0], [60.0, 160.0, 90.0], [230.0, 165.0, 210.0], [30.0, 130.0, 100.0],
     [215.0, 120.0, 180.0], [20.0, 100.0, 80.0], [170.0, 80.0, 140.0], [15.0, 70.0, 60.0]],
];
const PLAIN: [f64; 3] = [176.0, 176.0, 170.0];


use std::sync::atomic::Ordering::Relaxed;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let text = |key: &str| args.iter().find_map(|a| a.strip_prefix(key)?.strip_prefix('='));
    let value = |key: &str, other: f64| text(key).and_then(|v| v.parse().ok()).unwrap_or(other);
    let seed = value("seed", 1.0) as u64;
    let radius = value("radius", BASE_RADIUS);
    let scale = radius / BASE_RADIUS;
    CELL.store(value("cell", 1.0) as usize, Relaxed);
    MEET.store(value("meet", 0.0) as usize, Relaxed);
    REPEAT.store(value("repeat", 0.0) > 0.0, Relaxed);
    // The distance between two strokes with two sets, in radii. 0: one stroke.
    let apart = value("apart", 0.0);
    let rounds = value("rounds", 0.0) as usize;
    let uplift = value("uplift", 1200.0);
    // The rounds of erosion over the whole picture after the strokes.
    let cuts = value("cuts", 0.0) as usize;
    let rate = value("rate", 6.0);
    let side = |base: f64| ((base * scale) as usize, ((base + 2.0 * PAD) * scale) as usize);
    let ((w, all_w), (h, all_h)) = (side(WIDE), side(HIGH));
    let frame = Frame {
        x0: (N / 2) as i64 - (all_w / 2) as i64,
        y0: (N / 2) as i64 - (all_h / 2) as i64,
        scale,
    };
    let e = Elevation::default();
    let mut map = Heightmap::new(N, e.level(300.0));
    for y in 0..all_h {
        for x in 0..all_w {
            let (px, py) = (frame.x0 as usize + x, frame.y0 as usize + y);
            let (u, v) = (x as f64 / scale, y as f64 / scale);
            map.set(0, px, py, e.level(ground_m(u, v, seed)));
        }
    }
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/rock-look");
    std::fs::create_dir_all(&out).unwrap();
    let name = text("name").unwrap_or("look");
    let first = [frame.x0, frame.y0].map(|p| (p + (PAD * scale) as i64) as usize);
    let spec = |seed: u64| FoldsSpec {
        radius: radius * FRAC_PI_2 / N as f64,
        intensity: value("intensity", FOLDS_INTENSITY),
        length: value("length", FOLDS_LENGTH),
        skew: 0.0,
        height_m: value("height", FOLDS_HEIGHT_M),
        fold_m: value("fold", FOLDS_FOLD_M),
        erosion: value("erosion", FOLDS_EROSION),
        seed: seed as u32,
        limits: Default::default(),
        rain: Default::default(),
        channel: Default::default(),
    };
    let lines: Vec<Vec<(f64, f64)>> = if apart > 0.0 {
        [-0.5, 0.5].iter().map(|s| {
            pen(seed).iter().map(|&(x, y)| (x, y + s * apart * BASE_RADIUS)).collect()
        }).collect()
    } else {
        vec![pen(seed)]
    };
    for (k, line) in lines.iter().enumerate() {
        SET.store(k, Relaxed);
        let mut stroke = FoldsStroke::new(spec(seed + 50 * k as u64), map.snapshot(), CoarseHeights::new(&map));
        let run = |stroke: &mut FoldsStroke, map: &mut Heightmap| {
            while let Some(parts) = stroke.step() {
                for (face, rect, levels) in parts {
                    map.store_rect(face, rect, &levels);
                }
            }
        };
        for &(x, y) in line {
            stroke.push(frame.dir(x, y));
            run(&mut stroke, &mut map);
        }
        stroke.end();
        run(&mut stroke, &mut map);
        map.set_rock(stroke.rock());
    }
    let save = |map: &Heightmap, part: &str| {
        let meters = |x: usize, y: usize| e.meters(map.get(0, (first[0] + x.min(w - 1)) as i64, (first[1] + y.min(h - 1)) as i64));
        let relief = 9.0 / 2440.0;
        let rock = map.rock();
        let texel = |i: usize| unwarp((i as f64 + 0.5) / N as f64 * 2.0 - 1.0);
        let picture = |rocky: bool| RgbImage::from_fn(w as u32, h as u32, |x, y| {
            let (x, y) = (x as usize, y as usize);
            let at = |x: usize, y: usize| meters(x, y).max(0.0);
            let gx = (at(x + 1, y) - at(x.saturating_sub(1), y)) * relief;
            let gy = (at(x, y + 1) - at(x, y.saturating_sub(1))) * relief;
            let light = ((0.55 * gx + 0.55 * gy + 0.63) / (1.0 + gx * gx + gy * gy).sqrt()).clamp(0.0, 1.0);
            let m = meters(x, y);
            let c = if !rocky {
                topo(m).map(|c| c * (1.0 + 0.8 * (light - 0.63)))
            } else if m <= 0.0 {
                SEA
            } else {
                let dir = face_dir(0, texel(first[0] + x), texel(first[1] + y));
                let shade = 1.0 + 0.45 * (light * 1.05 - 0.66);
                rock.look(dir, m).map_or(PLAIN, |([a, b], t)| {
                    let color = |(col, k): (u8, usize)| LAYERS[col as usize][k];
                    std::array::from_fn(|c| color(a)[c] * (1.0 - t) + color(b)[c] * t)
                }).map(|c| c * shade)
            };
            Rgb(c.map(|c| c.clamp(0.0, 255.0) as u8))
        });
        picture(false).save(out.join(format!("{name}-{seed}-{part}-shade.png"))).unwrap();
        picture(true).save(out.join(format!("{name}-{seed}-{part}-rock.png"))).unwrap();
        let (mut deep, mut count, mut most) = (0, 0, 0.0f64);
        for y in (0..h).step_by(4) {
            for x in (0..w).step_by(4) {
                let dir = face_dir(0, texel(first[0] + x), texel(first[1] + y));
                if let Some(d) = rock.depth(dir, meters(x, y)) {
                    count += 1;
                    deep += usize::from(d > 3300.0);
                    most = most.max(d);
                }
            }
        }
        println!("{name}-{seed}-{part}: {} blocks, {:.0}% of the rock below 3300 m, most {most:.0} m", rock.blocks(), 100.0 * deep as f64 / count.max(1) as f64);
    };
    save(&map, "0");
    // The rise of a round: smooth, and highest along the pen line.
    let near = |x: f64, y: f64, wide: f64| {
        let d = lines.iter().flatten().step_by(8)
            .map(|p| (p.0 - x).hypot(p.1 - y)).fold(f64::MAX, f64::min) / BASE_RADIUS;
        let t = (1.0 - d / wide).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let cut = |map: &mut Heightmap, count: usize, seed: u32| {
        if count == 0 { return; }
        let cells = 1024.min(all_w.min(all_h) / 2 * 2);
        let cell = if radius > 64.0 { 2 } else { 1 };
        let middle = frame.dir(PAD + WIDE / 2.0, PAD + HIGH / 2.0);
        let cells = (cells / cell).max(512);
        let window = Window::centered(middle, N, cell, cells);
        let mut erosion = Erosion::window_alone(&WindowHeights::new(map, window));
        erosion.set_branching(seed, 0.5);
        erosion.set_rock(Some(map.rock().clone()));
        let brushes: Vec<ErodeBrush> = lines.iter().flatten().step_by(20).map(|&(x, y)| ErodeBrush {
            center: frame.dir(x, y),
            radius: 1.25 * radius * FRAC_PI_2 / N as f64,
            hardness: 0.4,
            flow: 1.0,
        }).collect();
        for _ in 0..count {
            let step = erosion.steps(&brushes, rate, 2);
            map.erode(&step);
        }
    };
    if cuts > 0 {
        cut(&mut map, cuts, seed as u32);
        save(&map, "cut");
    }
    for round in 1..=rounds {
        let up = |x: f64, y: f64| uplift * near(x, y, 1.3);
        for y in 0..all_h {
            for x in 0..all_w {
                let r = up(x as f64 / scale, y as f64 / scale);
                if r > 0.0 {
                    let (px, py) = (frame.x0 as usize + x, frame.y0 as usize + y);
                    let m = e.meters(map.get(0, px as i64, py as i64)) + r;
                    map.set(0, px, py, e.level(m));
                }
            }
        }
        let mut rock = map.rock().clone();
        rock.lift(|dir| frame.place(dir).map_or(0.0, |(x, y)| up(x, y)));
        map.set_rock(rock);
        cut(&mut map, value("roundcuts", 6.0) as usize, seed as u32);
        save(&map, &format!("r{round}"));
    }
}
