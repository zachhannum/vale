//! Pictures of the rock of the uplift brush and of the range brush. Each
//! picture has the ground at the left, the rock at the surface at the right,
//! and a cross section below them.
//!
//! ```sh
//! cargo run --release -p vale-terrain --example strata_look -- [brush=uplift] [rock=lay] [seed=1] [radius=110] [height=1500] [erosion=0.5] [long=0.5] [irregularity=0] [shape=round] [spacing=30] [uniformity=0] [detail=1] [zoom=1] [over=folds] [ground=hills] [particles] [then-erode] [name=look] [real=<png>]
//! ```
//!
//! `brush` is `uplift` or `range`. With `rock=lay`, the stroke lays a set of
//! layers. With `rock=keep`, it keeps the rock. With `rock=random`, random
//! layers come in below the ground, and the erosion does not read them. With
//! `rock=none`, the ground has plain rock. With `ground=flat`, the stroke starts
//! on a plain. With `particles`, the particles erode the stroke. The
//! radius is in texels, the height is in meters, and the spacing is in km.
//! `uniformity` is a number from 0 to 1 for the range.
//! `long` is the length of the stroke, as a part of the picture. `zoom` makes
//! a near view of the middle. With `over=folds`, the stroke goes over a belt
//! of the folds brush. With `then-erode`, the Erode mode goes over the land
//! after the stroke. With `real`, the command draws the heights of a 16-bit
//! picture (meters plus 1000) in the same colors, and it does nothing else.
//! The pictures go to `target/strata-look`.

use std::f64::consts::{FRAC_PI_2, TAU};
use std::path::PathBuf;

use image::{Rgb, RgbImage};
use vale_terrain::math::arc_motion;
use vale_terrain::{
    BELT_BRANCHING, BELT_ERODE_GAIN, CoarseHeights, Elevation, ErodeBrush, Erosion,
    FOLDS_ASYMMETRY, FOLDS_EROSION, FOLDS_FOLD_M, FOLDS_HEIGHT_M, FOLDS_INTENSITY, FOLDS_LENGTH,
    FoldsSpec, FoldsStroke, Heightmap, Mode, ParticleSettings, ROCK_LIFT_KM, RangeLine, RangeSpec,
    RisingSpec, RisingStroke, RockReader, RockRule, Stamp, Strata, StrataShape, TexelRect,
    UpliftShape, Window, WindowHeights, erode_range, face_dir, talus_levels, unwarp,
};

const N: usize = 8192;
const WORLD_KM: f64 = 6371.0;
const TEXEL: f64 = FRAC_PI_2 / N as f64;
/// The size of a picture of the ground, in texels.
const WIDE: usize = 760;
const HIGH: usize = 640;
const PAD: usize = 130;
const SECTION: usize = 240;

/// The settings of the app.
const GAIN: f64 = 0.3;
const RATE: f64 = 6.0;
const SPACING: f64 = 0.12;
const GROUP: usize = 4;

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

/// A plain with low hills that goes down to one side.
fn ground_m(x: f64, y: f64, seed: u64) -> f64 {
    let hills = |size: f64, k: u64| noise(x / size, y / size, seed * 1000 + k);
    let side = 0.25 * (x - 380.0) + 0.12 * (y - 320.0);
    (330.0 + side + 130.0 * hills(210.0, 1) + 60.0 * hills(90.0, 2) + 25.0 * hills(35.0, 3))
        .max(15.0)
}

const SEA: [f64; 3] = [25.0, 40.0, 95.0];

fn topo(m: f64) -> [f64; 3] {
    const STOPS: [f64; 9] = [
        0.0, 150.0, 350.0, 600.0, 900.0, 1300.0, 1800.0, 2500.0, 3400.0,
    ];
    const RAMP: [[f64; 3]; 9] = [
        [10.0, 90.0, 80.0],
        [60.0, 150.0, 80.0],
        [150.0, 195.0, 95.0],
        [225.0, 215.0, 115.0],
        [230.0, 170.0, 80.0],
        [200.0, 110.0, 60.0],
        [150.0, 75.0, 60.0],
        [165.0, 150.0, 150.0],
        [250.0, 250.0, 255.0],
    ];
    if m <= 0.0 {
        return SEA;
    }
    let k = STOPS.partition_point(|&s| s <= m).clamp(1, 8);
    let t = ((m - STOPS[k - 1]) / (STOPS[k] - STOPS[k - 1])).clamp(0.0, 1.0);
    std::array::from_fn(|c| RAMP[k - 1][c] + (RAMP[k][c] - RAMP[k - 1][c]) * t)
}

