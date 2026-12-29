//! Pictures of the tilt brush: the ground before the stroke, the ground after
//! it, the rock at the surface, and a cross section.
//!
//! ```sh
//! cargo run --release -p vale-terrain --example tilt_look -- [seed=1] [angle=0.3] [direction=270] [set=repeat] [change=0.5] [bend=1] [thickness=0.4] [size=260] [ground=300] [erosion=1] [steps=12] [rise=0] [layers=0] [detail=1] [zoom=1] [name=look] [real=<png>]
//! ```
//!
//! `angle` is in degrees. The layers go down toward `direction`, in degrees
//! clockwise from north. `set` is `once` or `repeat`. `size` is the radius of the area
//! in texels, and `ground` is the mean height of the plain in meters. With
//! `layers`, the land has older layers of this thickness in meters. `zoom`
//! makes a near view of the middle. With `real`, the command draws the heights
//! of a 16-bit picture (meters plus 1000) in the same colors, and it does
//! nothing else. The pictures go to `target/tilt-look`.

use std::f64::consts::{FRAC_PI_2, TAU};
use std::path::PathBuf;

use image::{Rgb, RgbImage};
use vale_terrain::{
    Elevation, ErodeBrush, Erosion, Heightmap, Mode, RockReader, TexelRect, Tilt, TiltSet,
    TiltSpec, Window, WindowHeights, face_dir, unwarp,
};

const N: usize = 8192;
const WORLD_KM: f64 = 6371.0;
/// The size of the picture in texels.
const WIDE: usize = 760;
const HIGH: usize = 640;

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

/// A plain that goes down to a sea.
fn ground_m(x: f64, y: f64, mean: f64, seed: u64) -> f64 {
    let s = seed * 1000;
    let slope = ((x - 300.0) / 900.0).clamp(-0.6, 0.6);
    mean * (1.0 + 0.8 * slope) + 0.45 * mean * fractal(x, y, 420.0, 6, s + 21)
}

const SEA: [f64; 3] = [25.0, 40.0, 95.0];

/// The heights of the colors, in meters.
const STOPS: [f64; 9] = [0.0, 60.0, 120.0, 190.0, 270.0, 360.0, 480.0, 700.0, 1100.0];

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

const HARDNESS: [[f64; 3]; 6] = [
    [250.0, 228.0, 160.0],
    [240.0, 160.0, 80.0],
    [200.0, 150.0, 130.0],
    [150.0, 170.0, 190.0],
    [90.0, 170.0, 220.0],
    [60.0, 80.0, 170.0],
];
const PLAIN: [f64; 3] = [176.0, 176.0, 170.0];

fn rock_color(hardness: Option<f64>) -> [f64; 3] {
    hardness.map_or(PLAIN, |h| HARDNESS[(h * 5.0).round() as usize])
}

/// The light on a place, from 0 to 1. Flat ground has 0.63.
fn light(at: &dyn Fn(usize, usize) -> f64, x: usize, y: usize, relief: f64) -> f64 {
    let at = |x: usize, y: usize| at(x.min(WIDE - 1), y.min(HIGH - 1)).max(0.0);
    let gx = (at(x + 1, y) - at(x.saturating_sub(1), y)) * relief;
    let gy = (at(x, y + 1) - at(x, y.saturating_sub(1))) * relief;
    ((0.55 * gx + 0.55 * gy + 0.63) / (1.0 + gx * gx + gy * gy).sqrt()).clamp(0.0, 1.0)
}

/// The slopes in the shade are this many times as steep as on the ground.
const RELIEF: f64 = 26.0 / 2440.0;

fn save(path: PathBuf, zoom: usize, color: &dyn Fn(usize, usize) -> [f64; 3]) {
    let (w, h) = (WIDE / zoom, HIGH / zoom);
    let picture = RgbImage::from_fn(WIDE as u32, HIGH as u32, |x, y| {
        let at = |p: u32, all: usize, part: usize| (all - part) / 2 + p as usize / zoom;
        Rgb(color(at(x, WIDE, w), at(y, HIGH, h)).map(|c| c.clamp(0.0, 255.0) as u8))
    });
    picture.save(&path).unwrap();
    println!("{}", path.display());
}

