//! Paints a sea floor brush mode at the scale of the app and saves it next
//! to a GEBCO region at the same cell size, for a comparison by eye.
//!
//! ```sh
//! cargo run --release -p vale-terrain --example sea_look -- MODE [SEED]
//! ```
//!
//! MODE is `abyssal`, `seamounts`, `ridge`, `plateau`, `scarp`, `trench`,
//! `backarc`, `hotspot`, `margin`, `chain`, or `all`. SEED is 0 if it is not given. The picture
//! is `target/sea-look/MODE-SEED.png`, with the painted floor on the left.
//! The GEBCO regions go to `target/gebco/look`, and `curl` fetches each
//! region that is not there yet.
//!
//! The scale of the app is a world radius of 6,371 km and a face of 8,192
//! texels. Each mode has the default settings of the app, with a hardness of
//! 0.3 and a flow of 1. The Margin mode paints along the outer edge of a
//! shelf. The Trench mode has its arc on, and it paints over abyssal hills
//! and seamounts on the incoming plate. The mode `backarc` is the Trench
//! mode with its back-arc basin on, next to the Mariana Trough.
//!
//! The mode `chain` is the Hotspot track mode with its reefs on, along a
//! stroke of 2,550 km, next to the Hawaiian Ridge from Kure Atoll to the
//! Big Island, with cells of 6 km. It prints the shape of the old chain and
//! of the young chain next to those of GEBCO.

use std::path::{Path, PathBuf};
use std::process::Command;

use vale_terrain::math::{V3, add, angle, cross, lonlat_to_dir, normalize, scale};
use vale_terrain::{
    AbyssalHills, AbyssalStroke, CHANNEL_WIDTH_KM, ChannelShape, Elevation, Erosion, FLOODPLAIN_KM,
    FarSide, HOTSPOT_HEIGHT_M, HOTSPOT_RADIUS_KM, HOTSPOT_SPEED_MM, Heightmap, Hotspot,
    HotspotLine, LINE_SPACING, Limits, MAX_RIDGE_RADIUS, MAX_TRENCH_RADIUS, Margin, MarginStroke,
    PLATEAU_AGE_MYR, PLATEAU_HEIGHT_M, Patch, Plateau, PlateauStroke, Rain, Ridge, RidgeLine,
    SCARP_DROP_M, SCARP_WIDTH_KM, Scarp, ScarpStroke, SeamountStroke, Seamounts, Trench,
    TrenchLine, TrenchMargin, TrenchSide, Window, WindowHeights, erode_hotspot, erode_margin,
    erode_trench, hotspot_window, margin_window, trench_window,
};

/// The radius of the world, in kilometers.
const KM: f64 = 6371.0;
/// The face size of the heightmap, in texels.
const FACE: usize = 8192;
/// The cell of each picture, in meters: the GEBCO grid at a stride of 3.
const CELL_M: f64 = 1390.0;
/// The stride of the GEBCO grid and the cell of the picture of the whole
/// chain of the mode `chain`.
const CHAIN_STRIDE: usize = 13;
const CHAIN_CELL_M: f64 = 6020.0;
/// The side of each picture, in cells.
const SIZE: usize = 512;
const HARDNESS: f64 = 0.3;
const FLOW: f64 = 1.0;
/// The erosion setting of the app.
const EROSION: f64 = 0.5;
/// The spacing of the stamps of the stamp modes, as a part of the radius.
const STAMP_SPACING: f64 = 0.12;
/// The brush radius of the stamp modes, in kilometers.
const BRUSH_KM: f64 = 150.0;
/// The radius of the curve of the trench stroke, in kilometers.
const TRENCH_CURVE_KM: f64 = 1500.0;
/// The distance east of the middle of the trench of the back-arc picture,
/// in kilometers. In the Mariana region, the trench is about this far east
/// of the middle, and the trough is near the middle.
const BACK_ARC_TRENCH_KM: f64 = 300.0;

