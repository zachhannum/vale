//! Paints the Basin mode on rough land at a coast, at the scale of a small
//! brush, and saves the ground from before and after the stroke side by
//! side, for a comparison by eye.
//!
//! ```sh
//! cargo run --release -p vale-terrain --example basin_look -- [SEED...]
//! ```
//!
//! The picture is `target/basin-look/basin.png`, with one row for each seed
//! (1, 2, and 3 if none is given). The area is a band of 7 km radius along a
//! line of 40 km from the sea up the slope, with no drawn river. The face
//! has 32,768 texels on a world of 6,371 km, so a texel is about 305 m.
//!
//! The variables set the settings: `HEIGHT` in meters (50), `DENSITY` in km
//! (40), `EROSION`, `AGE`, `LAKES`, and `RIVER_CUT` from 0 to 1 (0.5, 0.5,
//! 0, 0.8), and `DEPOSITION` and `BRANCHING` from 0 to 1 (0, 0). `PARTICLES`
//! set to 1 erodes with particles in place of stream power. `UPLIFT`
//! set to 0 turns off
//! the uplift. `ZOOM` shows the middle
//! of the band at that many times the scale. `GRADIENT`
//! set to 1 shows the land with a ramp of colors from the lowest to the
//! highest land before the stroke, with no hillshade. `RIVER`
//! set to 1 adds a drawn river along the middle of the band. `FLOW` set to
//! 1 shows the flow of the water on the new ground in place of the change:
//! green streams reach the sea, red streams leave the area at its side, and
//! pink ground holds the water of a pit more than 0.5 m deep. `LIFT` adds
//! that many meters to the ground, so the band is high ground with no sea.
//! The width of the valleys along the main river and its largest tributary
//! goes to stderr. `RADIUS` sets the radius of the band in km (7), and the band, its length,
//! and the picture grow with it. The ground keeps its hills.
//! `N` sets the face size, and `OUT` sets the path. `RUGGED` multiplies the
//! height of the hills and scales their size with `RADIUS`. `INLAND` makes
//! the ground rise that many meters from the coast over about half the
//! frame, with four large old valleys to the coast. `PITS` set to 1 counts
//! the pits and the knobs inside the area, before the stroke as seed 0 and
//! after it, and saves a picture of them for each seed. `BANDS` shows the
//! land in bands of that many meters, with no hillshade. `CX` and `CY` set
//! the middle of the picture in km. `PLAIN` puts a range of that many
//! meters in the north part of the band, above a flat plain in the south
//! part, with no sea. `UP_RED` set to 1 shows the change with red where the
//! ground goes up and blue where it goes down. `LENGTH` sets the length of
//! the line in km at a radius of 7 km (40), and 0 gives a disc. `FROM_NONE` set to 1 shows
//! the change from the same stroke with no deposition. `REAL` is the path of
//! an Esri ASCII grid of real ground in degrees, and the middle of the grid
//! shows at the same scale in place of the change.

use std::path::PathBuf;

use image::{Rgb, RgbImage};
use vale_terrain::math::{V3, add, dir_to_lonlat, dot, lonlat_to_dir, scale};
use vale_terrain::{
    BasinLine, BasinSpec, CHANNEL_WIDTH_KM, ChannelShape, Elevation, FLOODPLAIN_KM, Heightmap,
    Limits, ParticleSettings, Rain, basin,
};

const WORLD_KM: f64 = 6371.0;

fn var(key: &str, default: f64) -> f64 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// The degrees of a distance on the ground.
fn deg(km: f64) -> f64 {
    (km / WORLD_KM).to_degrees()
}

