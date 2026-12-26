//! Pictures of eroded land with rock layers, for the review of the look.
//!
//! For a seed, `new` has layers from the start, and its land rises and then
//! erodes. `old` is a range that eroded with no layers, and then gets them.
//! Each picture has the ground, the layer at the surface, or a cut along the
//! red line from 0 m to 5,000 m. Hard rock is dark, and soft rock is light.
//!
//! `cargo run --release -p vale-terrain --example rock_look -- seed=1 cell=2`

use std::f64::consts::{FRAC_PI_2, TAU};
use std::path::PathBuf;

use image::{Rgb, RgbImage};
use vale_terrain::{
    Elevation, ErodeBrush, Erosion, Heightmap, RockGround, RockList, RockMap, RockRule, Variation,
    Window, WindowHeights, face_dir, unwarp,
};

const N: usize = 8192;
const WIDE: usize = 760;
const HIGH: usize = 560;
/// The ground around the picture, in texels.
const PAD: usize = 230;
/// The radius of the brush, in texels.
const RADIUS: f64 = 130.0;
const RELIEF: f64 = 9.0 / 2440.0;
const SEA: [f64; 3] = [25.0, 40.0, 95.0];

fn hash(x: i64, y: i64, seed: u64) -> f64 {
    let mut h = (seed.wrapping_mul(0x9e37_79b9_7f4a_7c15))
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
    let ease = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let row = |b: f64| at(0.0, b) + (at(1.0, b) - at(0.0, b)) * ease(u);
    (row(0.0) + (row(1.0) - row(0.0)) * ease(v)) * 1.5
}

fn fractal(x: f64, y: f64, size: f64, octaves: u32, seed: u64) -> f64 {
    let octave = |o: u32| {
        let f = f64::from(1 << o);
        noise(x * f / size, y * f / size, seed + u64::from(o)) / f
    };
    (0..octaves).map(octave).sum()
}

/// The heights of a ramp in meters, and its colors.
const RAMP: [(f64, [f64; 3]); 9] = [
    (0.0, [10.0, 60.0, 70.0]),
    (150.0, [0.0, 115.0, 90.0]),
    (350.0, [70.0, 170.0, 70.0]),
    (600.0, [190.0, 215.0, 80.0]),
    (900.0, [255.0, 225.0, 90.0]),
    (1300.0, [245.0, 150.0, 45.0]),
    (1800.0, [205.0, 60.0, 40.0]),
    (2400.0, [125.0, 25.0, 70.0]),
    (3200.0, [250.0, 240.0, 250.0]),
];

fn topo(m: f64) -> [f64; 3] {
    let k = RAMP.partition_point(|stop| stop.0 <= m).clamp(1, 8);
    let ((a, low), (b, high)) = (RAMP[k - 1], RAMP[k]);
    let t = ((m - a) / (b - a)).clamp(0.0, 1.0);
    std::array::from_fn(|c| low[c] + (high[c] - low[c]) * t)
}

fn rock_color(layer: usize, hardness: f64) -> [f64; 3] {
    const HARD: [[f64; 3]; 5] = [
        [58.0, 92.0, 140.0],
        [84.0, 70.0, 128.0],
        [40.0, 116.0, 120.0],
        [110.0, 64.0, 96.0],
        [70.0, 78.0, 92.0],
    ];
    const SOFT: [[f64; 3]; 5] = [
        [246.0, 224.0, 160.0],
        [240.0, 180.0, 110.0],
        [222.0, 214.0, 190.0],
        [232.0, 150.0, 120.0],
        [212.0, 200.0, 110.0],
    ];
    (if hardness > 0.5 { HARD } else { SOFT })[layer / 2 % 5]
}

/// The first texel of the ground around the picture.
const X0: usize = N / 2 - WIDE / 2 - PAD;
const Y0: usize = N / 2 - HIGH / 2 - PAD;
const ALL_W: usize = WIDE + 2 * PAD;
const ALL_H: usize = HIGH + 2 * PAD;

fn dir(x: f64, y: f64) -> [f64; 3] {
    let flat = |p: f64, first: usize| unwarp((p + first as f64 + 0.5) / N as f64 * 2.0 - 1.0);
    face_dir(0, flat(x, X0), flat(y, Y0))
}

struct Scene {
    map: Heightmap,
    line: Vec<(f64, f64)>,
    seed: u64,
}

impl Scene {
    /// Low hills.
    fn new(seed: u64) -> Scene {
        let e = Elevation::default();
        let mut map = Heightmap::new(N, e.level(300.0));
        let s = seed * 1000;
        for y in 0..ALL_H {
            for x in 0..ALL_W {
                let (fx, fy) = (x as f64, y as f64);
                let m = 330.0 + 330.0 * fractal(fx, fy, 420.0, 6, s + 21);
                map.set(0, X0 + x, Y0 + y, e.level(m));
            }
        }
        let line = (0..=80)
            .map(|k| {
                let t = f64::from(k) / 80.0;
                let bend = 0.5 + 0.42 * noise(t * 2.2 + 3.0, 0.5, seed * 77 + 5);
                let x = PAD as f64 + (0.07 + 0.86 * t) * WIDE as f64;
                (x, PAD as f64 + bend * HIGH as f64)
            })
            .collect();
        Scene { map, line, seed }
    }

    fn meters(&self, x: usize, y: usize) -> f64 {
        let level = self.map.get(0, (X0 + x) as i64, (Y0 + y) as i64);
        self.map.elevation().meters(level)
    }