/// A GEBCO region: the name, and the center as a longitude and a latitude.
struct Region(&'static str, f64, f64);

const MODES: [(&str, Region); 10] = [
    ("abyssal", Region("epr", -105.35, 11.6)),
    ("seamounts", Region("epr", -105.35, 11.6)),
    ("ridge", Region("mar", -45.0, 26.5)),
    ("plateau", Region("manihiki", -161.0, -11.0)),
    ("scarp", Region("manihiki", -161.0, -11.0)),
    ("trench", Region("aleutian", -172.0, 51.0)),
    ("backarc", Region("mariana", 144.5, 18.0)),
    ("hotspot", Region("hawaii", -157.3, 20.6)),
    ("margin", Region("useast", -72.4, 38.3)),
    ("chain", Region("hawaiian-ridge", -164.4, 24.0)),
];

/// The stroke of the mode `chain`, in kilometers east and north of the
/// middle, from its old end to the hotspot. It has the trend of the
/// Hawaiian Ridge.
const CHAIN_STROKE: [(f64, f64); 2] = [(-1200.0, 500.0), (1150.0, -490.0)];

/// Kure Atoll, Kauai, and the Big Island in the GEBCO picture of the mode
/// `chain`, in kilometers east and north of its middle.
const KURE: (f64, f64) = (-1412.0, 489.0);
const KAUAI: (f64, f64) = (488.0, -222.0);
const HAWAII: (f64, f64) = (955.0, -523.0);

/// Prints the shape of a chain from `a` to `b`, in kilometers east and
/// north of the middle of a picture: the highest ground across the chain
/// at each 10 km along it, and the width of the ground above -3,000 m.
fn chain_stats(name: &str, heights: &[f32], cell_m: f64, a: (f64, f64), b: (f64, f64)) {
    let n = SIZE as f64;
    let at = |e: f64, north: f64| {
        let x = (e * 1000.0 / cell_m + 0.5 * n).clamp(0.0, n - 1.0) as usize;
        let y = (north * 1000.0 / cell_m + 0.5 * n).clamp(0.0, n - 1.0) as usize;
        f64::from(heights[y * SIZE + x])
    };
    let length = (b.0 - a.0).hypot(b.1 - a.1);
    let (ue, un) = ((b.0 - a.0) / length, (b.1 - a.1) / length);
    let (mut crest, mut widths) = (Vec::new(), Vec::new());
    for k in 0..(length / 10.0) as usize {
        let t = 10.0 * k as f64;
        let (pe, pn) = (a.0 + t * ue, a.1 + t * un);
        let mut best = f64::MIN;
        let mut shallow = 0.0;
        for d in (-150..=150).step_by(5) {
            let d = f64::from(d);
            let h = at(pe - d * un, pn + d * ue);
            best = best.max(h);
            if h > -3000.0 {
                shallow += 5.0;
            }
        }
        crest.push(best);
        widths.push(shallow);
    }
    // The longest run of the crest below -3,000 m, and the summits: highs
    // above -2,000 m with a saddle at least 500 m deeper on each side.
    let mut run = 0.0f64;
    let mut longest = 0.0f64;
    for &c in &crest {
        run = if c < -3000.0 { run + 10.0 } else { 0.0 };
        longest = longest.max(run);
    }
    let mut summits = 0;
    let mut low_since = f64::MAX;
    let mut high: Option<f64> = None;
    for &c in &crest {
        match high {
            Some(h) if c > h => high = Some(c),
            Some(h) if c < h - 500.0 => {
                if low_since < h - 500.0 && h > -2000.0 {
                    summits += 1;
                }
                low_since = c;
                high = None;
            }
            Some(_) => {}
            None if c > low_since + 500.0 => high = Some(c),
            None => low_since = low_since.min(c),
        }
    }
    eprintln!(
        "{name}: longest gap below -3000 m {longest:.0} km, {:.1} summits per 1000 km",
        f64::from(summits) / length * 1000.0
    );
    let part = |f: &dyn Fn(f64) -> bool| {
        crest.iter().filter(|&&c| f(c)).count() as f64 / crest.len() as f64
    };
    let mut sorted = crest.clone();
    sorted.sort_by(f64::total_cmp);
    let pct = |v: &[f64], p: f64| v[((v.len() - 1) as f64 * p) as usize];
    widths.sort_by(f64::total_cmp);
    eprintln!(
        "{name}: {length:.0} km, crest p10 {:.0} m, median {:.0} m, p90 {:.0} m; above -1000 m {:.2}, above -2000 m {:.2}, below -3000 m {:.2}; width above -3000 m median {:.0} km, p90 {:.0} km",
        pct(&sorted, 0.1),
        pct(&sorted, 0.5),
        pct(&sorted, 0.9),
        part(&|c| c > -1000.0),
        part(&|c| c > -2000.0),
        part(&|c| c < -3000.0),
        pct(&widths, 0.5),
        pct(&widths, 0.9),
    );
}

/// The stride of the GEBCO grid and the cell of the picture of a mode.
fn scale_of(mode: &str) -> (usize, f64) {
    if mode == "chain" {
        (CHAIN_STRIDE, CHAIN_CELL_M)
    } else {
        (3, CELL_M)
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: sea_look MODE [SEED]";
    let mode = args.first().expect(usage).as_str();
    let seed: u32 = args.get(1).map_or(0, |s| s.parse().expect(usage));
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    let modes: Vec<_> = MODES
        .iter()
        .filter(|(name, _)| mode == "all" || *name == mode)
        .collect();
    if modes.is_empty() {
        eprintln!("unknown mode: {mode}");
        std::process::exit(2);
    }
    for (name, region) in modes {
        let (stride, cell_m) = scale_of(name);
        let gebco_heights = gebco(&root.join("gebco/look"), region, stride);
        let gebco = draw(&gebco_heights, cell_m);
        let t = std::time::Instant::now();
        let map = paint(name, seed);
        let patch = Patch::from_heightmap(&map, lonlat_to_dir(0.0, 0.0), KM, SIZE, cell_m);
        let painted = draw(&patch.heights, cell_m);
        let gap = 12;
        let mut out = image::RgbImage::from_pixel(
            2 * SIZE as u32 + gap,
            SIZE as u32,
            image::Rgb([255, 255, 255]),
        );
        image::imageops::replace(&mut out, &painted, 0, 0);
        image::imageops::replace(&mut out, &gebco, i64::from(SIZE as u32 + gap), 0);
        if *name == "chain" {
            // The old part of the chain, and the young part of about
            // 600 km at the hotspot.
            let old = |a: (f64, f64), b: (f64, f64)| {
                let t = 1.0 - 600.0 / (b.0 - a.0).hypot(b.1 - a.1);
                (a, (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1)))
            };
            let (a, b) = old(CHAIN_STROKE[0], CHAIN_STROKE[1]);
            chain_stats("painted old", &patch.heights, cell_m, a, b);
            chain_stats("painted young", &patch.heights, cell_m, b, CHAIN_STROKE[1]);
            chain_stats("GEBCO Kure to Kauai", &gebco_heights, cell_m, KURE, KAUAI);
            chain_stats(
                "GEBCO Kauai to Hawaii",
                &gebco_heights,
                cell_m,
                KAUAI,
                HAWAII,
            );
        }
        let dir = root.join("sea-look");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{name}-{seed}.png"));
        out.save(&path).unwrap();
        eprintln!("{} in {:.0} s", path.display(), t.elapsed().as_secs_f64());
    }
}

/// Draws a grid with row 0 at the south, with tints from -6,000 m to 0 m,
/// land in tan, and a hillshade from the northwest with a vertical
/// exaggeration of 2.
fn draw(heights: &[f32], cell_m: f64) -> image::RgbImage {
    let n = SIZE;
    let at = |x: usize, y: usize| f64::from(heights[y.min(n - 1) * n + x.min(n - 1)]);
    let mut image = image::RgbImage::new(n as u32, n as u32);
    for y in 0..n {
        for x in 0..n {
            let z = at(x, y);
            let dx = (at(x + 1, y) - at(x.saturating_sub(1), y)) / cell_m;
            let dy = (at(x, y + 1) - at(x, y.saturating_sub(1))) / cell_m;
            let shade = ((dx - dy) * 0.707 + 1.0) / (1.0 + dx * dx + dy * dy).sqrt() * 0.707;
            let t = ((z + 6000.0) / 6000.0).clamp(0.0, 1.0);
            let tint = if z > 0.0 {
                [150.0, 140.0, 110.0]
            } else {
                [30.0 + 140.0 * t, 60.0 + 140.0 * t, 130.0 + 100.0 * t]
            };
            let k = (0.35 + 0.9 * shade).clamp(0.0, 1.3);
            let p = tint.map(|c| (c * k).clamp(0.0, 255.0) as u8);
            image.put_pixel(x as u32, (n - 1 - y) as u32, image::Rgb(p));
        }
    }
    image
}

/// The middle `SIZE` by `SIZE` cells of the GEBCO grid of a region, with
/// square cells and row 0 at the south. Fetches the grid if it is not in
/// `dir`.
fn gebco(dir: &Path, Region(name, lon, lat): &Region, stride: usize) -> Vec<f32> {
    let path = dir.join(format!("{name}.asc"));
    if !path.exists() {
        fetch(&path, *lon, *lat, stride);
    }
    let text = std::fs::read_to_string(&path).unwrap();
    let mut lines = text.lines();
    let mut head = std::collections::HashMap::new();
    for _ in 0..6 {
        let mut it = lines.next().unwrap().split_whitespace();
        let key = it.next().unwrap().to_string();
        head.insert(key, it.next().unwrap().parse::<f64>().unwrap());
    }
    let (nc, nr) = (head["ncols"] as usize, head["nrows"] as usize);
    let rows: Vec<Vec<f32>> = lines
        .map(|l| l.split_whitespace().map(|v| v.parse().unwrap()).collect())
        .collect();
    let k = lat.to_radians().cos();
    let (j0, i0) = ((nr - SIZE) / 2, (nc as f64 * k - SIZE as f64) as usize / 2);
    let mut heights = Vec::with_capacity(SIZE * SIZE);
    for j in 0..SIZE {
        // The rows of the file run from north to south.
        let row = &rows[nr - 1 - (j0 + j)];
        for i in 0..SIZE {
            heights.push(row[(((i0 + i) as f64 / k) as usize).min(nc - 1)]);
        }
    }
    heights
}

/// Fetches the GEBCO 2020 grid around a center at a stride, to `path`. At
/// a stride of 3, the cells are 0.0125 degrees. The grid has `SIZE` rows
/// and some more.
fn fetch(path: &PathBuf, lon: f64, lat: f64, stride: usize) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let half = 4.25 * stride as f64 / 3.0;
    // The grid is a little wider than the picture, so a region near the
    // date line does not cross it.
    let cell_deg = stride as f64 / 240.0;
    let half_lon = 0.51 * SIZE as f64 * cell_deg / lat.to_radians().cos();
    let url = format!(
        "https://coastwatch.pfeg.noaa.gov/erddap/griddap/GEBCO_2020.esriAscii?\
         elevation%5B({:.3}):{stride}:({:.3})%5D%5B({:.3}):{stride}:({:.3})%5D",
        lat - half,
        lat + half,
        lon - half_lon,
        lon + half_lon
    );
    eprintln!("fetching {url}");
    let status = Command::new("curl")
        .args(["-sSf", "-m", "600", "-o"])
        .arg(path)
        .arg(&url)
        .status()
        .expect("curl");
    assert!(status.success(), "the fetch failed");
}