fn shaded(at: &dyn Fn(usize, usize) -> f64, x: usize, y: usize) -> [f64; 3] {
    topo(at(x, y)).map(|c| c * (1.0 + 0.9 * (light(at, x, y, RELIEF) - 0.63)))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let text = |key: &str| {
        args.iter()
            .find_map(|a| a.strip_prefix(key)?.strip_prefix('='))
    };
    let value = |key: &str, other: f64| text(key).and_then(|v| v.parse().ok()).unwrap_or(other);
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/tilt-look");
    std::fs::create_dir_all(&out).unwrap();
    let name = text("name").unwrap_or("look");
    let zoom = value("zoom", 1.0) as usize;
    if let Some(real) = text("real") {
        let real = image::open(real).unwrap().into_luma16();
        let at = |x: usize, y: usize| f64::from(real.get_pixel(x as u32, y as u32).0[0]) - 1000.0;
        save(out.join(format!("{name}-shade.png")), zoom, &|x, y| {
            shaded(&at, x, y)
        });
        return;
    }
    let seed = value("seed", 1.0) as u64;
    let first = [(N - WIDE) / 2, (N - HIGH) / 2];
    // The rows of face 0 go north, and those of the pictures go south.
    let dir = |x: f64, y: f64| {
        let flat = |p: f64| unwarp((p + 0.5) / N as f64 * 2.0 - 1.0);
        face_dir(0, flat(first[0] as f64 + x), flat(first[1] as f64 + y))
    };

    let e = Elevation::default();
    let mean = value("ground", 300.0);
    let mut map = Heightmap::new(N, e.level(mean));
    const PAD: usize = 200;
    let rect = TexelRect {
        x0: first[0] - PAD,
        y0: first[1] - PAD,
        x1: first[0] + WIDE + PAD,
        y1: first[1] + HIGH + PAD,
    };
    let ground = |up: f64| -> Vec<u16> {
        (rect.y0..rect.y1)
            .flat_map(|y| (rect.x0..rect.x1).map(move |x| (x, y)))
            .map(|(x, y)| {
                let (x, y) = (x as f64 - first[0] as f64, y as f64 - first[1] as f64);
                e.level(ground_m(x, y, mean, seed) + up)
            })
            .collect()
    };
    let layers = value("layers", 0.0);
    map.store_rect(0, rect, &ground(-layers));
    map.set_rock_detail(Some(value("detail", 1.0) as usize));
    if layers > 0.0 {
        map.begin_stroke_with(Mode::Range.rock_rule(), 7 + seed, 0.0);
        map.store_rect(0, rect, &ground(0.0));
        map.end_stroke();
    }
    let start: Vec<f64> = (0..WIDE * HIGH)
        .map(|k| {
            e.meters(map.get(
                0,
                (first[0] + k % WIDE) as i64,
                (first[1] + HIGH - 1 - k / WIDE) as i64,
            ))
        })
        .collect();

    // A painted area with the shape of a hand.
    let size = value("size", 260.0);
    let (cx, cy) = (WIDE as f64 / 2.0, HIGH as f64 / 2.0);
    let ring: Vec<[f64; 3]> = (0..180)
        .map(|k| {
            let t = TAU * f64::from(k) / 180.0;
            let (s, c) = t.sin_cos();
            let r = size * (1.0 + 0.35 * noise(1.2 * c + 9.0, 1.2 * s + 9.0, seed * 31 + 4));
            dir(cx + 1.12 * r * c, cy + 0.92 * r * s)
        })
        .collect();
    let radius_at = |dx: f64, dy: f64| {
        let (s, c) = (dy / 0.92).atan2(dx / 1.12).sin_cos();
        let r = size * (1.0 + 0.35 * noise(1.2 * c + 9.0, 1.2 * s + 9.0, seed * 31 + 4));
        (dx / 1.12).hypot(dy / 0.92) / r
    };
    let down = value("direction", 270.0).to_radians();
    let tilt = Tilt::new(TiltSpec {
        rings: vec![ring],
        angle: value("angle", 0.3),
        direction: down,
        set: match text("set").unwrap_or("repeat") {
            "once" => TiltSet::Once,
            "repeat" => TiltSet::Repeat,
            _ => panic!("the set is once or repeat"),
        },
        change: value("change", 0.5),
        bend: value("bend", 1.0),
        thickness: value("thickness", 0.4),
        world_km: WORLD_KM,
        seed: seed as u32,
    });
    let rise = value("rise", 0.0);
    if rise > 0.0 {
        let raised: Vec<u16> = (rect.y0..rect.y1)
            .flat_map(|y| (rect.x0..rect.x1).map(move |x| (x, y)))
            .map(|(x, y)| {
                let level = map.get(0, x as i64, y as i64);
                let place = |p: usize, first: usize, c: f64| p as f64 - first as f64 - c;
                let r = radius_at(place(x, first[0], cx), place(y, first[1], cy));
                let t = ((1.05 - r) / 0.45).clamp(0.0, 1.0);
                e.level(e.meters(level) + rise * t * t * (3.0 - 2.0 * t))
            })
            .collect();
        map.store_rect(0, rect, &raised);
    }
    let begin = std::time::Instant::now();
    let rock = tilt.rock(&map);
    println!("the rock: {:.2} s", begin.elapsed().as_secs_f64());
    map.set_rock(rock);

    let steps = value("steps", 12.0) as usize;
    let rate = value("erosion", 1.0);
    if rate > 0.0 {
        let begin = std::time::Instant::now();
        let window = Window::centered(dir(cx, cy), N, 1, 1024);
        let mut erosion = Erosion::window_alone(&WindowHeights::new(&map, window));
        erosion.set_branching(seed as u32, 0.5);
        erosion.set_deposition(value("deposition", 0.0));
        erosion.set_rock(map.rock().cloned());
        // The brushes fill the area.
        let wide = 0.32 * size;
        let step = 0.3 * wide;
        let count = (1.6 * size / step) as i32;
        let brush: Vec<ErodeBrush> = (-count..=count)
            .flat_map(|j| (-count..=count).map(move |i| (f64::from(i), f64::from(j))))
            .map(|(i, j)| (i * step, j * step))
            .filter(|&(x, y)| radius_at(x, y) < 0.88)
            .map(|(x, y)| ErodeBrush {
                center: dir(cx + x, cy + y),
                radius: wide * FRAC_PI_2 / N as f64,
                hardness: 0.0,
                flow: 1.0,
            })
            .collect();
        map.begin_stroke_with(Mode::Erode.rock_rule(), 0, 0.0);
        for _ in 0..steps {
            let step = erosion.steps(&brush, 4.0 * rate, 1);
            map.erode(&step);
        }
        map.end_stroke();
        println!("the erosion: {:.2} s", begin.elapsed().as_secs_f64());
    }

    let after: Vec<f64> = (0..WIDE * HIGH)
        .map(|k| {
            e.meters(map.get(
                0,
                (first[0] + k % WIDE) as i64,
                (first[1] + HIGH - 1 - k / WIDE) as i64,
            ))
        })
        .collect();
    let at = |x: usize, y: usize| after[y * WIDE + x];
    let path = |part: &str| out.join(format!("{name}-{seed}-{part}.png"));
    save(path("start"), zoom, &|x, y| {
        shaded(&|x, y| start[y * WIDE + x], x, y)
    });
    save(path("shade"), zoom, &|x, y| shaded(&at, x, y));
    let rock = map.rock().unwrap();
    let mut reader = RockReader::default();
    let dirs: Vec<[f64; 3]> = (0..WIDE * HIGH)
        .map(|k| dir((k % WIDE) as f64, (HIGH - 1 - k / WIDE) as f64))
        .collect();
    let columns = reader.pieces(rock, &dirs);
    let hardness = |kind: u8| rock.types().get(&kind).copied();
    save(path("rock"), zoom, &|x, y| {
        if at(x, y) <= 0.0 {
            return SEA;
        }
        let top = columns[y * WIDE + x].first();
        let shade = 1.0 + 0.6 * (light(&at, x, y, RELIEF) - 0.63);
        rock_color(top.and_then(|p| hardness(p.0))).map(|c| c * shade)
    });
    // The section goes through the middle, along the direction of the tilt.
    const TOP_M: f64 = 700.0;
    let picture = RgbImage::from_fn(WIDE as u32, 260, |x, y| {
        let along = f64::from(x) - cx;
        let (px, py) = (cx - along * down.sin(), cy + along * down.cos());
        let inside = px >= 0.0 && py >= 0.0 && px < WIDE as f64 && py < HIGH as f64;
        let z = TOP_M * (1.0 - f64::from(y) / 260.0);
        let color = if !inside {
            [255.0; 3]
        } else {
            let k = py as usize * WIDE + px as usize;
            if z > after[k] {
                [235.0, 240.0, 245.0]
            } else {
                let mut bottom = after[k];
                let mut kind = None;
                for piece in &columns[k] {
                    bottom -= f64::from(piece.1);
                    kind = hardness(piece.0);
                    if bottom <= z {
                        break;
                    }
                }
                rock_color(kind)
            }
        };
        Rgb(color.map(|c| c as u8))
    });
    picture.save(path("section")).unwrap();
    println!("{}", path("section").display());
}