fn rock_color(hardness: Option<f64>) -> [f64; 3] {
    const COLORS: [[f64; 3]; 6] = [
        [250.0, 228.0, 160.0],
        [240.0, 160.0, 80.0],
        [200.0, 150.0, 130.0],
        [150.0, 170.0, 190.0],
        [90.0, 170.0, 220.0],
        [60.0, 80.0, 170.0],
    ];
    hardness.map_or([176.0, 176.0, 170.0], |h| {
        COLORS[(h * 5.0).round() as usize]
    })
}

type Color<'a> = &'a dyn Fn(usize, usize) -> [f64; 3];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let text = |key: &str| {
        args.iter()
            .find_map(|a| a.strip_prefix(key)?.strip_prefix('='))
    };
    let value = |key: &str, other: f64| text(key).and_then(|v| v.parse().ok()).unwrap_or(other);
    let flag = |name: &str| args.iter().any(|a| a == name);
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/strata-look");
    std::fs::create_dir_all(&out).unwrap();
    let name = text("name").unwrap_or("look");
    let zoom = value("zoom", 1.0) as usize;
    let shaded = |at: &dyn Fn(usize, usize) -> f64, x: usize, y: usize, color: [f64; 3]| {
        let at = |x: usize, y: usize| at(x.min(WIDE - 1), y.min(HIGH - 1)).max(0.0);
        let relief = 9.0 / 2440.0;
        let gx = (at(x + 1, y) - at(x.saturating_sub(1), y)) * relief;
        let gy = (at(x, y + 1) - at(x, y.saturating_sub(1))) * relief;
        let light = (0.55 * gx + 0.55 * gy + 0.63) / (1.0 + gx * gx + gy * gy).sqrt();
        color.map(|c| c * (1.0 + 0.9 * (light.clamp(0.0, 1.0) - 0.63)))
    };
    // A pixel of a near view is in the middle of the picture.
    let near = |p: usize, all: usize| (all - all / zoom) / 2 + p / zoom;
    let draw = |image: &mut RgbImage, x0: usize, color: Color| {
        for y in 0..HIGH {
            for x in 0..WIDE {
                let c = color(near(x, WIDE), near(y, HIGH));
                let c = c.map(|c| c.clamp(0.0, 255.0) as u8);
                image.put_pixel((x0 + x) as u32, y as u32, Rgb(c));
            }
        }
    };
    if let Some(real) = text("real") {
        let real = image::open(real).unwrap().into_luma16();
        let at = |x: usize, y: usize| f64::from(real.get_pixel(x as u32, y as u32).0[0]) - 1000.0;
        let mut image = RgbImage::new(WIDE as u32, HIGH as u32);
        draw(&mut image, 0, &|x, y| shaded(&at, x, y, topo(at(x, y))));
        image.save(out.join(format!("{name}.png"))).unwrap();
        return;
    }

    let seed = value("seed", 1.0) as u64;
    let form = match text("shape") {
        Some("range") => UpliftShape::Range,
        Some("plateau") => UpliftShape::Plateau,
        Some("swell") => UpliftShape::Swell,
        Some("hills") => UpliftShape::Hills,
        _ => UpliftShape::Round,
    };
    let first = [(N - WIDE) / 2, (N - HIGH) / 2];
    // The rows of face 0 go north, and those of the pictures go south.
    let dir = |x: f64, y: f64| {
        let flat = |p: f64| unwarp((p + 0.5) / N as f64 * 2.0 - 1.0);
        face_dir(
            0,
            flat(first[0] as f64 + x),
            flat((first[1] + HIGH - 1) as f64 - y),
        )
    };
    let e = Elevation::default();
    let flat = text("ground") == Some("flat");
    // The water of the picture flows out of it.
    let mut map = Heightmap::new(N, e.level(if flat { 100.0 } else { 15.0 }));
    let rect = TexelRect {
        x0: first[0] - PAD,
        y0: first[1] - PAD,
        x1: first[0] + WIDE + PAD,
        y1: first[1] + HIGH + PAD,
    };
    let levels: Vec<u16> = (rect.y0..rect.y1)
        .flat_map(|y| (rect.x0..rect.x1).map(move |x| (x, y)))
        .map(|(x, y)| {
            let x = x as f64 - first[0] as f64;
            let y = (first[1] + HIGH - 1) as f64 - y as f64;
            e.level(if flat { 100.0 } else { ground_m(x, y, seed) })
        })
        .collect();
    map.store_rect(0, rect, &levels);
    map.set_rock_detail(Some(value("detail", 1.0) as usize));

    let (cx, cy) = (WIDE as f64 / 2.0, HIGH as f64 / 2.0);
    let rnd = |k: i64| hash(k, 5, seed) - 0.5;
    if text("over") == Some("folds") {
        folds(&mut map, seed, |t| {
            dir(
                cx + 330.0 * t,
                cy + 60.0 * rnd(9) * (2.0 * t).sin() + 40.0 * t * rnd(8),
            )
        });
    }

    let brush = text("brush").unwrap_or("uplift");
    let range = brush == "range";
    let choice = text("rock").unwrap_or("lay");
    let long = value("long", if range { 0.8 } else { 0.35 }) * WIDE as f64 / 2.0;
    let turn = if text("over").is_some() {
        1.0 + 0.4 * rnd(1)
    } else {
        1.2 * rnd(1)
    };
    let (bend, phase) = (110.0 * rnd(2), 3.0 * rnd(3));
    let path = |t: f64| {
        let (s, c) = turn.sin_cos();
        let (x, y) = (long * t, bend * ((2.2 * t + phase).sin() - phase.sin()));
        dir(cx + c * x - s * y, cy + s * x + c * y)
    };
    let radius = value("radius", 110.0) * TEXEL;
    let height = value("height", 1500.0);
    let erosion = value("erosion", 0.5);
    let rule = match choice {
        "random" => RockRule::New,
        _ => RockRule::Surface,
    };
    let before = map.snapshot();
    let shape = if range {
        StrataShape::Belt
    } else {
        match form {
            UpliftShape::Plateau => StrataShape::Table,
            _ => StrataShape::Dome(height * form.rise()),
        }
    };
    let strata = (!matches!(choice, "random" | "none"))
        .then(|| {
            Strata::new(
                before.snapshot(),
                shape,
                radius,
                seed as u32,
                choice == "lay",
            )
        })
        .flatten();
    map.begin_stroke_with(rule, seed, ROCK_LIFT_KM / WORLD_KM);
    let rising = flag("particles").then(|| {
        let spec = RisingSpec {
            settings: ParticleSettings::default(),
            erosion,
            branching: (seed as u32, 0.5),
            limits: Default::default(),
            world_km: WORLD_KM,
        };
        RisingStroke::new(before.snapshot(), spec)
    });
    let begin = std::time::Instant::now();
    let rock = if range {
        let spec = RangeSpec {
            radius,
            height: height / e.meters_per_level(),
            spacing: value("spacing", 30.0) / WORLD_KM,
            uniformity: value("uniformity", 0.0),
            seed: seed as u32,
            limits: Default::default(),
        };
        let mut line = RangeLine::new(spec, N);
        let points = (2.0 * long / (0.25 * radius / TEXEL)).ceil() as usize;
        for k in 0..=points {
            line.push(path(2.0 * k as f64 / points as f64 - 1.0), 1.0);
        }
        paint_range(&mut map, &before, strata, &line, erosion, rising)
    } else {
        let count = (2.0 * long / (SPACING * radius / TEXEL)).ceil() as usize;
        let centers: Vec<_> = (0..=count)
            .map(|k| path(2.0 * k as f64 / count as f64 - 1.0))
            .collect();
        let center = dir(cx, cy);
        paint_uplift(
            &mut map,
            &before,
            strata,
            (&centers, center),
            [radius, height, erosion, value("irregularity", 0.0)],
            (seed as u32, form),
            rising,
        )
    };
    if let Some(rock) = rock {
        map.set_rock(Some(rock));
    }
    map.end_stroke();
    println!("the stroke: {:.1} s", begin.elapsed().as_secs_f64());
    if flag("then-erode") {
        erode(&mut map, dir(cx, cy), 330.0 * TEXEL);
    }

    let meters: Vec<f64> = (0..WIDE * HIGH)
        .map(|k| {
            let (x, y) = (first[0] + k % WIDE, first[1] + HIGH - 1 - k / WIDE);
            e.meters(map.get(0, x as i64, y as i64))
        })
        .collect();
    let at = |x: usize, y: usize| meters[y * WIDE + x];
    let dirs: Vec<[f64; 3]> = (0..WIDE * HIGH)
        .map(|k| dir((k % WIDE) as f64, (k / WIDE) as f64))
        .collect();
    let rock = map.rock().unwrap();
    let columns = RockReader::default().pieces(rock, &dirs);
    let hardness = |kind: u8| rock.types().get(&kind).copied();
    let gap = 6;
    let size = [2 * WIDE + gap, HIGH + gap + SECTION];
    let mut image = RgbImage::from_pixel(size[0] as u32, size[1] as u32, Rgb([255; 3]));
    draw(&mut image, 0, &|x, y| shaded(&at, x, y, topo(at(x, y))));
    draw(&mut image, WIDE + gap, &|x, y| {
        if at(x, y) <= 0.0 {
            return SEA;
        }
        let top = columns[y * WIDE + x].first();
        shaded(&at, x, y, rock_color(top.and_then(|p| hardness(p.0))))
    });
    // The section of a range goes across its middle, and that of an uplift
    // goes along the middle row.
    let angle = if range { turn + FRAC_PI_2 } else { 0.0 };
    let reach = if range { cy - 1.0 } else { cx - 1.0 };
    let high = meters.iter().copied().fold(0.0, f64::max) * 1.05;
    for x in 0..size[0] {
        let along = (x as f64 / (size[0] - 1) as f64 * 2.0 - 1.0) * reach / zoom as f64;
        let (px, py) = (cx + along * angle.cos(), cy + along * angle.sin());
        let k = py as usize * WIDE + px as usize;
        for y in 0..SECTION {
            let z = high * (1.0 - y as f64 / SECTION as f64);
            if z > meters[k] {
                continue;
            }
            let (mut bottom, mut kind) = (meters[k], None);
            for piece in &columns[k] {
                bottom -= f64::from(piece.1);
                kind = hardness(piece.0);
                if bottom <= z {
                    break;
                }
            }
            let color = rock_color(kind).map(|c| c as u8);
            image.put_pixel(x as u32, (HIGH + gap + y) as u32, Rgb(color));
        }
    }
    let path = out.join(format!("{name}-{seed}.png"));
    image.save(&path).unwrap();
    println!("{} (the highest point: {high:.0} m)", path.display());
}