fn paint(mode: &str, seed: u32) -> Heightmap {
    let s = Strokes { seed };
    match mode {
        "abyssal" => s.abyssal(),
        "seamounts" => s.seamounts(),
        "ridge" => s.ridge(),
        "plateau" => s.plateau(),
        "scarp" => s.scarp(),
        "trench" => s.trench(0.0, false),
        "backarc" => s.trench(BACK_ARC_TRENCH_KM, true),
        "hotspot" => s.hotspot(&[(-600.0, 150.0), (250.0, -100.0)], false, -5000.0),
        // The floor of the chain is at the depth of floor of the Age
        // setting by GDH1, as the floor near Hawaii is.
        "chain" => s.hotspot(&CHAIN_STROKE, true, -5448.0),
        "margin" => s.margin(),
        _ => unreachable!(),
    }
}

fn elev() -> Elevation {
    Elevation::default()
}

fn flat(m: f64) -> Heightmap {
    Heightmap::new(FACE, elev().level(m))
}

/// The place `east` and `north` kilometers from the middle of the picture.
fn at(east: f64, north: f64) -> V3 {
    let c = lonlat_to_dir(0.0, 0.0);
    let e = normalize(cross([0.0, 0.0, 1.0], c));
    let n = cross(c, e);
    normalize(add(c, add(scale(e, east / KM), scale(n, north / KM))))
}

