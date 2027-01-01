//! Paints strokes of Uplift and of the brushes Raise, Lower, Flatten, Terrace,
//! and Paint with the brush circle and with an irregular outline, and saves
//! them beside real land for a comparison by eye.
//!
//! ```sh
//! cargo run --release -p vale-terrain --example uplift_look -- [METHOD] [SEED...]
//! ```
//!
//! METHOD is `raise` (no erosion, as the Raise brush), `stream` (the default
//! erosion of Uplift), `particles`, `lower`, `flatten`, `terrace`, or `paint`.
//! The last four change hilly ground. With `-hard` after the METHOD, for
//! example `raise-hard`, the hardness is 100 percent. The picture of each seed (1, 2, and 3 if none is given) is
//! `target/uplift-look/METHOD-SEED.png`. The columns have the circle, an
//! irregularity of 50, 75, and 100 percent, and real land at the same scale.
//! The top row has one tap that holds the brush in place.
//! The bottom row has one bent stroke. The radius is 90 km in both rows. The
//! strokes run on the CPU, with no fine pass and no rock layers. The real
//! heights are the Terrain Tiles of the AWS Open Data program, and `curl`
//! fetches the tiles that are not in `target/uplift-look/tiles`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, PI};
use std::path::PathBuf;
use std::process::Command;

use image::{Rgb, RgbImage};
use vale_terrain::math::{V3, lonlat_to_dir};
use vale_terrain::{
    ChannelShape, Elevation, ErodeBrush, Erosion, Heightmap, Inlet, Irregularity, Limits, Mode,
    ParticleSettings, RisingSpec, RisingStroke, Stamp, TexelRect, Window, WindowHeights,
    talus_levels,
};

const WORLD_KM: f64 = 6371.0;
const N: usize = 8192;
const RADIUS_KM: f64 = 90.0;
/// The half-widths of the views of the tap and of the stroke, in km.
const HALF_KM: [f64; 2] = [150.0, 290.0];
const PX: usize = 520;
const ZOOM: u32 = 8;
const IRREGULARITY: [f64; 4] = [0.0, 0.5, 0.75, 1.0];

/// The settings of the app for a new Uplift brush.
const STRENGTH_M: f64 = 1500.0;
const SPACING: f64 = 0.12;
const HARDNESS: f64 = 0.3;
const EROSION: f64 = 0.5;
const BRANCHING: f64 = 0.5;
const GAIN: f64 = 0.3;
const MASSIF: f64 = 0.7;
const ERODE_RATE: f64 = 6.0;
const ERODE_STEPS: usize = 4;
const WEATHER_EVERY: usize = 4;
const TALUS_DEG: f64 = 0.5;

/// Real uplifted land for the tap and for the stroke, as longitude and
/// latitude: the Black Hills, the Adirondacks, and the Aïr, then the Bighorn
/// Mountains, the Aïr, and the High Atlas.
const REAL: [[(f64, f64); 2]; 3] = [
    [(-103.8, 44.0), (-107.4, 44.4)],
    [(-74.3, 44.0), (8.6, 18.6)],
    [(8.6, 18.4), (-6.0, 31.8)],
];

#[derive(Clone, Copy, PartialEq)]
enum Method {
    Raise,
    Stream,
    Particles,
    Stamps(Mode),
}

fn deg(km: f64) -> f64 {
    (km / WORLD_KM).to_degrees()
}

fn dir(x: f64, y: f64) -> V3 {
    lonlat_to_dir(deg(x), deg(y))
}

/// The places of the stamps of a tap that holds the brush.
fn tap() -> Vec<V3> {
    vec![dir(0.0, 0.0); 9]
}

/// The places of the stamps of a bent stroke.
fn stroke(seed: u32) -> Vec<V3> {
    let turn = f64::from(seed) * 1.9;
    let steps = (380.0 / (SPACING * RADIUS_KM)) as u32;
    (0..=steps)
        .map(|k| {
            let t = 2.0 * f64::from(k) / f64::from(steps) - 1.0;
            let (x, y) = (180.0 * t, 70.0 * (2.2 * t + turn).sin());
            let (s, c) = (0.5 * turn.cos()).sin_cos();
            dir(x * c - y * s, x * s + y * c)
        })
        .collect()
}

/// The height of the hills that the brushes other than Uplift change.
fn hills(x: f64, y: f64) -> f64 {
    let large = 350.0 * (x / 43.0 + (y / 60.0).sin()).sin() * (y / 52.0).cos();
    700.0 + large + 120.0 * ((x + 0.6 * y) / 15.0).sin() * ((y - 0.4 * x) / 18.0).cos()
}

/// Flat ground with a square of hills around the middle of the views.
fn hilly(e: Elevation) -> Heightmap {
    let mut map = Heightmap::new(N, e.level(700.0));
    let rect = TexelRect {
        x0: N / 2 - 400,
        y0: N / 2 - 400,
        x1: N / 2 + 400,
        y1: N / 2 + 400,
    };
    let km = WORLD_KM * FRAC_PI_2 / N as f64;
    let at = |i: usize| (i as f64 - N as f64 / 2.0) * km;
    let levels: Vec<u16> = (rect.y0..rect.y1)
        .flat_map(|y| (rect.x0..rect.x1).map(move |x| e.level(hills(at(x), at(y)))))
        .collect();
    map.store_rect(0, rect, &levels);
    map
}

