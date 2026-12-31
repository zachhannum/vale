//! Pictures of a stroke of the folds brush: the ground before it, the ground
//! after it, and the rock at the surface.
//!
//! ```sh
//! cargo run --release -p vale-terrain --example folds_look -- [seed=1] [radius=130] [intensity=0.6] [length=0.7] [skew=0] [asymmetry=0.6] [height=900] [fold=600] [erosion=0.5] [taper=0] [width=0:0] [height=0:0] [long=1] [detail=1] [name=look] [rock=ridges] [second=cross] [layers=0] [worn] [then-erode] [edge] [live]
//! ```
//!
//! The radius is in texels, and `height` and `fold` are in meters. `long`
//! is the length of the stroke and of the picture, as a part of the usual
//! length. `detail` is
//! the side of a rock cell in texels, and 0 is a layer with no rock layers.
//! `rock` is the id of a ready set of layers, or the layers as thickness:hardness,
//! for example `rock=300:0.1,1000:1`. With `layers`, the left half of the land has older layers of this thickness
//! in meters below the plain rock. With `second=cross` or `second=beside`, another stroke follows. With `worn`,
//! Erode goes over the first belt before the second stroke. With `then-erode`,
//! Erode goes over all the land at the end. With `edge`, the stroke crosses the
//! edge of a face. With `live`, the times are those of the canvas. The pictures
//! go to `target/folds-look`.

use std::f64::consts::{FRAC_PI_2, TAU};
use std::path::PathBuf;
use std::time::Instant;

