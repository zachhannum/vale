//! The panels of a folds stroke with the rock stacks and with the first model of
//! the folded rock. `folds_stack_sheet.py` beside it makes the sheets.
//!
//! ```sh
//! cargo run --release -p vale-terrain --example folds_stack -- MODEL SEED [ranges] [plain]
//! ```
//!
//! MODEL is `old` or `stack`. With `ranges`, two Range strokes are there before the
//! folds. With `plain`, the panels are of the ground before the folds. The panels go to
//! `target/folds-stack`.

use std::f64::consts::{FRAC_PI_2, TAU};

use image::{Rgb, RgbImage};
use vale_terrain::{
    CoarseHeights, Elevation, Erosion, FACES, FOLDS_EROSION, FOLDS_FOLD_M, FOLDS_HEIGHT_M,
    FOLDS_INTENSITY, FOLDS_LENGTH, FoldsSpec, FoldsStroke, Heightmap, Limits, Mode,
    ROCK_STACK_COLORS, RangeLine, RangeSpec, Window, WindowHeights, erode_range, face_dir, unwarp,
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

/// The color of each layer: hard rock is blue, and soft rock is yellow to
/// red.
const LAYERS: [[f64; 3]; 8] = [
    [250.0, 228.0, 160.0],
    [120.0, 200.0, 235.0],
    [244.0, 185.0, 105.0],
    [65.0, 150.0, 215.0],
    [226.0, 135.0, 85.0],
    [70.0, 105.0, 190.0],
    [188.0, 95.0, 75.0],
    [105.0, 85.0, 160.0],
];
const PLAIN: [f64; 3] = [176.0, 176.0, 170.0];

const SEA: [f64; 3] = [120.0, 160.0, 200.0];
const SKY: [f64; 3] = [238.0, 243.0, 248.0];
/// The highest place of a cut, in meters.
const HIGHEST: f64 = 2000.0;

/// The color of the relief, from green lowland to white peaks.
fn topo(m: f64) -> [f64; 3] {
    const RAMP: [(f64, [f64; 3]); 7] = [
        (0.0, [112.0, 160.0, 104.0]),
        (300.0, [160.0, 186.0, 120.0]),
        (700.0, [214.0, 204.0, 146.0]),
        (1200.0, [204.0, 170.0, 118.0]),
        (1800.0, [170.0, 128.0, 94.0]),
        (2500.0, [146.0, 112.0, 96.0]),
        (3500.0, [244.0, 242.0, 240.0]),
    ];
    if m <= 0.0 {
        return SEA;
    }
    let k = RAMP.partition_point(|s| s.0 <= m).clamp(1, 6);
    let ((from, a), (to, b)) = (RAMP[k - 1], RAMP[k]);
    let t = ((m - from) / (to - from)).clamp(0.0, 1.0);
    std::array::from_fn(|c| a[c] + (b[c] - a[c]) * t)
}

/// Paints a range with the erosion of the brush. The points are in the frame.
fn paint_range(map: &mut Heightmap, frame: &Frame, points: &[(f64, f64)], seed: u64) {
    let radius = 45.0 * FRAC_PI_2 / N as f64;
    let spec = RangeSpec {
        radius,
        height: 1800.0 / map.elevation().meters_per_level(),
        spacing: 14.0 * FRAC_PI_2 / N as f64,
        seed: seed as u32,
        limits: Limits::default(),
    };
    let ground = map.snapshot();
    let mut line = RangeLine::new(spec, N);
    map.begin_stroke_as(Mode::Range, seed);
    let mut from = 0;
    for &(x, y) in points {
        line.push(frame.dir(x, y), 1.0);
        let plan = line.plan(from);
        map.range(&plan);
        from = plan.end;
    }
    let middle = points[points.len() / 2];
    let window = Window::centered(frame.dir(middle.0, middle.1), N, 1, 1024);
    let mut erosion = Erosion::window_alone(&WindowHeights::new(&ground, window));
    erosion.set_branching(seed as u32, 0.0);
    let (mut u, mut steps) = (0.0, Vec::new());
    while u < line.length() {
        let to = (u + radius).min(line.length());
        steps.push(erode_range(&mut erosion, &line, u..to, 0.5));
        u = to;
    }
    for step in &steps {
        map.erode(step);
    }
    map.end_stroke();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let stacks = match args.first().map(String::as_str) {
        Some("stack") => true,
        Some("old") => false,
        _ => panic!("the model is old or stack"),
    };
    let seed: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    let (w, h) = (WIDE as usize, HIGH as usize);
    let (all_w, all_h) = ((WIDE + 2.0 * PAD) as usize, (HIGH + 2.0 * PAD) as usize);
    let frame = Frame {
        x0: (N / 2) as i64 - (all_w / 2) as i64,
        y0: (N / 2) as i64 - (all_h / 2) as i64,
        scale: 1.0,
    };
    let e = Elevation::default();
    let mut map = Heightmap::new(N, e.level(300.0));
    const TILE: usize = 64;
    for face in 0..FACES {
        for i in 0..(N / TILE).pow(2) {
            let (tx, ty) = (i % (N / TILE) * TILE, i / (N / TILE) * TILE);
            let near = frame
                .place(map.texel_dir(face, tx + TILE / 2, ty + TILE / 2))
                .is_some_and(|(x, y)| {
                    let inside = |p: f64, side: f64| p > -70.0 && p < side + 2.0 * PAD + 70.0;
                    inside(x, WIDE) && inside(y, HIGH)
                });
            if !near {
                continue;
            }
            for (x, y) in (0..TILE * TILE).map(|k| (tx + k % TILE, ty + k / TILE)) {
                let (px, py) = frame.place(map.texel_dir(face, x, y)).unwrap();
                map.set(face, x, y, e.level(ground_m(px, py, seed)));
            }
        }
    }
    map.set_rock_stack(Some(7));
    if has("ranges") {
        let line = |a: (f64, f64), b: (f64, f64)| -> Vec<(f64, f64)> {
            (0..=60)
                .map(|k| {
                    let t = f64::from(k) / 60.0;
                    let bow = 40.0 * (t * std::f64::consts::PI).sin();
                    let at = |a: f64, b: f64| a + (b - a) * t;
                    (PAD + at(a.0, b.0), PAD + at(a.1, b.1) + bow)
                })
                .collect()
        };
        paint_range(
            &mut map,
            &frame,
            &line((150.0, 90.0), (420.0, 470.0)),
            seed * 10 + 1,
        );
        paint_range(
            &mut map,
            &frame,
            &line((330.0, 120.0), (640.0, 400.0)),
            seed * 10 + 2,
        );
    }

    let spec = FoldsSpec {
        radius: BASE_RADIUS * FRAC_PI_2 / N as f64,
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
    let mut stroke = FoldsStroke::new(spec, map.snapshot(), CoarseHeights::new(&map));
    if !has("plain") {
        if stacks {
            stroke.use_stacks(map.fold_rock(seed));
        }
        let start = std::time::Instant::now();
        map.begin_stroke_as(Mode::Erode, seed);
        let mut run = |stroke: &mut FoldsStroke| {
            while let Some(parts) = stroke.step() {
                for (face, rect, levels) in parts {
                    map.store_rect(face, rect, &levels);
                }
            }
        };
        for (x, y) in pen(seed) {
            stroke.push(frame.dir(x, y));
            run(&mut stroke);
        }
        stroke.end();
        run(&mut stroke);
        if let Some(fold) = stroke.stacks() {
            map.set_fold_rock(fold);
        }
        map.end_stroke();
        println!("the stroke: {:.1} s", start.elapsed().as_secs_f64());
    }
    if stacks {
        println!("{:?}", map.rock_stack_stats());
    }

    let out = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/folds-stack");
    std::fs::create_dir_all(&out).unwrap();
    let mut name = args[0].clone() + "-" + &seed.to_string();
    for flag in ["ranges", "plain"] {
        if has(flag) {
            name = name + "-" + flag;
        }
    }
    let save = |part: &str, color: &dyn Fn(usize, usize) -> [f64; 3]| {
        let picture = RgbImage::from_fn(w as u32, h as u32, |x, y| {
            Rgb(color(x as usize, y as usize).map(|c| c.clamp(0.0, 255.0) as u8))
        });
        picture
            .save(out.join(format!("{name}-{part}.png")))
            .unwrap();
    };
    let first = [frame.x0, frame.y0].map(|p| p + PAD as i64);
    let meters =
        |x: usize, y: usize| e.meters(map.get(0, first[0] + x as i64, first[1] + y as i64));
    let light = |x: usize, y: usize| {
        let at = |x: usize, y: usize| meters(x.min(w - 1), y.min(h - 1)).max(0.0);
        let gx = (at(x + 1, y) - at(x.saturating_sub(1), y)) * 9.0 / 2440.0;
        let gy = (at(x, y + 1) - at(x, y.saturating_sub(1))) * 9.0 / 2440.0;
        ((0.55 * gx + 0.55 * gy + 0.63) / (1.0 + gx * gx + gy * gy).sqrt()).clamp(0.0, 1.0)
    };
    let dir = |x: usize, y: usize| frame.dir(PAD + x as f64, PAD + y as f64);
    // The cut is on this column of the picture.
    let line = w / 2;
    let mark = |x: usize, y: usize| x.abs_diff(line) < 1 && y % 16 < 8;
    save("relief", &|x, y| {
        if mark(x, y) {
            return [0.0; 3];
        }
        let m = meters(x, y);
        let shade = if m > 0.0 {
            1.0 + 0.8 * (light(x, y) - 0.63)
        } else {
            1.0
        };
        topo(m).map(|c| c * shade)
    });
    let old = stroke.rock();
    let rock = |x: usize, y: usize, height: f64| -> [f64; 3] {
        let at = dir(x, y);
        if !stacks {
            return old.layer(at, height).map_or(PLAIN, |k| LAYERS[k]);
        }
        let pieces = map.rock_stack_pieces_at(at);
        let mut top: f64 = pieces.iter().map(|p| f64::from(p.1)).sum();
        let mut kind = 0;
        for piece in pieces {
            kind = piece.0;
            top -= f64::from(piece.1);
            if height > top {
                break;
            }
        }
        ROCK_STACK_COLORS[usize::from(kind)].map(f64::from)
    };
    save("rock", &|x, y| {
        let m = meters(x, y);
        if mark(x, y) {
            return [0.0; 3];
        }
        if m <= 0.0 {
            return SEA;
        }
        let shade = 1.0 + 0.45 * (light(x, y) * 1.05 - 0.66);
        rock(x, y, m).map(|c| c * shade)
    });
    save("cut", &|x, y| {
        // The left side of the cut is the top of the picture.
        let along = x * h / w;
        let height = (1.0 - (y as f64 + 0.5) / h as f64) * HIGHEST;
        let m = meters(line, along);
        if height > m {
            SKY
        } else {
            rock(line, along, height)
        }
    });
}