/// Points along the polyline through the places in kilometers, `spacing`
/// radians apart, as the pen samples become stamps.
fn path(points: &[(f64, f64)], spacing: f64) -> Vec<V3> {
    let dirs: Vec<V3> = points.iter().map(|&(e, n)| at(e, n)).collect();
    let mut out = vec![dirs[0]];
    let mut carry = 0.0;
    for w in dirs.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = angle(a, b);
        let tangent = cross(normalize(cross(a, b)), a);
        let mut s = spacing - carry;
        while s <= len {
            out.push(add(scale(a, s.cos()), scale(tangent, s.sin())));
            s += spacing;
        }
        carry = len - (s - spacing);
    }
    out
}

/// Back-and-forth passes north and south, `step` km apart, from `-reach`
/// to `reach` km on both axes.
fn passes(reach: f64, step: f64) -> Vec<(f64, f64)> {
    let mut points = Vec::new();
    let mut x = -reach;
    let mut up = true;
    while x <= reach + 1e-9 {
        let (a, b) = if up { (-reach, reach) } else { (reach, -reach) };
        points.push((x, a));
        points.push((x, b));
        up = !up;
        x += step;
    }
    points
}

/// The erosion that the app sets up for a margin, a hotspot track, or the
/// arc of a trench, at the default branching.
fn erosion(map: &Heightmap, window: Window, seed: u32) -> Erosion {
    let mut erosion = Erosion::window_alone(&WindowHeights::new(map, window));
    erosion.set_limits(Limits::default());
    erosion.set_rain(Rain::default());
    erosion.set_channel(ChannelShape::new(CHANNEL_WIDTH_KM, FLOODPLAIN_KM, KM));
    erosion.set_branching(seed, 0.5);
    erosion
}