fn paint(method: Method, hardness: f64, places: &[V3], irregularity: f64, seed: u32) -> Heightmap {
    let e = Elevation::default();
    let mut map = match method {
        Method::Stamps(_) => hilly(e),
        _ => Heightmap::new(N, e.level(150.0)),
    };
    let radius = RADIUS_KM / WORLD_KM;
    let erosion = match method {
        Method::Raise | Method::Stamps(_) => 0.0,
        Method::Stream | Method::Particles => EROSION,
    };
    // The mode, the flow, the level, and the strength, as in the app.
    let strength = SPACING / e.meters_per_level() * STRENGTH_M * (1.0 + GAIN * erosion);
    let (mode, flow, level, strength) = match method {
        Method::Stamps(Mode::Flatten) => (Mode::Flatten, 0.15, e.level(700.0), strength),
        Method::Stamps(Mode::Terrace) => {
            let step = (200.0 / e.meters_per_level()).round() as u16;
            (Mode::Terrace, 0.15, step, strength)
        }
        Method::Stamps(Mode::Paint) => (Mode::Paint, 0.5, e.level(1600.0), 1.0),
        Method::Stamps(mode) => (mode, 1.0, 0, strength),
        _ => (Mode::Uplift, 1.0, 0, strength),
    };
    let stamp = |&center: &V3| Stamp {
        center,
        radius,
        hardness,
        flow,
        mode,
        level,
        strength,
        lower: 0.0,
        talus: talus_levels(TALUS_DEG, N, WORLD_KM * 1000.0, e),
        scale: MASSIF * radius,
        seed,
        motion: [0.0; 3],
        ridged: false,
        invert: false,
        relief: (erosion / 0.5).min(1.0),
        irregularity: Irregularity {
            amount: irregularity,
            seed,
        },
        grain: 0.0,
        channel: ChannelShape::default(),
        inlet: Inlet::default(),
        profile: None,
        limits: Limits::default(),
    };
    let stamps: Vec<Stamp> = places.iter().map(stamp).collect();
    match method {
        Method::Raise | Method::Stamps(_) => {
            map.begin_stroke();
            for stamp in &stamps {
                map.stamp(stamp);
            }
            map
        }
        Method::Stream => {
            let window = Window::centered(dir(0.0, 0.0), N, 1, 640);
            let mut worker = Erosion::window_alone(&WindowHeights::new(&map, window));
            worker.set_branching(seed, BRANCHING);
            let cells = radius / (FRAC_PI_2 / N as f64);
            let rate = EROSION * ERODE_RATE * (cells / 16.0).sqrt();
            for (k, stamp) in stamps.iter().enumerate() {
                map.stamp(stamp);
                let brush = [ErodeBrush {
                    center: stamp.center,
                    radius,
                    hardness,
                    flow: 1.0,
                }];
                worker.uplift(&brush, stamp);
                map.erode(&worker.steps(&brush, rate, ERODE_STEPS));
                if k % WEATHER_EVERY == 0 {
                    map.stamp(&Stamp {
                        mode: Mode::Weather,
                        flow: EROSION,
                        ..*stamp
                    });
                }
            }
            map
        }
        Method::Particles => {
            let spec = RisingSpec {
                settings: ParticleSettings::default(),
                erosion: EROSION,
                branching: (seed, BRANCHING),
                limits: Limits::default(),
                world_km: WORLD_KM,
            };
            let mut rising = RisingStroke::new(map, spec);
            rising.uplift(&stamps, true, None, |_| true);
            rising.ground().snapshot()
        }
    }
}

fn tint(m: f64) -> [f64; 3] {
    let stops = [
        (0.0, [116.0, 158.0, 104.0]),
        (300.0, [168.0, 188.0, 122.0]),
        (900.0, [214.0, 190.0, 134.0]),
        (2000.0, [160.0, 124.0, 98.0]),
        (3500.0, [250.0, 250.0, 250.0]),
    ];
    let m = m.clamp(0.0, 3499.0);
    let k = stops.iter().rposition(|s| s.0 <= m).unwrap();
    let ((a, ca), (b, cb)) = (stops[k], stops[k + 1]);
    [0, 1, 2].map(|i| ca[i] + (cb[i] - ca[i]) * (m - a) / (b - a))
}