fn window(map: &Heightmap, center: [f64; 3], cell: usize) -> Erosion {
    let window = Window::centered(center, N, cell, 1024 / cell);
    Erosion::window_alone(&WindowHeights::new(map, window))
}

/// Lays a range in parts of one radius, as the app does.
fn paint_range(
    map: &mut Heightmap,
    before: &Heightmap,
    mut strata: Option<Strata>,
    line: &RangeLine,
    amount: f64,
    rising: Option<RisingStroke>,
) -> Option<vale_terrain::RockMap> {
    map.range(&line.plan_between(0.0..line.length()));
    if let Some(mut rising) = rising {
        rising.range(line, true, strata.as_mut(), |step| {
            map.erode(&step);
            true
        });
        return strata.map(|strata| strata.finish(map));
    }
    let radius = line.spec().radius;
    // The erosion that cuts the new layers has finer cells.
    let (cell, gain, branching) = if strata.as_ref().is_some_and(Strata::lays) {
        (1, BELT_ERODE_GAIN, BELT_BRANCHING)
    } else {
        (2, 1.0, 0.0)
    };
    let mut erosion = window(before, whole_center(line), cell);
    erosion.set_branching(line.spec().seed, branching);
    let mut from = 0.0;
    while from < line.length() {
        let to = if line.length() - from < 2.0 * radius {
            line.length()
        } else {
            from + radius
        };
        if let Some(strata) = &mut strata {
            strata.range(line, from..to);
            erosion.set_rock(Some(strata.rock().clone()));
        }
        map.erode(&erode_range(&mut erosion, line, from..to, gain * amount));
        from = to;
    }
    let begin = std::time::Instant::now();
    let rock = strata.map(|strata| strata.finish(map));
    println!("the last rock: {:.3} s", begin.elapsed().as_secs_f64());
    rock
}