/// The strokes of the modes, with the seed of the strokes.
struct Strokes {
    seed: u32,
}

impl Strokes {
    fn abyssal(&self) -> Heightmap {
        let mut map = flat(-4000.0);
        let spec = AbyssalHills {
            rate: 60.0,
            hills: 1.0,
            fit: true,
            scale: 1.0,
            length: 1.0,
            warp: 0.0,
            world_km: KM,
            seed: self.seed,
            limits: Limits::default(),
        };
        let r = BRUSH_KM / KM;
        let mut stroke = AbyssalStroke::new(spec, FACE, elev());
        let plans: Vec<_> = path(&passes(400.0, 160.0), r * STAMP_SPACING)
            .into_iter()
            .map(|c| stroke.stamp(c, r, HARDNESS, FLOW))
            .filter(|p| !p.is_empty())
            .collect();
        map.begin_stroke();
        for plan in &plans {
            map.abyssal(plan);
        }
        map.end_stroke();
        map
    }

    fn seamounts(&self) -> Heightmap {
        let mut map = flat(-4500.0);
        let spec = Seamounts {
            density: 50.0,
            height_m: 400.0,
            age_myr: 60.0,
            world_km: KM,
            seed: self.seed,
            limits: Limits::default(),
        };
        let r = BRUSH_KM / KM;
        let mut stroke = SeamountStroke::new(spec, FACE);
        let plans: Vec<_> = path(&passes(400.0, 160.0), r * STAMP_SPACING)
            .into_iter()
            .map(|c| stroke.stamp(&map, c, r, HARDNESS, FLOW))
            .filter(|p| !p.is_empty())
            .collect();
        map.begin_stroke();
        for plan in &plans {
            map.seamounts(plan);
        }
        map.end_stroke();
        map
    }