    fn set_rock(&mut self, cell: usize, vary: f64) {
        self.map.set_rock_detail(Some(cell), self.seed as u32);
        let layers = RockList::mixed(self.seed as u32).layers().to_vec();
        let variation = Variation {
            seed: self.seed as u32,
            strength: vary,
        };
        let list = RockList::new(layers, variation).unwrap();
        self.map.begin_stroke();
        self.map.set_rock(Some(RockMap::new(N, cell, list)));
        self.map.rebuild_rock();
        self.map.end_stroke();
    }

    /// Lifts the land near the line.
    fn raise(&mut self, up: f64) {
        self.map.begin_stroke_with(RockRule::Follow);
        for y in 0..ALL_H {
            for x in 0..ALL_W {
                let far = |p: &(f64, f64)| (p.0 - x as f64).hypot(p.1 - y as f64);
                let far = self.line.iter().map(far).fold(f64::MAX, f64::min);
                let t = (1.0 - far / RADIUS / 1.4).clamp(0.0, 1.0);
                if t > 0.0 {
                    let m = self.meters(x, y) + up * t * t * (3.0 - 2.0 * t);
                    let level = self.map.elevation().level(m);
                    self.map.set(0, X0 + x, Y0 + y, level);
                }
            }
        }
        self.map.end_stroke();
    }

    /// Strokes of the Erode brush along the line.
    fn erode(&mut self, strokes: usize, steps: usize) {
        for _ in 0..strokes {
            self.map.begin_stroke_with(RockRule::Surface);
            let middle = dir(ALL_W as f64 / 2.0, ALL_H as f64 / 2.0);
            let window = Window::centered(middle, N, 2, 512);
            let mut erosion = Erosion::window_alone(&WindowHeights::new(&self.map, window));
            erosion.set_branching(self.seed as u32, 0.5);
            erosion.set_rock(RockGround::new(&self.map));
            let brushes: Vec<ErodeBrush> = (self.line.iter().step_by(2))
                .map(|&(x, y)| ErodeBrush {
                    center: dir(x, y),
                    radius: 1.25 * RADIUS * FRAC_PI_2 / N as f64,
                    hardness: 0.4,
                    flow: 1.0,
                })
                .collect();
            for _ in 0..steps {
                let step = erosion.steps(&brushes, 6.0, 2);
                self.map.erode(&step);
            }
            self.map.end_stroke();
        }
    }

    fn save(&self, name: &str) {
        let at = |x: usize, y: usize| self.meters(PAD + x.min(WIDE - 1), PAD + y.min(HIGH - 1));
        let rock = RockGround::new(&self.map);
        let layer = |x: usize, y: usize, m: f64| match &rock {
            Some(rock) => {
                let depth = rock.depth(dir((PAD + x) as f64, (PAD + y) as f64), m);
                let list = &rock.rock().lists()[&rock.rock().current()];
                let k = list.layer(depth);
                rock_color(k, list.layers()[k].hardness)
            }
            None => [176.0, 176.0, 170.0],
        };
        let light = |x: usize, y: usize| {
            let land = |x: usize, y: usize| at(x, y).max(0.0);
            let gx = (land(x + 1, y) - land(x.saturating_sub(1), y)) * RELIEF;
            let gy = (land(x, y + 1) - land(x, y.saturating_sub(1))) * RELIEF;
            let light = (0.55 * gx + 0.55 * gy + 0.63) / (1.0 + gx * gx + gy * gy).sqrt();
            1.0 + 0.8 * (light.clamp(0.0, 1.0) - 0.63)
        };
        let cut = WIDE / 2;
        let picture = |part: &str, color: &dyn Fn(usize, usize) -> [f64; 3]| {
            let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/rock-look");
            std::fs::create_dir_all(&folder).unwrap();
            RgbImage::from_fn(WIDE as u32, HIGH as u32, |x, y| {
                Rgb(color(x as usize, y as usize).map(|c| c.clamp(0.0, 255.0) as u8))
            })
            .save(folder.join(format!("{name}-{part}.png")))
            .unwrap();
        };
        picture("ground", &|x, y| match at(x, y) {
            m if m <= 0.0 => SEA,
            m => topo(m).map(|c| c * light(x, y)),
        });
        picture("rock", &|x, y| match at(x, y) {
            _ if x == cut && y % 12 < 6 => [200.0, 0.0, 0.0],
            m if m <= 0.0 => SEA,
            m => layer(x, y, m).map(|c| c * light(x, y)),
        });
        picture("cut", &|x, y| {
            let along = x * HIGH / WIDE;
            let m = 5000.0 * (1.0 - y as f64 / HIGH as f64);
            match m <= at(cut, along) {
                true => layer(cut, along, m),
                false => [251.0, 249.0, 245.0],
            }
        });
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |key: &str, other: f64| {
        let find = |a: &String| a.strip_prefix(key)?.strip_prefix('=')?.parse().ok();
        args.iter().find_map(find).unwrap_or(other)
    };
    let seed = value("seed", 1.0) as u64;
    let cell = value("cell", 2.0) as usize;
    let vary = value("vary", RockList::mixed(1).variation().strength);
    let name = |part: &str| format!("{seed}-cell{cell}-vary{vary}-{part}");

    for (part, rocky) in [("new-off", false), ("new", true)] {
        let mut scene = Scene::new(seed);
        if rocky {
            scene.set_rock(cell, vary);
        }
        scene.raise(2600.0);
        scene.erode(4, 5);
        scene.save(&name(part));
    }

    let mut scene = Scene::new(seed);
    scene.raise(3600.0);
    scene.erode(1, 3);
    scene.save(&name("old-before"));
    scene.set_rock(cell, vary);
    scene.save(&name("old-start"));
    scene.erode(3, 4);
    scene.save(&name("old"));
}