/// A smooth value noise in -1..1, with features of `size` km.
fn noise(x_km: f64, y_km: f64, size: f64, seed: u32) -> f64 {
    let hash = |i: i64, j: i64| {
        let mut h = (i as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
            ^ (j as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f)
            ^ u64::from(seed).wrapping_mul(0x1656_67b1_9e37_79f9);
        h ^= h >> 29;
        h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        h ^= h >> 32;
        (h & 0xffff) as f64 / 32767.5 - 1.0
    };
    let (u, v) = (x_km / size, y_km / size);
    let (i, j) = (u.floor() as i64, v.floor() as i64);
    let (fu, fv) = (u - u.floor(), v - v.floor());
    let s = |t: f64| t * t * (3.0 - 2.0 * t);
    let (a, b) = (s(fu), s(fv));
    let top = hash(i, j) + (hash(i + 1, j) - hash(i, j)) * a;
    let bottom = hash(i, j + 1) + (hash(i + 1, j + 1) - hash(i, j + 1)) * a;
    top + (bottom - top) * b
}

fn fractal(x: f64, y: f64, size: f64, seed: u32) -> f64 {
    (0..5)
        .map(|k| {
            let f = 0.5f64.powi(k);
            f * noise(x, y, size * f, seed + k as u32)
        })
        .sum::<f64>()
        / 1.9
}

/// The ground before the stroke, in meters, at a place in km east and north
/// of the middle of the coast. The land rises from a ragged coast, with
/// hills and valleys.
fn ground_m(x: f64, y: f64) -> f64 {
    let plain = var("PLAIN", 0.0);
    if plain > 0.0 {
        return plain_ground_m(x, y, plain);
    }
    var("LIFT", 0.0) + coast_ground_m(x, y)
}

/// A range of `range` meters north of 14 km, with a ragged foot, above a
/// flat plain at 60 m.
fn plain_ground_m(x: f64, y: f64, range: f64) -> f64 {
    let s = var("RADIUS", 7.0) / 7.0;
    let foot = 14.0 * s + 2.0 * s * fractal(x, 0.0, 8.0 * s, 91);
    let d = ((y - foot) / s).max(0.0);
    let hills = 45.0 * fractal(x, y, 9.0 * s, 17) + 15.0 * fractal(x, y, 2.5 * s, 33);
    let rise = range * (1.0 - (-d / 6.0).exp());
    60.0 + 2.0 * fractal(x, y, 3.0 * s, 5) + rise + hills * (d / 3.0).min(1.0)
}

fn coast_ground_m(x: f64, y: f64) -> f64 {
    let coast = 2.0 * fractal(x, 0.0, 12.0, 91);
    let d = y - coast;
    let rugged = var("RUGGED", 0.0);
    let inland = var("INLAND", 0.0);
    // With `RUGGED`, the hills grow with the band.
    let s = if rugged > 0.0 {
        var("RADIUS", 7.0) / 7.0
    } else {
        1.0
    };
    let amp = if rugged > 0.0 { rugged } else { 1.0 };
    let hills = amp * (45.0 * fractal(x, y, 9.0 * s, 17) + 15.0 * fractal(x, y, 2.5 * s, 33));
    if d < 0.0 {
        return -20.0 + 6.0 * d + 0.2 * hills;
    }
    if inland <= 0.0 {
        return (8.0 + 4.5 * d + hills * (d / 4.0).min(1.0)).max(2.0);
    }
    // The ground rises by `INLAND` meters over about half the frame, and
    // old valleys run from the inland to the coast.
    let span = 28.6 * var("RADIUS", 7.0) / 7.0;
    let t = (d / span).min(1.5);
    let base = 8.0 + inland * (1.0 - (-2.0 * t).exp()) / (1.0 - (-3.0f64).exp());
    let mut m = base + hills * (d / (4.0 * s)).min(1.0);
    for (k, x0) in [-0.5, -0.15, 0.13, 0.5].into_iter().enumerate() {
        let k = k as u32;
        let center = x0 * span
            + 0.12 * span * (y / (0.6 * span) + k as f64).sin()
            + 0.08 * span * fractal(0.0, y, 0.5 * span, 60 + k);
        let width = 0.07 * span * (1.0 + 0.5 * (d / span).min(1.0));
        let depth = 0.35 * (base - 8.0);
        m -= depth * (-((x - center) / width).powi(2)).exp();
    }
    m.max(2.0)
}

/// The level at a direction, blended between the 4 nearest texels, so the
/// shading shows no steps at the texel edges.
fn smooth_sample(map: &Heightmap, p: V3) -> f64 {
    let (face, x, y) = map.texel_of(p);
    let n = map.face_size();
    let (x1, y1) = ((x + 1).min(n - 1), (y + 1).min(n - 1));
    let c = map.texel_dir(face, x, y);
    let ex = add(map.texel_dir(face, x1, y), scale(c, -1.0));
    let ey = add(map.texel_dir(face, x, y1), scale(c, -1.0));
    let d = add(p, scale(c, -1.0));
    let fx = dot(d, ex) / dot(ex, ex).max(1e-30);
    let fy = dot(d, ey) / dot(ey, ey).max(1e-30);
    let (bx, by) = (x as i64 + fx.floor() as i64, y as i64 + fy.floor() as i64);
    let (tx, ty) = (fx - fx.floor(), fy - fy.floor());
    let get = |i: i64, j: i64| f64::from(map.get(face, bx + i, by + j));
    let top = get(0, 0) * (1.0 - tx) + get(1, 0) * tx;
    let bottom = get(0, 1) * (1.0 - tx) + get(1, 1) * tx;
    top * (1.0 - ty) + bottom * ty
}

/// The place in km of a direction.
fn km(p: V3) -> (f64, f64) {
    let (lon, lat) = dir_to_lonlat(p);
    let s = WORLD_KM * std::f64::consts::PI / 180.0;
    (lon * s, lat * s)
}

fn dir(x: f64, y: f64) -> V3 {
    lonlat_to_dir(deg(x), deg(y))
}

/// An Esri ASCII grid of heights in meters.
struct EsriGrid {
    columns: usize,
    rows: usize,
    /// The latitude of the middle and the size of a cell, in degrees.
    lat: f64,
    cell: f64,
    heights: Vec<f64>,
}

impl EsriGrid {
    fn read(path: &str) -> EsriGrid {
        let text = std::fs::read_to_string(path).expect("the grid of `REAL`");
        let mut words = text.split_whitespace();
        let mut head = || {
            words.next();
            words.next().unwrap().parse::<f64>().unwrap()
        };
        let (columns, rows) = (head() as usize, head() as usize);
        let (_, south, cell, _) = (head(), head(), head(), head());
        EsriGrid {
            columns,
            rows,
            lat: south + 0.5 * rows as f64 * cell,
            cell,
            heights: words.map(|w| w.parse().unwrap()).collect(),
        }
    }

    /// The height at a place in km east and north of the middle, blended
    /// between the 4 nearest cells.
    fn at(&self, x: f64, y: f64) -> f64 {
        let east = deg(x) / self.lat.to_radians().cos() / self.cell;
        let most = |cells: usize| (cells - 2) as f64;
        let u = (0.5 * self.columns as f64 + east).clamp(0.0, most(self.columns));
        let v = (0.5 * self.rows as f64 - deg(y) / self.cell).clamp(0.0, most(self.rows));
        let (i, j) = (u as usize, v as usize);
        let (a, b) = (u.fract(), v.fract());
        let get = |i: usize, j: usize| self.heights[j * self.columns + i];
        let top = get(i, j) * (1.0 - a) + get(i + 1, j) * a;
        let bottom = get(i, j + 1) * (1.0 - a) + get(i + 1, j + 1) * a;
        top * (1.0 - b) + bottom * b
    }
}

fn main() {
    let seeds: Vec<u32> = std::env::args()
        .skip(1)
        .filter_map(|a| a.parse().ok())
        .collect();
    let seeds = if seeds.is_empty() {
        vec![1, 2, 3]
    } else {
        seeds
    };
    let n = var("N", 32768.0) as usize;
    let elevation = Elevation::default();
    let level = |m: f64| elevation.level(m);
    let mpl = elevation.meters_per_level();

    // The ground of the region, on face 0 around longitude 0 and latitude 0.
    let size = var("RADIUS", 7.0) / 7.0;
    let reach_km = 45.0 * size;
    let mut map = Heightmap::new(n, level(0.0));
    let half = (deg(reach_km).to_radians() * n as f64 * 0.75) as usize + 4;
    for y in n / 2 - half..n / 2 + half {
        for x in n / 2 - half..n / 2 + half {
            let p = map.texel_dir(0, x, y);
            let (kx, ky) = km(p);
            map.set(0, x, y, level(ground_m(kx, ky)));
        }
    }

    // A band of 7 km radius along the line from (0, -6) to (0, 34) km, at
    // the scale of `RADIUS`.
    let radius = 7.0 * size;
    let (y0, y1) = (-6.0 * size, (-6.0 + var("LENGTH", 40.0)) * size);
    let mut ring = Vec::new();
    for k in 0..=40 {
        let a = std::f64::consts::PI * k as f64 / 40.0;
        ring.push(dir(radius * a.cos(), y1 + radius * a.sin()));
    }
    for k in 0..=40 {
        let a = std::f64::consts::PI + std::f64::consts::PI * k as f64 / 40.0;
        ring.push(dir(radius * a.cos(), y0 + radius * a.sin()));
    }

    let (w, h) = (360usize, 520usize);
    let px_km = var("PX", 0.11) * size / var("ZOOM", 1.0);
    let (west, north) = (
        var("CX", 0.0) - 0.5 * w as f64 * px_km,
        var("CY", 11.4 * size) + 0.5 * h as f64 * px_km,
    );
    let at = |map: &Heightmap, x: usize, y: usize| {
        let p = dir(west + x as f64 * px_km, north - y as f64 * px_km);
        smooth_sample(map, p) * mpl + elevation.min
    };
    let inside = |x: usize, y: usize| {
        let (kx, ky) = (west + x as f64 * px_km, north - y as f64 * px_km);
        let t = ky.clamp(y0, y1);
        kx.hypot(ky - t) < radius
    };
    // With `GRADIENT`, the land has a ramp of colors from the lowest to the
    // highest land of the picture before the stroke, and no hillshade.
    let gradient = var("GRADIENT", 0.0) > 0.0;
    let (lo, hi) = (0..w * h)
        .map(|i| at(&map, i % w, i / w))
        .filter(|&m| m >= 0.0)
        .fold((f64::MAX, f64::MIN), |(lo, hi), m| (lo.min(m), hi.max(m)));
    // `GRADIENT_ADD` raises the top of the ramp by that many meters.
    let hi = hi + var("GRADIENT_ADD", 0.0);
    if gradient {
        eprintln!("ramp: {lo:.0} m to {hi:.0} m");
    }
    // `BANDS` shows the land in bands of that many meters, with no
    // hillshade, as the banded view of the app.
    let bands = var("BANDS", 0.0);
    let draw = |img: &mut RgbImage, map: &Heightmap, ox: u32, oy: u32| {
        let heights: Vec<f64> = (0..w * h).map(|i| at(map, i % w, i / w)).collect();
        for y in 0..h {
            for x in 0..w {
                let m = heights[y * w + x];
                let get = |x: usize, y: usize| heights[y.min(h - 1) * w + x.min(w - 1)];
                let dx = (get(x + 1, y) - get(x.saturating_sub(1), y)) / (2000.0 * px_km);
                let dy = (get(x, y + 1) - get(x, y.saturating_sub(1))) / (2000.0 * px_km);
                let (nx, ny) = (-dx * 8.0, dy * 8.0);
                let len = (nx * nx + ny * ny + 1.0).sqrt();
                let light = ((-nx + ny + 1.0) / (len * 3f64.sqrt())).clamp(0.0, 1.0);
                let (tint, shade) = if bands > 0.0 && m >= 0.0 {
                    let band = ((m / bands).floor() as i64).rem_euclid(2) as f64;
                    let t = ramp((m - lo) / (hi - lo).max(1.0));
                    (t.map(|v| 0.5 * v + 60.0 + 110.0 * band), 1.0)
                } else if gradient && m >= 0.0 {
                    (ramp((m - lo) / (hi - lo).max(1.0)), 1.0)
                } else {
                    (color(m), 0.55 + 0.6 * light)
                };
                let mut c = tint.map(|v| (v * shade).clamp(0.0, 255.0) as u8);
                // The outline of the area.
                let edge = inside(x, y) != inside(x + 1, y) || inside(x, y) != inside(x, y + 1);
                if edge {
                    c = [250, 250, 250];
                }
                img.put_pixel(ox + x as u32, oy + y as u32, Rgb(c));
            }
        }
    };

    // The real ground, with its middle at the middle of the picture.
    let real = std::env::var("REAL").ok().map(|path| {
        let grid = EsriGrid::read(&path);
        let (cx, cy) = (var("CX", 0.0), var("CY", 11.4 * size));
        let mut map = map.snapshot();
        for y in n / 2 - half..n / 2 + half {
            for x in n / 2 - half..n / 2 + half {
                let (kx, ky) = km(map.texel_dir(0, x, y));
                map.set(0, x, y, level(grid.at(kx - cx, ky - cy)));
            }
        }
        map
    });

    let gap = 8u32;
    let mut img = RgbImage::from_pixel(
        3 * w as u32 + 4 * gap,
        seeds.len() as u32 * (h as u32 + gap) + gap,
        Rgb([255, 255, 255]),
    );
    for (row, &seed) in seeds.iter().enumerate() {
        let spec = BasinSpec {
            height: var("HEIGHT", 50.0) / mpl,
            density: var("DENSITY", 40.0) / WORLD_KM,
            seed,
            erosion: var("EROSION", 0.5),
            age: var("AGE", 0.5),
            lakes: var("LAKES", 0.0),
            river_cut: var("RIVER_CUT", 0.8),
            deposition: var("DEPOSITION", 0.0),
            branching: var("BRANCHING", 0.0),
            uplift: var("UPLIFT", 1.0) > 0.0,
            particles: (var("PARTICLES", 0.0) > 0.0).then(ParticleSettings::default),
            rain: Rain::default(),
            channel: ChannelShape::new(CHANNEL_WIDTH_KM, FLOODPLAIN_KM, WORLD_KM),
            world_km: WORLD_KM,
            limits: Limits::default(),
        };
        let mut line = BasinLine::new(spec, &[ring.clone()], n);
        if var("RIVER", 0.0) > 0.0 {
            for k in 0..=200 {
                let y = y1 - (y1 - y0 - 4.0 * size) * k as f64 / 200.0;
                line.push(dir(1.5 * (y / 6.0).sin(), y));
            }
        }
        let time = std::time::Instant::now();
        let mut after = map.snapshot();
        after.basin(&basin(&map, &line));
        eprintln!("seed {seed}: {:.2} s", time.elapsed().as_secs_f64());
        // With `FROM_NONE`, the change is from the same stroke with no
        // deposition.
        let base = if var("FROM_NONE", 0.0) > 0.0 {
            let mut plain = map.snapshot();
            let line = line.with_spec(BasinSpec {
                deposition: 0.0,
                ..line.spec()
            });
            plain.basin(&basin(&map, &line));
            plain
        } else {
            map.snapshot()
        };
        valley_widths(
            &|x, y| at(&after, x, y),
            &inside,
            (w, h),
            px_km,
            0.5 * radius,
        );
        if var("PITS", 0.0) > 0.0 {
            pits(
                &after,
                &|kx, ky| {
                    let t = ky.clamp(y0, y1);
                    kx.hypot(ky - t) < radius
                },
                seed,
            );
            // The ground before the stroke, as seed 0.
            if row == 0 {
                pits(
                    &map,
                    &|kx, ky| {
                        let t = ky.clamp(y0, y1);
                        kx.hypot(ky - t) < radius
                    },
                    0,
                );
            }
        }
        let oy = gap + row as u32 * (h as u32 + gap);
        draw(&mut img, &map, gap, oy);
        draw(&mut img, &after, 2 * gap + w as u32, oy);
        if var("FLOW", 0.0) > 0.0 {
            flow(
                &mut img,
                &|x, y| at(&after, x, y),
                &inside,
                (w, h),
                3 * gap + 2 * w as u32,
                oy,
            );
            continue;
        }
        if let Some(real) = &real {
            draw(&mut img, real, 3 * gap + 2 * w as u32, oy);
            continue;
        }
        // The change: red where the ground goes down, blue where it goes
        // up, full at `CHANGE` meters (20).
        let full = var("CHANGE", 20.0);
        let sign = if var("UP_RED", 0.0) > 0.0 { -1.0 } else { 1.0 };
        for y in 0..h {
            for x in 0..w {
                let d = sign * ((at(&after, x, y) - at(&base, x, y)) / full).clamp(-1.0, 1.0);
                let c = if d < 0.0 {
                    [255.0, 255.0 * (1.0 + d), 255.0 * (1.0 + d)]
                } else {
                    [255.0 * (1.0 - d), 255.0 * (1.0 - d), 255.0]
                };
                let c = if inside(x, y) != inside(x + 1, y) {
                    [0.0; 3]
                } else {
                    c
                };
                img.put_pixel(
                    3 * gap + 2 * w as u32 + x as u32,
                    oy + y as u32,
                    Rgb(c.map(|v| v as u8)),
                );
            }
        }
    }
    let out = std::env::var("OUT").map_or_else(
        |_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/basin-look/basin.png"),
        PathBuf::from,
    );
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    img.save(&out).unwrap();
    eprintln!("{}", out.display());
}

/// Counts the pits and the knobs of the land texels inside the area: a
/// texel lower or higher than all its 8 neighbors by more than 0.5 m. It
/// also counts the hollows, which hold water more than 0.5 m deep, and the
/// knobs of more than one texel, which are the hollows of the ground upside
/// down. Saves a picture of the texels in bands of 10 m at
/// `target/basin-look/pits-SEED.png`: the streams are blue, the hollows
/// pink, the larger knobs orange, the pits red, and the knobs of one texel
/// black. A texel lower than its 4 side neighbors is purple, and a texel
/// higher than them is green: each shows as a ring in a blended view.
fn pits(map: &Heightmap, inside: &dyn Fn(f64, f64) -> bool, seed: u32) {
    const NEAR: [(i64, i64); 8] = [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (1, -1),
        (-1, 1),
        (-1, -1),
    ];
    let elevation = map.elevation();
    let mpl = elevation.meters_per_level();
    let n = map.face_size();
    let mut texels = Vec::new();
    let (mut x0, mut x1, mut y0, mut y1) = (usize::MAX, 0, usize::MAX, 0);
    for y in n / 2 - n / 8..n / 2 + n / 8 {
        for x in n / 2 - n / 8..n / 2 + n / 8 {
            let (kx, ky) = km(map.texel_dir(0, x, y));
            if inside(kx, ky) {
                texels.push((x, y));
                (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
            }
        }
    }
    if texels.is_empty() {
        return;
    }
    // A grid with one texel of room around the area.
    let (w, h) = (x1 - x0 + 3, y1 - y0 + 3);
    let idx = |x: usize, y: usize| (y + 1 - y0) * w + (x + 1 - x0);
    let mut area = vec![false; w * h];
    for &(x, y) in &texels {
        area[idx(x, y)] = true;
    }
    let z: Vec<f64> = (0..w * h)
        .map(|i| f64::from(map.get(0, (x0 + i % w) as i64 - 1, (y0 + i / w) as i64 - 1)) * mpl)
        .collect();
    let sea = f64::from(elevation.sea_level()) * mpl;
    let wet: Vec<bool> = z.iter().map(|&v| v < sea).collect();
    // The depth of the water from a flood from the texels outside the area
    // and the sea, and the water that drains through each texel.
    let flood = |z: &[f64]| {
        use std::cmp::Reverse;
        use std::collections::BinaryHeap;
        let key = |v: f64| (v * 1000.0) as i64;
        let mut full = z.to_vec();
        let mut receiver = vec![usize::MAX; w * h];
        let mut order = Vec::new();
        let mut done = vec![false; w * h];
        let mut heap = BinaryHeap::new();
        for i in (0..w * h).filter(|&i| !area[i] || wet[i]) {
            done[i] = true;
            heap.push(Reverse((key(z[i]), i)));
        }
        while let Some(Reverse((_, i))) = heap.pop() {
            order.push(i);
            let (x, y) = ((i % w) as i64, (i / w) as i64);
            for (dx, dy) in NEAR {
                let (u, v) = (x + dx, y + dy);
                if u < 0 || v < 0 || u >= w as i64 || v >= h as i64 {
                    continue;
                }
                let j = v as usize * w + u as usize;
                if !done[j] {
                    done[j] = true;
                    receiver[j] = i;
                    full[j] = z[j].max(full[i]);
                    heap.push(Reverse((key(full[j]), j)));
                }
            }
        }
        let mut water = vec![1.0f64; w * h];
        for &i in order.iter().rev() {
            if receiver[i] != usize::MAX && area[i] {
                water[receiver[i]] += water[i];
            }
        }
        let depth: Vec<f64> = full.iter().zip(z).map(|(f, z)| f - z).collect();
        (depth, water)
    };
    let (depth, water) = flood(&z);
    let neg: Vec<f64> = z.iter().map(|v| -v).collect();
    let (height, _) = flood(&neg);
    // The size of each group of touching texels with more than 0.5 m.
    let groups = |field: &[f64]| {
        let mut seen = vec![false; w * h];
        let mut sizes = Vec::new();
        for i in 0..w * h {
            if seen[i] || field[i] <= 0.5 || !area[i] {
                continue;
            }
            let mut stack = vec![i];
            seen[i] = true;
            let mut size = 0;
            while let Some(k) = stack.pop() {
                size += 1;
                let (x, y) = (k % w, k / w);
                for (dx, dy) in NEAR {
                    let j = (y as i64 + dy) as usize * w + (x as i64 + dx) as usize;
                    if j < w * h && !seen[j] && area[j] && field[j] > 0.0 {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
            sizes.push(size);
        }
        let mut counts = [0usize; 3];
        for size in sizes {
            counts[if size <= 2 {
                0
            } else if size <= 9 {
                1
            } else {
                2
            }] += 1;
        }
        counts
    };
    let s = 4u32;
    let mut img = RgbImage::from_pixel(w as u32 * s, h as u32 * s, Rgb([255, 255, 255]));
    let (mut low, mut high, mut low4, mut high4) = (0, 0, 0, 0);
    for &(x, y) in &texels {
        let i = idx(x, y);
        let near = NEAR.map(|(dx, dy)| z[(i as i64 + dy * w as i64 + dx) as usize]);
        let pit = !wet[i] && (near.iter().copied().fold(f64::MAX, f64::min) - z[i]) > 0.5;
        let knob = !wet[i] && (z[i] - near.iter().copied().fold(f64::MIN, f64::max)) > 0.5;
        low += usize::from(pit);
        high += usize::from(knob);
        // A texel lower or higher than its 4 side neighbors shows as a ring
        // in a view that blends the 4 nearest texels.
        let side = &near[..4];
        let ring_low = !wet[i] && side.iter().copied().fold(f64::MAX, f64::min) - z[i] > 0.5;
        let ring_high = !wet[i] && z[i] - side.iter().copied().fold(f64::MIN, f64::max) > 0.5;
        low4 += usize::from(ring_low);
        high4 += usize::from(ring_high);
        let m = z[i] + elevation.min;
        let c = if pit {
            [230, 20, 20]
        } else if knob {
            [0, 0, 0]
        } else if ring_low {
            [140, 0, 200]
        } else if ring_high {
            [0, 160, 0]
        } else if wet[i] {
            [214, 228, 242]
        } else if water[i] >= 30.0 {
            [90, 150, 230]
        } else if depth[i] > 0.5 {
            [250, 160, 230]
        } else if height[i] > 0.5 {
            [250, 170, 60]
        } else {
            let band = ((m / 10.0).floor() as i64).rem_euclid(2) as f64;
            [(150.0 + 60.0 * band + (m / 4.0).min(40.0)) as u8; 3]
        };
        for j in 0..s {
            for k in 0..s {
                let (px, py) = ((x + 1 - x0) as u32 * s + k, (y1 + 1 - y) as u32 * s + j);
                img.put_pixel(px, py, Rgb(c));
            }
        }
    }
    let [h1, h3, h10] = groups(&depth);
    let [k1, k3, k10] = groups(&height);
    eprintln!(
        "seed {seed}: {} texels, {low} pits, {high} knobs of one texel; \
         hollows of 1-2, 3-9, 10+ texels: {h1} {h3} {h10}; knobs: {k1} {k3} {k10}; \
         rings (4 sides) low {low4} high {high4}",
        texels.len()
    );
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../target/basin-look/pits-{seed}.png"));
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    img.save(&out).unwrap();
}

/// A ramp of high contrast from dark blue through green and yellow to
/// white, for a value from 0 to 1.
fn ramp(t: f64) -> [f64; 3] {
    let stops = [
        (0.0, [20.0, 20.0, 90.0]),
        (0.2, [30.0, 110.0, 190.0]),
        (0.4, [40.0, 170.0, 110.0]),
        (0.6, [200.0, 210.0, 60.0]),
        (0.8, [200.0, 90.0, 40.0]),
        (1.0, [255.0, 255.0, 255.0]),
    ];
    let t = t.clamp(0.0, 1.0);
    for pair in stops.windows(2) {
        let ((a, ca), (b, cb)) = (pair[0], pair[1]);
        if t <= b {
            let u = (t - a) / (b - a);
            return [0, 1, 2].map(|k| ca[k] + (cb[k] - ca[k]) * u);
        }
    }
    stops[stops.len() - 1].1
}

/// The tint of a height: blue sea, then green and tan land, in steps of
/// 10 m as in the app.
fn color(m: f64) -> [f64; 3] {
    if m < 0.0 {
        return [214.0, 228.0, 242.0];
    }
    let stops = [
        (0.0, [70.0, 110.0, 100.0]),
        (40.0, [120.0, 160.0, 140.0]),
        (100.0, [190.0, 212.0, 196.0]),
        (180.0, [236.0, 232.0, 210.0]),
        (300.0, [226.0, 208.0, 160.0]),
    ];
    let m = (m / 10.0).floor() * 10.0;
    for pair in stops.windows(2) {
        let ((a, ca), (b, cb)) = (pair[0], pair[1]);
        if m <= b {
            let t = (m - a) / (b - a);
            return [0, 1, 2].map(|k| ca[k] + (cb[k] - ca[k]) * t);
        }
    }
    stops[stops.len() - 1].1
}

/// Draws the streams on a grid of heights. A flood from the sea and from
/// the ground outside the area gives the path of the water, so the water
/// crosses flats, and a pit fills to its rim. Magenta marks the water of a
/// pit more than 0.5 m deep.
fn flow(
    img: &mut RgbImage,
    height: &dyn Fn(usize, usize) -> f64,
    inside: &dyn Fn(usize, usize) -> bool,
    (w, h): (usize, usize),
    ox: u32,
    oy: u32,
) {
    use std::cmp::Reverse;
    use std::collections::BinaryHeap;
    let z: Vec<f64> = (0..w * h).map(|i| height(i % w, i / w)).collect();
    const NONE: usize = usize::MAX;
    let key = |v: f64| (v * 1000.0) as i64;
    let mut receiver = vec![NONE; w * h];
    let mut full = z.clone();
    let mut done = vec![false; w * h];
    // 0: the sea, 1: the side of the area.
    let mut end = vec![0u8; w * h];
    let mut heap = BinaryHeap::new();
    let mut count = 0u64;
    for i in 0..w * h {
        let (x, y) = (i % w, i / w);
        let border = x == 0 || y == 0 || x == w - 1 || y == h - 1;
        if z[i] < 0.0 || !inside(x, y) || border {
            done[i] = true;
            end[i] = if z[i] < 0.0 { 0 } else { 1 };
            heap.push(Reverse((key(full[i]), count, i)));
            count += 1;
        }
    }
    let mut order = Vec::new();
    while let Some(Reverse((_, _, i))) = heap.pop() {
        order.push(i);
        let (x, y) = ((i % w) as i64, (i / w) as i64);
        for (dx, dy) in [
            (1, 0),
            (-1, 0),
            (0, 1),
            (0, -1),
            (1, 1),
            (1, -1),
            (-1, 1),
            (-1, -1),
        ] {
            let (u, v) = (x + dx, y + dy);
            if u < 0 || v < 0 || u >= w as i64 || v >= h as i64 {
                continue;
            }
            let j = v as usize * w + u as usize;
            if done[j] {
                continue;
            }
            done[j] = true;
            full[j] = z[j].max(full[i]);
            receiver[j] = i;
            end[j] = end[i];
            heap.push(Reverse((key(full[j]), count, j)));
            count += 1;
        }
    }
    let mut water = vec![1.0f64; w * h];
    for &i in order.iter().rev() {
        if receiver[i] != NONE {
            water[receiver[i]] += water[i];
        }
    }
    for i in 0..w * h {
        let (x, y) = (i % w, i / w);
        let mut c = if z[i] < 0.0 {
            [225, 235, 248]
        } else {
            [255, 255, 255]
        };
        if inside(x, y) && z[i] >= 0.0 {
            if full[i] - z[i] > 0.5 {
                c = [240, 190, 240];
            }
            let t = ((water[i].log2() - 5.0) / 6.0).clamp(0.0, 1.0);
            if t > 0.0 {
                let color = if end[i] == 0 {
                    [0.0, 140.0, 60.0]
                } else {
                    [220.0, 30.0, 30.0]
                };
                c = color.map(|v| (255.0 + (v - 255.0) * (0.3 + 0.7 * t)) as u8);
            }
        }
        if inside(x, y) != inside(x + 1, y) {
            c = [0, 0, 0];
        }
        img.put_pixel(ox + x as u32, oy + y as u32, Rgb(c));
    }
}

/// Prints the width of the valley from rim to rim at 5 places along the
/// main river, from the source to the outlet, and at 3 places along its
/// largest tributary. The width is where the ground across the valley rises
/// by half the relief within `reach_km` of the river.
fn valley_widths(
    height: &dyn Fn(usize, usize) -> f64,
    inside: &dyn Fn(usize, usize) -> bool,
    (w, h): (usize, usize),
    px_km: f64,
    reach_km: f64,
) {
    use std::cmp::Reverse;
    use std::collections::BinaryHeap;
    const NONE: usize = usize::MAX;
    let z: Vec<f64> = (0..w * h).map(|i| height(i % w, i / w)).collect();
    let key = |v: f64| (v * 1000.0) as i64;
    let mut receiver = vec![NONE; w * h];
    let mut full = z.clone();
    let mut done = vec![false; w * h];
    let mut heap = BinaryHeap::new();
    let mut count = 0u64;
    for i in 0..w * h {
        if z[i] < 0.0 || !inside(i % w, i / w) {
            done[i] = true;
            heap.push(Reverse((key(full[i]), count, i)));
            count += 1;
        }
    }
    let mut order = Vec::new();
    let steps = [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (1, -1),
        (-1, 1),
        (-1, -1),
    ];
    while let Some(Reverse((_, _, i))) = heap.pop() {
        order.push(i);
        let (x, y) = ((i % w) as i64, (i / w) as i64);
        for (dx, dy) in steps {
            let (u, v) = (x + dx, y + dy);
            if u < 0 || v < 0 || u >= w as i64 || v >= h as i64 {
                continue;
            }
            let j = v as usize * w + u as usize;
            if done[j] {
                continue;
            }
            done[j] = true;
            full[j] = z[j].max(full[i]);
            receiver[j] = i;
            heap.push(Reverse((key(full[j]), count, j)));
            count += 1;
        }
    }
    let mut water = vec![1.0f64; w * h];
    for &i in order.iter().rev() {
        if receiver[i] != NONE {
            water[receiver[i]] += water[i];
        }
    }
    let on_land = |i: usize| z[i] >= 0.0 && inside(i % w, i / w);
    // A river from a cell up, along the donor with the most water.
    let upstream = |start: usize, skip: &dyn Fn(usize) -> bool| {
        let mut path = vec![start];
        let mut at = start;
        loop {
            let (x, y) = ((at % w) as i64, (at / w) as i64);
            let next = steps
                .iter()
                .filter_map(|&(dx, dy)| {
                    let (u, v) = (x + dx, y + dy);
                    (u >= 0 && v >= 0 && u < w as i64 && v < h as i64)
                        .then(|| v as usize * w + u as usize)
                })
                .filter(|&j| receiver[j] == at && on_land(j) && !skip(j))
                .max_by(|&a, &b| water[a].total_cmp(&water[b]));
            match next {
                Some(j) if water[j] > 20.0 => {
                    path.push(j);
                    at = j;
                }
                _ => break,
            }
        }
        path.reverse();
        path
    };
    let Some(outlet) = (0..w * h)
        .filter(|&i| on_land(i) && (receiver[i] == NONE || !on_land(receiver[i])))
        .max_by(|&a, &b| water[a].total_cmp(&water[b]))
    else {
        return;
    };
    let main = upstream(outlet, &|_| false);
    let on_main: std::collections::HashSet<usize> = main.iter().copied().collect();
    let tributary_mouth = (0..w * h)
        .filter(|&i| on_land(i) && !on_main.contains(&i))
        .filter(|&i| receiver[i] != NONE && on_main.contains(&receiver[i]))
        .max_by(|&a, &b| water[a].total_cmp(&water[b]));
    let tributary =
        tributary_mouth.map_or_else(Vec::new, |m| upstream(m, &|j| on_main.contains(&j)));
    let reach = (reach_km / px_km).round() as i64;
    let width = |path: &[usize], k: usize| -> f64 {
        let at = path[k];
        let (a, b) = (path[k.saturating_sub(3)], path[(k + 3).min(path.len() - 1)]);
        let (dx, dy) = (
            (b % w) as f64 - (a % w) as f64,
            (b / w) as f64 - (a / w) as f64,
        );
        let len = dx.hypot(dy).max(1e-9);
        let (nx, ny) = (-dy / len, dx / len);
        let (x0, y0) = ((at % w) as f64, (at / w) as f64);
        let sample = |t: i64| {
            let (x, y) = (x0 + nx * t as f64, y0 + ny * t as f64);
            let (x, y) = (x.round() as i64, y.round() as i64);
            (x >= 0 && y >= 0 && x < w as i64 && y < h as i64)
                .then(|| z[y as usize * w + x as usize])
        };
        let base = z[at];
        let rim = |sign: i64| {
            (1..=reach)
                .filter_map(|t| sample(sign * t))
                .fold(base, f64::max)
        };
        let half = base + 0.5 * (rim(1).min(rim(-1)) - base);
        let side = |sign: i64| {
            (1..=reach)
                .find(|&t| sample(sign * t).is_none_or(|v| v >= half))
                .unwrap_or(reach) as f64
        };
        (side(1) + side(-1)) * px_km
    };
    let at = |path: &[usize], parts: &[f64]| -> Vec<String> {
        if path.len() < 8 {
            return Vec::new();
        }
        parts
            .iter()
            .map(|&t| format!("{:.1}", width(path, ((path.len() - 1) as f64 * t) as usize)))
            .collect()
    };
    eprintln!(
        "valley width km, main river source to outlet: {}; largest tributary: {}",
        at(&main, &[0.1, 0.3, 0.5, 0.7, 0.9]).join(" "),
        at(&tributary, &[0.2, 0.5, 0.8]).join(" ")
    );
}