    /// A stroke through the middle at the largest radius. It runs 22 degrees
    /// east of north, as the axis of the GEBCO region does.
    fn ridge(&self) -> Heightmap {
        let mut map = flat(-4500.0);
        let radius = MAX_RIDGE_RADIUS;
        let spec = Ridge {
            radius,
            crest: elev().level(-1500.0),
            segment: 400.0 / KM,
            offset: 100.0 / KM,
            spread: 0.5 * 25.0 / KM,
            magma: 0.0,
            world_km: KM,
            seed: self.seed,
            limits: Limits::default(),
            hills: 1.0,
            fit: true,
            scale: 1.0,
            length: 1.0,
            warp: 0.0,
        };
        let mut line = RidgeLine::new(spec, FACE, elev());
        let (east, north) = (
            1500.0 * 22f64.to_radians().sin(),
            1500.0 * 22f64.to_radians().cos(),
        );
        for p in path(&[(-east, -north), (east, north)], LINE_SPACING * radius) {
            line.push(p, FLOW);
        }
        map.begin_stroke();
        let mut from = 0;
        while from < line.len() {
            let plan = line.plan(from);
            map.ridge(&plan);
            from = plan.end;
        }
        map.end_stroke();
        map
    }

    /// A short scribble that fills an area of about 300 km.
    fn plateau(&self) -> Heightmap {
        let mut map = flat(-5000.0);
        let spec = Plateau {
            height_m: PLATEAU_HEIGHT_M,
            age_myr: PLATEAU_AGE_MYR,
            world_km: KM,
            seed: self.seed,
            limits: Limits::default(),
        };
        let r = BRUSH_KM / KM;
        let scribble = [
            (-50.0, -50.0),
            (50.0, -50.0),
            (-50.0, 0.0),
            (50.0, 0.0),
            (-50.0, 50.0),
            (50.0, 50.0),
        ];
        let mut stroke = PlateauStroke::new(spec, FACE);
        let plans: Vec<_> = path(&scribble, r * STAMP_SPACING)
            .into_iter()
            .map(|c| stroke.stamp(&map, c, r, HARDNESS, FLOW))
            .filter(|p| !p.is_empty())
            .collect();
        map.begin_stroke();
        for plan in &plans {
            map.plateau(plan);
        }
        map.end_stroke();
        map
    }

    fn scarp(&self) -> Heightmap {
        let mut map = flat(-4000.0);
        let spec = Scarp {
            drop_m: SCARP_DROP_M,
            width_km: SCARP_WIDTH_KM,
            steps: 1,
            scars: false,
            world_km: KM,
            seed: self.seed,
            limits: Limits::default(),
        };
        let r = BRUSH_KM / KM;
        let mut stroke = ScarpStroke::new(spec, FACE, elev());
        let plans: Vec<_> = path(&[(0.0, -450.0), (0.0, 450.0)], r * STAMP_SPACING)
            .into_iter()
            .map(|c| stroke.stamp(&map, c, r, HARDNESS, FLOW))
            .filter(|p| !p.is_empty())
            .collect();
        map.begin_stroke();
        for plan in &plans {
            map.scarp(plan);
        }
        map.end_stroke();
        map
    }