use image::{Rgb, RgbImage};
use vale_terrain::{
    CoarseHeights, Elevation, ErodeBrush, Erosion, FACES, FOLDS_ASYMMETRY, FOLDS_EROSION,
    FOLDS_FOLD_M, FOLDS_HEIGHT_M, FOLDS_INTENSITY, FOLDS_LENGTH, FoldsSpec, FoldsStroke, Heightmap,
    Mode, READY_ROCK_SETS, RockLayer, RockReader, RockRule, RockSet, Taper, TaperCurve, Window,
    WindowHeights, face_dir, unwarp,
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
fn pen(seed: u64, wide: f64) -> Vec<(f64, f64)> {
    let s = seed * 77 + 5;
    let long = wide / WIDE;
    let count = (800.0 * long).round() as u32;
    (0..=count)
        .map(|k| {
            let t = f64::from(k) / f64::from(count);
            let x = PAD + (0.07 + 0.86 * t) * wide;
            let y = PAD + (0.5 + 0.42 * noise(t * 2.2 * long + 3.0, 0.5, s)) * HIGH;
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

/// The colors of the hardness from 0 to 1 in even steps: soft rock is yellow
/// to red, and hard rock is blue.
const HARDNESS: [[f64; 3]; 6] = [
    [250.0, 228.0, 160.0],
    [240.0, 160.0, 80.0],
    [200.0, 150.0, 130.0],
    [150.0, 170.0, 190.0],
    [90.0, 170.0, 220.0],
    [60.0, 80.0, 170.0],
];
const PLAIN: [f64; 3] = [176.0, 176.0, 170.0];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let text = |key: &str| {
        args.iter()
            .find_map(|a| a.strip_prefix(key)?.strip_prefix('='))
    };
    let value = |key: &str, other: f64| text(key).and_then(|v| v.parse().ok()).unwrap_or(other);
    // The points of a curve, for example `width=0:0,0.5:0.8`.
    let curve = |key: &str| {
        let points: Vec<[f64; 2]> = (text(key).unwrap_or("0:0").split(','))
            .map(|point| {
                let (x, y) = point.split_once(':').expect("a point is x:y");
                [x.parse().unwrap(), y.parse().unwrap()]
            })
            .collect();
        TaperCurve::new(&points)
    };
    let seed = value("seed", 1.0) as u64;
    let wide = WIDE * value("long", 1.0);
    let radius = value("radius", BASE_RADIUS);
    let scale = radius / BASE_RADIUS;
    let side = |base: f64| {
        (
            (base * scale) as usize,
            ((base + 2.0 * PAD) * scale) as usize,
        )
    };
    let ((w, all_w), (h, all_h)) = (side(wide), side(HIGH));
    let edge = args.iter().any(|a| a == "edge");
    let middle = if edge { N } else { N / 2 };
    let frame = Frame {
        x0: middle as i64 - (all_w / 2) as i64,
        y0: (N / 2) as i64 - (all_h / 2) as i64,
        scale,
    };

    let e = Elevation::default();
    let mut map = Heightmap::new(N, e.level(300.0));
    const TILE: usize = 64;
    for face in 0..FACES {
        for i in 0..(N / TILE).pow(2) {
            let (tx, ty) = (i % (N / TILE) * TILE, i / (N / TILE) * TILE);
            let room = 70.0 / scale;
            let near = frame
                .place(map.texel_dir(face, tx + TILE / 2, ty + TILE / 2))
                .is_some_and(|(x, y)| {
                    let inside = |p: f64, side: f64| p > -room && p < side + 2.0 * PAD + room;
                    inside(x, wide) && inside(y, HIGH)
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
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/folds-look");
    std::fs::create_dir_all(&out).unwrap();
    let name = text("name").unwrap_or("look");
    let first = [frame.x0, frame.y0].map(|p| p + (PAD * scale) as i64);
    let save = |part: &str, color: &dyn Fn(usize, usize) -> [f64; 3]| {
        let picture = RgbImage::from_fn(w as u32, h as u32, |x, y| {
            Rgb(color(x as usize, y as usize).map(|c| c.clamp(0.0, 255.0) as u8))
        });
        let path = out.join(format!("{name}-{seed}-{part}.png"));
        picture.save(&path).unwrap();
        println!("{}", path.display());
    };
    let meters = |map: &Heightmap, x: usize, y: usize| {
        e.meters(map.get(0, first[0] + x as i64, first[1] + y as i64))
    };
    save("start", &|x, y| topo(meters(&map, x, y)));

    let detail = value("detail", 1.0) as usize;
    map.set_rock_detail((detail > 0).then_some(detail));
    let flag = |name: &str| args.iter().any(|a| a == name);
    let layers = value("layers", 0.0);
    if layers > 0.0 {
        lay(&mut map, first, [w / 2, h], layers);
    }
    let first_line = pen(seed, wide);
    // The middle of the picture, and the lines of the second stroke.
    let (cx, cy) = (PAD + wide / 2.0, PAD + HIGH / 2.0);
    let second_line: Option<Vec<(f64, f64)>> = text("second").map(|second| {
        let turned = |&(x, y): &(f64, f64)| match second {
            "cross" => (cx + (y - cy) * 0.4 + 0.25 * (x - cx), cy + 0.8 * (x - cx)),
            "beside" => (x, y + 1.5 * BASE_RADIUS),
            _ => panic!("the second stroke is cross or beside"),
        };
        first_line.iter().map(turned).collect()
    });
    let ready = text("rock").unwrap_or(READY_ROCK_SETS[0].id);
    let rock = (READY_ROCK_SETS.iter().find(|r| r.id == ready)).map_or_else(
        || {
            let layers: Vec<RockLayer> = (ready.split(','))
                .map(|layer| {
                    let (thickness, hardness) = layer.split_once(':').expect("a set of layers");
                    RockLayer {
                        thickness_m: thickness.parse().unwrap(),
                        hardness: hardness.parse().unwrap(),
                    }
                })
                .collect();
            RockSet::new(&layers).unwrap()
        },
        |r| r.set,
    );
    let mut times = Vec::new();
    let mut ends = Vec::new();
    for (k, line) in std::iter::once(&first_line).chain(&second_line).enumerate() {
        if k == 1 && flag("worn") {
            erode(&mut map, &frame, radius, wide);
        }
        let spec = FoldsSpec {
            radius: radius * FRAC_PI_2 / N as f64,
            intensity: value("intensity", FOLDS_INTENSITY),
            length: value("length", FOLDS_LENGTH),
            skew: value("skew", 0.0),
            asymmetry: value("asymmetry", FOLDS_ASYMMETRY),
            height_m: value("height", FOLDS_HEIGHT_M),
            fold_m: value("fold", FOLDS_FOLD_M),
            erosion: value("erosion", FOLDS_EROSION),
            taper: Taper {
                length: value("taper", 0.0),
                width: curve("width"),
                height: curve("height"),
            },
            rock,
            seed: seed as u32 + 100 * k as u32,
            limits: Default::default(),
            rain: Default::default(),
            channel: Default::default(),
        };
        let mut stroke = FoldsStroke::new(spec, map.snapshot(), CoarseHeights::new(&map));
        let live = flag("live");
        let mut run = |stroke: &mut FoldsStroke| {
            loop {
                let begin = Instant::now();
                let parts = if live {
                    stroke.step_live()
                } else {
                    stroke.step()
                };
                let Some(parts) = parts else { break };
                times.push(1e3 * begin.elapsed().as_secs_f64());
                for (face, rect, levels) in parts {
                    map.store_rect(face, rect, &levels);
                }
            }
        };
        for &(x, y) in line {
            stroke.push(frame.dir(x, y));
            run(&mut stroke);
        }
        let begin = Instant::now();
        stroke.end();
        run(&mut stroke);
        assert!(stroke.done());
        let steps = begin.elapsed().as_secs_f64();
        let rock = stroke.rock();
        ends.push((steps, begin.elapsed().as_secs_f64() - steps));
        map.set_rock(rock);
    }
    if flag("then-erode") {
        erode(&mut map, &frame, radius, wide);
    }
    let first_step = times[0];
    times.sort_by(f64::total_cmp);
    println!(
        "{} steps: {:.0} ms median, {:.0} ms most, {first_step:.0} ms for the first",
        times.len(),
        times[times.len() / 2],
        times[times.len() - 1],
    );
    for (steps, rock) in ends {
        println!("after pen up: {steps:.2} s for the steps, {rock:.2} s for the rock");
    }

    save("result", &|x, y| topo(meters(&map, x, y)));
    save("shade", &|x, y| {
        let at = |x: usize, y: usize| meters(&map, x.min(w - 1), y.min(h - 1)).max(0.0);
        let gx = (at(x + 1, y) - at(x.saturating_sub(1), y)) * 9.0 / 2440.0;
        let gy = (at(x, y + 1) - at(x, y.saturating_sub(1))) * 9.0 / 2440.0;
        let light = (0.55 * gx + 0.55 * gy + 0.63) / (1.0 + gx * gx + gy * gy).sqrt();
        topo(meters(&map, x, y)).map(|c| c * (1.0 + 0.8 * (light.clamp(0.0, 1.0) - 0.63)))
    });
    let mut reader = RockReader::default();
    let dirs: Vec<[f64; 3]> = (0..w * h)
        .map(|k| {
            let texel = |first: i64, i: usize| flat_of(first + i as i64);
            face_dir(0, texel(first[0], k % w), texel(first[1], k / w))
        })
        .collect();
    let tops: Vec<Option<f64>> = match map.rock() {
        Some(rock) => (reader.pieces(rock, &dirs).iter())
            .map(|pieces| rock.types().get(&pieces.first()?.0).copied())
            .collect(),
        None => vec![None; w * h],
    };
    let relief = 9.0 / 2440.0;
    save("rock", &|x, y| {
        let at = |x: usize, y: usize| meters(&map, x.min(w - 1), y.min(h - 1)).max(0.0);
        let gx = (at(x + 1, y) - at(x.saturating_sub(1), y)) * relief;
        let gy = (at(x, y + 1) - at(x, y.saturating_sub(1))) * relief;
        let light = (0.55 * gx + 0.55 * gy + 0.63) / (1.0 + gx * gx + gy * gy).sqrt();
        let shade = 1.0 + 0.45 * (light.clamp(0.0, 1.0) * 1.05 - 0.66);
        let m = meters(&map, x, y);
        if m <= 0.0 {
            return SEA;
        }
        tops[y * w + x]
            .map_or(PLAIN, |hardness| {
                HARDNESS[(hardness * 5.0).round() as usize]
            })
            .map(|c| c * shade)
    });
}

/// The flat coordinate of a texel, which can be past the edge of the face.
fn flat_of(texel: i64) -> f64 {
    unwarp((texel as f64 + 0.5) / N as f64 * 2.0 - 1.0)
}

/// Goes over the picture with the Erode mode.
/// Raises the left half of the picture, with new layers below the plain rock.
fn lay(map: &mut Heightmap, first: [i64; 2], size: [usize; 2], meters: f64) {
    let e = map.elevation();
    let [x0, y0] = first.map(|p| p as usize);
    let rect = vale_terrain::TexelRect {
        x0,
        y0,
        x1: x0 + size[0],
        y1: y0 + size[1],
    };
    let mut levels = Vec::new();
    map.read_rect(0, rect, &mut levels);
    let up: Vec<u16> = (levels.iter())
        .map(|&level| e.level(e.meters(level) + meters))
        .collect();
    map.begin_stroke_with(RockRule::New, 7, 0.0);
    map.store_rect(0, rect, &up);
    map.end_stroke();
}

fn erode(map: &mut Heightmap, frame: &Frame, radius: f64, wide: f64) {
    let middle = frame.dir(PAD + wide / 2.0, PAD + HIGH / 2.0);
    let cell = if radius > 60.0 { 2 } else { 1 };
    let window = Window::centered(middle, N, cell, 1024);
    let mut erosion = Erosion::window_alone(&WindowHeights::new(map, window));
    erosion.set_branching(1, 0.5);
    erosion.set_rock(map.rock().cloned());
    let brushes: Vec<ErodeBrush> = (0..12)
        .map(|k| ErodeBrush {
            center: frame.dir(
                PAD + wide * (f64::from(k % 4) + 0.5) / 4.0,
                PAD + HIGH * (f64::from(k / 4) + 0.5) / 3.0,
            ),
            radius: 1.6 * radius * FRAC_PI_2 / N as f64,
            hardness: 0.4,
            flow: 1.0,
        })
        .collect();
    map.begin_stroke_with(Mode::Erode.rock_rule(), 0, 0.0);
    for _ in 0..4 {
        let step = erosion.steps(&brushes, 2.0, 2);
        map.erode(&step);
    }
    map.end_stroke();
}