/// The middle of the line.
fn whole_center(line: &RangeLine) -> [f64; 3] {
    let brushes = line.brushes(0.0..line.length());
    brushes[brushes.len() / 2].center
}

/// Paints an uplift stroke in groups of stamps, as the app does.
fn paint_uplift(
    map: &mut Heightmap,
    before: &Heightmap,
    mut strata: Option<Strata>,
    (centers, middle): (&[[f64; 3]], [f64; 3]),
    [radius, height, amount, irregularity]: [f64; 4],
    (seed, shape): (u32, UpliftShape),
    rising: Option<RisingStroke>,
) -> Option<vale_terrain::RockMap> {
    let e = before.elevation();
    let mut erosion = window(before, middle, 1);
    erosion.set_branching(seed, 0.5);
    let stamp = |k: usize| Stamp {
        center: centers[k],
        radius,
        hardness: 0.3,
        flow: 1.0,
        mode: Mode::Uplift,
        level: 0,
        strength: SPACING * height * (1.0 + GAIN * amount) / e.meters_per_level(),
        lower: 0.0,
        talus: talus_levels(0.5, N, WORLD_KM * 1000.0, e),
        scale: 0.7 * radius,
        seed,
        motion: match k {
            0 => arc_motion(centers[1], centers[0]).map(|m| -m),
            _ => arc_motion(centers[k - 1], centers[k]),
        },
        ridged: false,
        invert: false,
        relief: (2.0 * amount).min(1.0),
        grain: 0.0,
        channel: Default::default(),
        inlet: Default::default(),
        irregularity,
        shape,
        profile: None,
        limits: Default::default(),
    };
    if let Some(mut rising) = rising {
        let stamps: Vec<Stamp> = (0..centers.len()).map(stamp).collect();
        rising.uplift(&stamps, true, strata.as_mut(), |_| true);
        let rects = stamps.iter().flat_map(|s| {
            let rects = map.stamp_plan(s).rects;
            rects.into_iter().enumerate()
        });
        let rects: Vec<_> = rects
            .filter_map(|(face, rect)| Some((face, rect?)))
            .collect();
        for (face, rect) in rects {
            let mut levels = Vec::new();
            rising.ground().read_rect(face, rect, &mut levels);
            map.store_rect(face, rect, &levels);
        }
        return strata.map(|strata| strata.finish(map));
    }
    let all: Vec<Stamp> = (0..centers.len()).map(stamp).collect();
    for stamps in all.chunks(GROUP) {
        for stamp in stamps {
            map.stamp(stamp);
        }
        if let Some(strata) = &mut strata {
            strata.uplift(stamps);
            erosion.set_rock(Some(strata.rock().clone()));
        }
        let brushes: Vec<ErodeBrush> = (stamps.iter())
            .map(|stamp| ErodeBrush {
                center: stamp.center,
                radius,
                hardness: stamp.hardness,
                flow: stamp.flow,
            })
            .collect();
        erosion.uplift(&brushes, &stamps[0]);
        let rate = amount * RATE * (radius / TEXEL / 16.0).sqrt() * stamps.len() as f64;
        map.erode(&erosion.steps(&brushes, rate, 4));
        map.stamp(&Stamp {
            mode: Mode::Weather,
            flow: amount,
            ..stamps[0]
        });
    }
    let begin = std::time::Instant::now();
    let rock = strata.map(|strata| strata.finish(map));
    println!("the last rock: {:.3} s", begin.elapsed().as_secs_f64());
    rock
}