    /// Abyssal hills and seamounts east of a trench `east` kilometers east
    /// of the middle, with the default settings, as strokes along arcs that
    /// follow the trench.
    fn incoming(&self, map: &mut Heightmap, east: f64) {
        let r = BRUSH_KM / KM;
        // Arcs around the center of the curve of the trench, back and forth.
        let mut points = Vec::new();
        for (i, d) in [60.0, 200.0, 340.0].into_iter().enumerate() {
            let radius = TRENCH_CURVE_KM + d;
            let mut arc: Vec<(f64, f64)> = (-8..=8)
                .map(|k| {
                    let angle = f64::from(k) * 500.0 / radius / 8.0;
                    (
                        east + radius * angle.cos() - TRENCH_CURVE_KM,
                        radius * angle.sin(),
                    )
                })
                .collect();
            if i % 2 == 1 {
                arc.reverse();
            }
            points.extend(arc);
        }
        let centers = path(&points, r * STAMP_SPACING);
        let hills = AbyssalHills {
            rate: 60.0,
            hills: 1.0,
            fit: true,
            scale: 1.0,
            length: 1.0,
            warp: 0.0,
            world_km: KM,
            seed: self.seed,
            limits: Limits::default(),
        };
        let mut stroke = AbyssalStroke::new(hills, FACE, elev());
        map.begin_stroke();
        for &c in &centers {
            let plan = stroke.stamp(c, r, HARDNESS, FLOW);
            if !plan.is_empty() {
                map.abyssal(&plan);
            }
        }
        map.end_stroke();
        let spec = Seamounts {
            density: 50.0,
            height_m: 400.0,
            age_myr: 60.0,
            world_km: KM,
            seed: self.seed,
            limits: Limits::default(),
        };
        let mut stroke = SeamountStroke::new(spec, FACE);
        map.begin_stroke();
        for &c in &centers {
            let plan = stroke.stamp(map, c, r, HARDNESS, FLOW);
            if !plan.is_empty() {
                map.seamounts(&plan);
            }
        }
        map.end_stroke();
    }

    /// A stroke north `east` kilometers east of the middle at the largest
    /// radius, with the arc, the erosion of the arc, and the back-arc basin
    /// if `back_arc`. The stroke is an arc of a circle of
    /// `TRENCH_CURVE_KM`, convex toward the incoming plate, as the
    /// Aleutian Trench and the Mariana Trench are.
    fn trench(&self, east: f64, back_arc: bool) -> Heightmap {
        let mut map = flat(-5000.0);
        self.incoming(&mut map, east);
        let radius = MAX_TRENCH_RADIUS;
        let spec = Trench {
            radius,
            depth_m: 2000.0,
            age_myr: 100.0,
            side: TrenchSide::Left,
            margin: TrenchMargin::Accretionary,
            arc: true,
            dip_deg: 30.0,
            back_arc,
            far_side: FarSide::RemnantArc,
            bend: 1.0,
            gap_km: 60.0,
            world_km: KM,
            seed: self.seed,
            limits: Limits::default(),
        };
        let mut line = TrenchLine::new(spec, FACE, elev());
        let curve: Vec<(f64, f64)> = (-8..=8)
            .map(|i| {
                let angle = f64::from(i) * 800.0 / TRENCH_CURVE_KM / 8.0;
                (
                    east + TRENCH_CURVE_KM * (angle.cos() - 1.0),
                    TRENCH_CURVE_KM * angle.sin(),
                )
            })
            .collect();
        for p in path(&curve, LINE_SPACING * radius) {
            line.push(p, FLOW);
        }
        let mut erosion = erosion(&map, trench_window(&line, FACE), self.seed);
        let step = erode_trench(&mut erosion, &line, EROSION);
        map.begin_stroke();
        let mut from = 0;
        while from < line.len() {
            let plan = line.plan(from);
            map.trench(&plan);
            from = plan.end;
        }
        map.erode(&step);
        map.end_stroke();
        map
    }