/// Draws a square of `2 * half` km with a tint and a hillshade from the
/// northwest.
fn draw(img: &mut RgbImage, (ox, oy): (u32, u32), half: f64, height: &dyn Fn(f64, f64) -> f64) {
    let px = 2.0 * half / PX as f64;
    let at = |i: usize, j: usize| {
        let (x, y) = (i as f64 - 0.5, j as f64 - 0.5);
        height(x * px - half, half - y * px)
    };
    let heights: Vec<f64> = (0..(PX + 2) * (PX + 2))
        .map(|k| at(k % (PX + 2), k / (PX + 2)))
        .collect();
    let at = |i: usize, j: usize| heights[j * (PX + 2) + i];
    for j in 0..PX {
        for i in 0..PX {
            let dx = (at(i + 2, j + 1) - at(i, j + 1)) / (2000.0 * px);
            let dy = (at(i + 1, j + 2) - at(i + 1, j)) / (2000.0 * px);
            let shade = (1.0 + 6.0 * (dx + dy)).clamp(0.4, 1.4);
            let c = tint(at(i + 1, j + 1)).map(|v| (v * shade).min(255.0) as u8);
            img.put_pixel(ox + i as u32, oy + j as u32, Rgb(c));
        }
    }
}

/// The real heights, from tiles of 256 by 256 pixels in web Mercator.
struct Real {
    dir: PathBuf,
    tiles: RefCell<HashMap<(u32, u32), RgbImage>>,
}

impl Real {
    /// The height `x` km east and `y` km north of a place.
    fn height(&self, (lon, lat): (f64, f64), x: f64, y: f64) -> f64 {
        let lon = lon + deg(x) / lat.to_radians().cos();
        let lat = lat + deg(y);
        let n = f64::from(1 << ZOOM) * 256.0;
        let u = (lon + 180.0) / 360.0 * n - 0.5;
        let v = (1.0 - lat.to_radians().tan().asinh() / PI) / 2.0 * n - 0.5;
        let (fu, fv) = (u.fract(), v.fract());
        let (u, v) = (u as u32, v as u32);
        let mix = |a: f64, b: f64, t: f64| a + (b - a) * t;
        mix(
            mix(self.pixel(u, v), self.pixel(u + 1, v), fu),
            mix(self.pixel(u, v + 1), self.pixel(u + 1, v + 1), fu),
            fv,
        )
    }

    fn pixel(&self, u: u32, v: u32) -> f64 {
        let mut tiles = self.tiles.borrow_mut();
        let key = (u / 256, v / 256);
        let tile = tiles.entry(key).or_insert_with(|| self.fetch(key));
        let [r, g, b] = tile.get_pixel(u % 256, v % 256).0.map(f64::from);
        r * 256.0 + g + b / 256.0 - 32768.0
    }

    fn fetch(&self, (x, y): (u32, u32)) -> RgbImage {
        let path = self.dir.join(format!("{ZOOM}-{x}-{y}.png"));
        if !path.exists() {
            std::fs::create_dir_all(&self.dir).unwrap();
            let host = "https://elevation-tiles-prod.s3.amazonaws.com/terrarium";
            let done = Command::new("curl")
                .args(["-sSf", "-m", "60", "-o"])
                .arg(&path)
                .arg(format!("{host}/{ZOOM}/{x}/{y}.png"))
                .status();
            assert!(done.is_ok_and(|s| s.success()), "no tile {x} {y}");
        }
        image::open(&path).unwrap().to_rgb8()
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let name = args.first().filter(|a| a.parse::<u32>().is_err());
    let name = name.map_or("stream", String::as_str);
    let (base, hardness) = match name.strip_suffix("-hard") {
        Some(base) => (base, 1.0),
        None => (name, HARDNESS),
    };
    let method = match base {
        "raise" => Method::Raise,
        "stream" => Method::Stream,
        "particles" => Method::Particles,
        "lower" => Method::Stamps(Mode::Lower),
        "flatten" => Method::Stamps(Mode::Flatten),
        "terrace" => Method::Stamps(Mode::Terrace),
        "paint" => Method::Stamps(Mode::Paint),
        _ => panic!("{name} is not a METHOD"),
    };
    let seeds: Vec<u32> = args.iter().filter_map(|a| a.parse().ok()).collect();
    let seeds = if seeds.is_empty() {
        vec![1, 2, 3]
    } else {
        seeds
    };
    let out = PathBuf::from("target/uplift-look");
    let real = Real {
        dir: out.join("tiles"),
        tiles: RefCell::default(),
    };
    std::fs::create_dir_all(&out).unwrap();
    for seed in seeds {
        let step = PX as u32 + 8;
        let mut img = RgbImage::from_pixel(8 + 5 * step, 8 + 2 * step, Rgb([60, 60, 60]));
        for (row, places) in [tap(), stroke(seed)].iter().enumerate() {
            let (half, y) = (HALF_KM[row], 8 + row as u32 * step);
            for (column, irregularity) in IRREGULARITY.into_iter().enumerate() {
                let map = paint(method, hardness, places, irregularity, seed);
                let origin = (8 + column as u32 * step, y);
                draw(&mut img, origin, half, &|x, y| {
                    map.meters_between(dir(x, y))
                });
            }
            let place = REAL[(seed as usize + 2) % 3][row];
            draw(&mut img, (8 + 4 * step, y), half, &|x, y| {
                real.height(place, x, y)
            });
        }
        let path = out.join(format!("{name}-{seed}.png"));
        img.save(&path).unwrap();
        println!("{}", path.display());
    }
}