/// Lays a belt of the folds brush along a path.
fn folds(map: &mut Heightmap, seed: u64, path: impl Fn(f64) -> [f64; 3]) {
    let spec = FoldsSpec {
        radius: 110.0 * TEXEL,
        intensity: FOLDS_INTENSITY,
        length: FOLDS_LENGTH,
        skew: 0.0,
        asymmetry: FOLDS_ASYMMETRY,
        height_m: FOLDS_HEIGHT_M,
        fold_m: FOLDS_FOLD_M,
        erosion: FOLDS_EROSION,
        taper: vale_terrain::Taper::ROUND,
        seed: seed as u32,
        limits: Default::default(),
        rain: Default::default(),
        channel: Default::default(),
    };
    let mut stroke = FoldsStroke::new(spec, map.snapshot(), CoarseHeights::new(map));
    for k in 0..=60 {
        stroke.push(path(f64::from(k) / 30.0 - 1.0));
    }
    stroke.end();
    while let Some(parts) = stroke.step() {
        for (face, rect, levels) in parts {
            map.store_rect(face, rect, &levels);
        }
    }
    map.set_rock(stroke.rock());
}

/// Goes over the land with the Erode mode.
fn erode(map: &mut Heightmap, center: [f64; 3], radius: f64) {
    let mut erosion = window(map, center, 1);
    erosion.set_branching(1, 0.5);
    erosion.set_rock(map.rock().cloned());
    let brush = ErodeBrush {
        center,
        radius,
        hardness: 0.6,
        flow: 1.0,
    };
    map.begin_stroke_with(Mode::Erode.rock_rule(), 0, 0.0);
    for _ in 0..6 {
        map.erode(&erosion.steps(&[brush], 4.0, 1));
    }
    map.end_stroke();
}