    /// A hotspot track along a path of places in kilometers east and north
    /// of the middle, from its old end to the hotspot.
    fn hotspot(&self, places: &[(f64, f64)], reefs: bool, floor_m: f64) -> Heightmap {
        let mut map = flat(floor_m);
        let radius = HOTSPOT_RADIUS_KM / KM;
        let spec = Hotspot {
            radius,
            height_m: HOTSPOT_HEIGHT_M,
            speed_mm: HOTSPOT_SPEED_MM,
            reefs,
            age_myr: 90.0,
            world_km: KM,
            seed: self.seed,
            limits: Limits::default(),
        };
        let mut line = HotspotLine::new(spec, FACE);
        for p in path(places, LINE_SPACING * radius) {
            line.push(p, FLOW);
        }
        // The heightmap holds the ground from before the stroke.
        line.finish(&map);
        let mut erosion = erosion(&map, hotspot_window(&line, FACE), self.seed);
        let step = erode_hotspot(&mut erosion, &line, EROSION);
        map.begin_stroke();
        let mut from = 0;
        while from < line.len() {
            let plan = line.plan(from);
            map.hotspot(&plan);
            from = plan.end;
        }
        map.erode(&step);
        map.end_stroke();
        map
    }

    /// Land in the west third of the picture, a shelf at 100 m for 150 km
    /// east of the coast, and deep sea beyond it. The stroke runs north
    /// along the outer edge of the shelf.
    fn margin(&self) -> Heightmap {
        const COAST_KM: f64 = -356.0 + 712.0 / 3.0;
        const SHELF_KM: f64 = 150.0;
        let mut map = flat(-4500.0);
        let land = elev().level(200.0);
        let shelf = elev().level(-100.0);
        let lon_of = |km: f64| (km / KM).to_degrees();
        let corners = [
            map.texel_of(lonlat_to_dir(-12.0, -12.0)),
            map.texel_of(lonlat_to_dir(12.0, 12.0)),
            map.texel_of(lonlat_to_dir(-12.0, 12.0)),
            map.texel_of(lonlat_to_dir(12.0, -12.0)),
        ];
        assert!(corners.iter().all(|c| c.0 == 0));
        let x = corners.map(|c| c.1);
        let y = corners.map(|c| c.2);
        for ty in *y.iter().min().unwrap()..=*y.iter().max().unwrap() {
            for tx in *x.iter().min().unwrap()..=*x.iter().max().unwrap() {
                let d = map.texel_dir(0, tx, ty);
                let lon = d[1].atan2(d[0]).to_degrees();
                if lon < lon_of(COAST_KM) {
                    map.set(0, tx, ty, land);
                } else if lon < lon_of(COAST_KM + SHELF_KM) {
                    map.set(0, tx, ty, shelf);
                }
            }
        }
        let spec = Margin {
            shelf_m: -130.0,
            world_km: KM,
            seed: self.seed,
            limits: Limits::default(),
        };
        let r = BRUSH_KM / KM;
        let line_x = COAST_KM + SHELF_KM;
        let mut stroke = MarginStroke::new(spec, FACE);
        let plans: Vec<_> = path(&[(line_x, -450.0), (line_x, 450.0)], r * STAMP_SPACING)
            .into_iter()
            .map(|c| stroke.stamp(&map, c, r, HARDNESS, FLOW))
            .filter(|p| !p.is_empty())
            .collect();
        let mut erosion = erosion(&map, margin_window(&plans, FACE), self.seed);
        let step = erode_margin(&mut erosion, &plans, EROSION);
        map.begin_stroke();
        for plan in &plans {
            map.margin(plan);
        }
        map.erode(&step);
        map.end_stroke();
        map
    }
}
