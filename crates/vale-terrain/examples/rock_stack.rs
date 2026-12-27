//! A throwaway prototype: each rock cell has its own stack of rock pieces.
//!
//! A stroke that lifts the land adds rock at the bottom of each cell, as thick
//! as the lift there. Erosion takes rock from the top. Lava goes on top.
//! The models are `stroke` (new rock for each stroke), `place` (the rock comes
//! from the seed and the place), `join` (a stroke goes on with the rock that it
//! overlaps, or else brings new rock), and `list` (one list for the world).
//!
//! `cargo run --release -p vale-terrain --example rock_stack -- dabs join 1`

use std::f64::consts::{FRAC_PI_2, TAU};
use std::path::PathBuf;
use std::sync::Arc;

use image::{Rgb, RgbImage};
use vale_terrain::{
    Elevation, ErodeBrush, Erosion, Heightmap, RockGround, RockList, RockMap, RockRule, Window,
    WindowHeights, face_dir, face_of, unwarp, warp,
};

const N: usize = 8192;
const WIDE: usize = 760;
const HIGH: usize = 560;
/// The ground around the picture, in texels.
const PAD: usize = 230;
const RELIEF: f64 = 9.0 / 2440.0;
const SEA: [f64; 3] = [25.0, 40.0, 95.0];
/// The side of a rock cell, in texels.
const CELL: usize = 2;
const CW: usize = ALL_W / CELL;
const CH: usize = ALL_H / CELL;
/// The most pieces in a cell.
const MOST: usize = 12;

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

/// The first texel of the ground around the picture.
const X0: usize = N / 2 - WIDE / 2 - PAD;
const Y0: usize = N / 2 - HIGH / 2 - PAD;
const ALL_W: usize = WIDE + 2 * PAD;
const ALL_H: usize = HIGH + 2 * PAD;

fn dir(x: f64, y: f64) -> [f64; 3] {
    let flat = |p: f64, first: usize| unwarp((p + first as f64 + 0.5) / N as f64 * 2.0 - 1.0);
    face_dir(0, flat(x, X0), flat(y, Y0))
}

type P = (f64, f64);

/// The rock types. 0 is the plain rock of land that nobody painted, 1 to 5
/// are hard, 6 to 10 are soft, 11 is lava, and 12 is loose material.
const HARDNESS: [f64; 13] = [
    0.3, 0.95, 0.8, 0.88, 1.0, 0.75, 0.05, 0.15, 0.0, 0.2, 0.1, 0.95, 0.0,
];
const COLOR: [[f64; 3]; 13] = [
    [176.0, 176.0, 170.0],
    [58.0, 92.0, 140.0],
    [84.0, 70.0, 128.0],
    [40.0, 116.0, 120.0],
    [110.0, 64.0, 96.0],
    [70.0, 78.0, 92.0],
    [246.0, 224.0, 160.0],
    [240.0, 180.0, 110.0],
    [222.0, 214.0, 190.0],
    [232.0, 150.0, 120.0],
    [212.0, 200.0, 110.0],
    [214.0, 52.0, 24.0],
    [250.0, 250.0, 90.0],
];
const LAVA: u8 = 11;
const LOOSE: u8 = 12;

#[derive(Clone, Copy, PartialEq)]
enum Model {
    Stroke,
    Place,
    Join,
    List,
}

/// The rock of one cell.
#[derive(Clone, Default)]
struct Column {
    /// The type and the thickness in meters, from the top down. The sum is
    /// the ground in whole meters. An untouched cell has no pieces, and it is
    /// plain rock.
    pieces: Vec<(u8, u16)>,
    /// The meters of rock that strokes added at the bottom.
    added: u16,
    /// The source of the rock at the bottom. 0 is none.
    source: u8,
}

impl Column {
    fn start(&mut self, ground: u16) {
        if self.pieces.is_empty() && self.added == 0 && ground > 0 {
            self.pieces.push((0, ground));
        }
    }

    fn add_bottom(&mut self, kind: u8, thick: u16) {
        match self.pieces.last_mut() {
            Some(last) if last.0 == kind => last.1 += thick,
            _ => self.pieces.push((kind, thick)),
        }
    }

    fn add_top(&mut self, kind: u8, thick: u16) {
        match self.pieces.first_mut() {
            Some(first) if first.0 == kind => first.1 += thick,
            _ => self.pieces.insert(0, (kind, thick)),
        }
    }

    fn take_top(&mut self, mut depth: u16) {
        while depth > 0 && !self.pieces.is_empty() {
            let part = depth.min(self.pieces[0].1);
            self.pieces[0].1 -= part;
            depth -= part;
            if self.pieces[0].1 == 0 {
                self.pieces.remove(0);
            }
        }
        // Two pieces of one type can now touch.
        self.pieces.dedup_by(|b, a| {
            a.0 == b.0 && {
                a.1 += b.1;
                true
            }
        });
    }

    fn take_bottom(&mut self, mut depth: u16) {
        self.added = self.added.saturating_sub(depth);
        while depth > 0 && !self.pieces.is_empty() {
            let last = self.pieces.last_mut().unwrap();
            let part = depth.min(last.1);
            last.1 -= part;
            depth -= part;
            if last.1 == 0 {
                self.pieces.pop();
            }
        }
    }

    /// Merges the thinnest piece into a neighbor until the cell has few.
    fn limit(&mut self) {
        while self.pieces.len() > MOST {
            let k = (0..self.pieces.len())
                .min_by_key(|&k| self.pieces[k].1)
                .unwrap();
            let thin = self.pieces.remove(k);
            let to = if k == 0 { 0 } else { k - 1 };
            self.pieces[to].1 += thin.1;
        }
        self.pieces.dedup_by(|b, a| {
            a.0 == b.0 && {
                a.1 += b.1;
                true
            }
        });
    }

    /// The type at a height. Above the ground, it is the top piece.
    fn kind(&self, height: f64) -> u8 {
        let mut top: f64 = self.pieces.iter().map(|p| f64::from(p.1)).sum();
        for &(kind, thick) in &self.pieces {
            top -= f64::from(thick);
            if height >= top {
                return kind;
            }
        }
        self.pieces.last().map_or(0, |p| p.0)
    }
}

/// The layers of a source at a place, from the top down: the type, and the
/// depth of the bottom in meters.
fn layers(source: u8, seed: u64, x: f64, y: f64, depth: u16) -> Vec<(u8, u16)> {
    let s = seed * 7919 + u64::from(source) * 104_729;
    let first = u64::from(hash(1, 1, s) > 0.5);
    let mut out = Vec::new();
    let (mut bottom, mut k) = (0.0, 0u64);
    while out.last().is_none_or(|l: &(u8, u16)| l.1 < depth) {
        let r = |part: i64| hash(k as i64, part, s + 13);
        let hard = (k + first).is_multiple_of(2);
        let mean = if hard {
            200.0 + 350.0 * r(1)
        } else {
            250.0 + 600.0 * r(1)
        };
        // Each layer has its own noise, so a layer can end at a place.
        let vary = 1.0 + 1.5 * noise(x / 420.0, y / 420.0, s + 100 + k);
        bottom += mean * vary.max(0.0);
        let kind = (if hard { 1 } else { 6 }) + (r(2) * 5.0) as u8;
        out.push((kind, bottom.round() as u16));
        k += 1;
    }
    out
}

struct World {
    map: Heightmap,
    model: Model,
    seed: u64,
    cells: Vec<Column>,
    strokes: u8,
    /// The last new source.
    sources: u8,
}

/// The part of a lift at a distance from the pen line.
fn dome(far: f64, reach: f64) -> f64 {
    let t = (1.0 - far / reach).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn distance(line: &[P], x: f64, y: f64) -> f64 {
    let part = |a: P, b: P| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0.0, 1.0);
        (a.0 + t * dx - x).hypot(a.1 + t * dy - y)
    };
    line.windows(2)
        .map(|w| part(w[0], w[1]))
        .fold(f64::MAX, f64::min)
}

/// A point on a line, at a part of its length.
fn along(line: &[P], t: f64) -> P {
    let len = |w: &[P]| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
    let mut left = t * line.windows(2).map(len).sum::<f64>();
    for w in line.windows(2) {
        let l = len(w);
        if left <= l {
            let t = left / l.max(1e-9);
            return (
                w[0].0 + (w[1].0 - w[0].0) * t,
                w[0].1 + (w[1].1 - w[0].1) * t,
            );
        }
        left -= l;
    }
    *line.last().unwrap()
}

/// A hand-drawn line between two points of the picture.
fn pen(a: P, b: P, bend: f64, seed: u64) -> Vec<P> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx.hypot(dy);
    (0..=40)
        .map(|k| {
            let t = f64::from(k) / 40.0;
            let off = bend * (noise(t * len / 190.0 + 0.5, 0.5, seed) - noise(0.5, 0.5, seed));
            let p = PAD as f64;
            (
                p + a.0 + dx * t - dy / len * off,
                p + a.1 + dy * t + dx / len * off,
            )
        })
        .collect()
}

impl World {
    /// Low hills with no painted rock.
    fn new(model: Model, seed: u64) -> World {
        let e = Elevation::default();
        let mut map = Heightmap::new(N, e.level(300.0));
        for y in 0..ALL_H {
            for x in 0..ALL_W {
                let m = 330.0 + 250.0 * fractal(x as f64, y as f64, 420.0, 6, seed * 1000 + 21);
                map.set(0, X0 + x, Y0 + y, e.level(m));
            }
        }
        if model == Model::List {
            map.set_rock_detail(Some(CELL), seed as u32);
            map.begin_stroke();
            map.set_rock(Some(RockMap::new(N, CELL, RockList::mixed(seed as u32))));
            map.rebuild_rock();
            map.end_stroke();
        }
        World {
            map,
            model,
            seed,
            cells: vec![Column::default(); CW * CH],
            strokes: 0,
            sources: 0,
        }
    }

    fn meters(&self, x: usize, y: usize) -> f64 {
        self.map
            .elevation()
            .meters(self.map.get(0, (X0 + x) as i64, (Y0 + y) as i64))
    }

    /// The ground of each cell in whole meters.
    fn grounds(&self) -> Vec<u16> {
        (0..CW * CH)
            .map(|i| {
                let (x, y) = (i % CW * CELL, i / CW * CELL);
                let texel = |k: usize| self.meters(x + k % CELL, y + k / CELL);
                let sum: f64 = (0..CELL * CELL).map(texel).sum();
                (sum / (CELL * CELL) as f64).floor().max(0.0) as u16
            })
            .collect()
    }

    /// Lifts each texel by a number of meters. Rock comes in at the bottom.
    fn raise(&mut self, up: &dyn Fn(f64, f64) -> f64) {
        let old = self.grounds();
        self.map.begin_stroke_with(RockRule::Follow);
        for y in 0..ALL_H {
            for x in 0..ALL_W {
                let lift = up(x as f64, y as f64);
                if lift > 0.0 {
                    let level = self.map.elevation().level(self.meters(x, y) + lift);
                    self.map.set(0, X0 + x, Y0 + y, level);
                }
            }
        }
        self.map.end_stroke();
        self.strokes += 1;
        if self.model == Model::List {
            return;
        }
        let new = self.grounds();
        let source = self.source(&old, &new);
        for i in 0..CW * CH {
            let cell = &mut self.cells[i];
            if new[i] < old[i] {
                cell.start(old[i]);
                cell.take_bottom(old[i] - new[i]);
            }
            if new[i] <= old[i] {
                continue;
            }
            cell.start(old[i]);
            let to = cell.added + (new[i] - old[i]);
            let (x, y) = ((i % CW * CELL) as f64, (i / CW * CELL) as f64);
            for (kind, bottom) in layers(source, self.seed, x, y, to) {
                let end = bottom.min(to);
                if end > cell.added {
                    cell.add_bottom(kind, end - cell.added);
                    cell.added = end;
                }
            }
            cell.source = source;
            cell.limit();
        }
    }

    /// The source of the rock of a stroke.
    fn source(&mut self, old: &[u16], new: &[u16]) -> u8 {
        match self.model {
            Model::Place => 1,
            Model::Stroke => self.strokes,
            _ => {
                let mut part = [0u64; 256];
                for i in 0..CW * CH {
                    part[self.cells[i].source as usize] += u64::from(new[i].saturating_sub(old[i]));
                }
                let all: u64 = part.iter().sum();
                let best = (1..256).max_by_key(|&s| (part[s], 256 - s)).unwrap();
                if part[best] * 4 > all {
                    return best as u8;
                }
                self.sources += 1;
                self.sources
            }
        }
    }

    fn lift(&mut self, line: &[P], reach: f64, up: f64) {
        self.raise(&|x, y| up * dome(distance(line, x, y), reach));
    }

    /// Changes the pieces at the top after the ground went from `old` to now.
    fn surface(&mut self, old: &[u16], put: u8) {
        for (i, new) in self.grounds().into_iter().enumerate() {
            let cell = &mut self.cells[i];
            if new == old[i] {
                continue;
            }
            cell.start(old[i]);
            if new < old[i] {
                cell.take_top(old[i] - new);
            } else {
                cell.add_top(put, new - old[i]);
            }
            cell.limit();
        }
    }

    /// Lava that fills the low ground around a vent.
    fn lava(&mut self, center: P, reach: f64, thick: f64) {
        let old = self.grounds();
        let (cx, cy) = (center.0 + PAD as f64, center.1 + PAD as f64);
        // The mean ground of coarse squares, for the level of the lava.
        const S: usize = 20;
        let (w, h) = (ALL_W / S, ALL_H / S);
        let mean: Vec<f64> = (0..w * h)
            .map(|i| {
                let texel = |k: usize| self.meters(i % w * S + k % S, i / w * S + k / S);
                (0..S * S).map(texel).sum::<f64>() / (S * S) as f64
            })
            .collect();
        let level = |x: f64, y: f64| {
            let (mut sum, mut all) = (0.0, 0.0);
            for (i, m) in mean.iter().enumerate() {
                let px = (i % w * S + S / 2) as f64;
                let py = (i / w * S + S / 2) as f64;
                let k = (-((px - x).powi(2) + (py - y).powi(2)) / 2.0 / 30f64.powi(2)).exp();
                sum += k * m;
                all += k;
            }
            sum / all
        };
        self.map.begin_stroke_with(RockRule::Surface);
        for y in 0..ALL_H {
            for x in 0..ALL_W {
                let (fx, fy) = (x as f64, y as f64);
                let far = (fx - cx).hypot(fy - cy);
                let far = far * (1.0 + 0.5 * fractal(fx, fy, 130.0, 4, self.seed * 31 + 9));
                if far >= reach {
                    continue;
                }
                let edge = ((1.0 - far / reach) * 5.0).min(1.0);
                let m = self.meters(x, y);
                let top = level(fx, fy) + thick * edge - 60.0;
                if top > m {
                    self.map
                        .set(0, X0 + x, Y0 + y, self.map.elevation().level(top));
                }
            }
        }
        self.map.end_stroke();
        self.surface(&old, LAVA);
    }

    /// The factor of the erosion rate at a direction and a height.
    fn rate(&self) -> Arc<vale_terrain::RateAt> {
        const STEP: f64 = 20.0;
        const ROWS: usize = 420;
        let mut table = vec![0u8; CW * CH * ROWS];
        std::thread::scope(|scope| {
            for (part, cells) in table
                .chunks_mut(CW * ROWS * 16)
                .zip(self.cells.chunks(CW * 16))
            {
                scope.spawn(move || {
                    for (row, cell) in part.chunks_mut(ROWS).zip(cells) {
                        let hard: Vec<f64> = (0..ROWS + 8)
                            .map(|k| HARDNESS[cell.kind((k as f64 - 4.0) * STEP) as usize])
                            .collect();
                        for (k, out) in row.iter_mut().enumerate() {
                            let mean = hard[k..k + 9].iter().sum::<f64>() / 9.0;
                            *out = (mean * 255.0).round() as u8;
                        }
                    }
                });
            }
        });
        Arc::new(move |dir, meters| {
            let (face, a, b) = face_of(dir);
            let place = |a: f64, first: usize, most: usize| {
                let p = ((warp(a) + 1.0) * 0.5 * N as f64 - first as f64) / CELL as f64 - 0.5;
                (p > 0.0 && p < (most - 1) as f64).then(|| (p as usize, p.fract()))
            };
            let (Some((x, tx)), Some((y, ty))) = (place(a, X0, CW), place(b, Y0, CH)) else {
                return 1.0;
            };
            if face != 0 || meters <= 0.0 {
                return 1.0;
            }
            let k = ((meters / STEP) as usize).min(ROWS - 1);
            let at = |x: usize, y: usize| f64::from(table[(y * CW + x) * ROWS + k]) / 255.0;
            let top = at(x, y) * (1.0 - tx) + at(x + 1, y) * tx;
            let low = at(x, y + 1) * (1.0 - tx) + at(x + 1, y + 1) * tx;
            // The contrast of the present rock layers.
            ((0.3 - top * (1.0 - ty) - low * ty) * 14f64.ln()).exp()
        })
    }

    /// Strokes of the Erode brush along a line.
    fn erode(&mut self, line: &[P], reach: f64, strokes: usize, steps: usize) {
        for _ in 0..strokes {
            let old = self.grounds();
            self.map.begin_stroke_with(RockRule::Surface);
            let middle = dir(ALL_W as f64 / 2.0, ALL_H as f64 / 2.0);
            let window = Window::centered(middle, N, 2, 512);
            let mut erosion = Erosion::window_alone(&WindowHeights::new(&self.map, window));
            erosion.set_branching(self.seed as u32, 0.5);
            match self.model {
                Model::List => erosion.set_rock(RockGround::new(&self.map)),
                _ => erosion.set_rate_at(Some(self.rate())),
            }
            let brushes: Vec<ErodeBrush> = (0..=40)
                .map(|k| along(line, f64::from(k) / 40.0))
                .map(|(x, y)| ErodeBrush {
                    center: dir(x, y),
                    radius: reach * FRAC_PI_2 / N as f64,
                    hardness: 0.4,
                    flow: 1.0,
                })
                .collect();
            for _ in 0..steps {
                let step = erosion.steps(&brushes, 6.0, 2);
                self.map.erode(&step);
            }
            self.map.end_stroke();
            if self.model != Model::List {
                self.surface(&old, LOOSE);
            }
        }
    }

    /// Moves a part of the rock that an erosion took away as loose material,
    /// in the way of SoilMachine. The material runs down the steepest slope,
    /// stays on flat ground, and then slides until no slope is too steep.
    /// Vale's `Erosion` only takes rock away, so this comes after it.
    fn settle(&mut self, before: &[u16], part: f64) {
        /// The slopes where the material stays and where it slides, in meters
        /// from one cell to the next.
        const STAY: i32 = 12;
        const SLIDE: i32 = 40;
        let start = self.grounds();
        let mut ground: Vec<i32> = start.iter().map(|&g| g.into()).collect();
        let near = |i: usize| {
            let (x, y) = ((i % CW) as i64, (i / CW) as i64);
            (0..9i64).filter(|k| *k != 4).filter_map(move |k| {
                let (x, y) = (x + k % 3 - 1, y + k / 3 - 1);
                let inside = x >= 0 && y >= 0 && x < CW as i64 && y < CH as i64;
                inside.then(|| y as usize * CW + x as usize)
            })
        };
        let lowest = |ground: &[i32], i: usize| near(i).min_by_key(|&k| ground[k]).unwrap();
        for i in 0..CW * CH {
            let gone = f64::from(before[i].saturating_sub(start[i]));
            let mut left = (gone * part) as i32;
            let mut at = i;
            for _ in 0..400 {
                if left <= 0 || ground[at] <= 0 {
                    break;
                }
                let to = lowest(&ground, at);
                let drop = ground[at] - ground[to];
                if drop < STAY {
                    let put = left.min((STAY - drop).min(6));
                    ground[at] += put;
                    self.cells[at].start(before[at]);
                    self.cells[at].add_top(LOOSE, put as u16);
                    left -= put;
                }
                if drop > 0 {
                    at = to;
                } else {
                    at = lowest(&ground, at);
                }
            }
        }
        for _ in 0..30 {
            for i in 0..CW * CH {
                let Some(&(LOOSE, thick)) = self.cells[i].pieces.first() else {
                    continue;
                };
                let to = lowest(&ground, i);
                let over = ((ground[i] - ground[to] - SLIDE) / 2).min(thick.into());
                if over > 0 && ground[to] > 0 {
                    self.cells[i].take_top(over as u16);
                    self.cells[to].start(ground[to] as u16);
                    self.cells[to].add_top(LOOSE, over as u16);
                    ground[i] -= over;
                    ground[to] += over;
                }
            }
        }
        self.map.begin_stroke_with(RockRule::Surface);
        for (i, new) in ground.iter().enumerate() {
            let up = new - i32::from(start[i]);
            for k in (0..CELL * CELL).filter(|_| up != 0) {
                let (x, y) = (i % CW * CELL + k % CELL, i / CW * CELL + k / CELL);
                let level = self
                    .map
                    .elevation()
                    .level(self.meters(x, y) + f64::from(up));
                self.map.set(0, X0 + x, Y0 + y, level);
            }
        }
        self.map.end_stroke();
        // The level of a texel is rounded, so the cell follows it.
        for (i, new) in self.grounds().into_iter().enumerate() {
            let (new, old) = (i32::from(new), ground[i]);
            self.cells[i].start(old as u16);
            match new < old {
                true => self.cells[i].take_top((old - new) as u16),
                false if new > old => {
                    let kind = self.cells[i].pieces.first().map_or(0, |p| p.0);
                    self.cells[i].add_top(kind, (new - old) as u16);
                }
                false => {}
            }
            self.cells[i].limit();
        }
    }

    /// Writes the pictures and the memory of a moment. `cut` is the line of
    /// the cut.
    fn save(&self, name: &str, cut: &[P]) {
        let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/rock-stack");
        std::fs::create_dir_all(&folder).unwrap();
        let at = |x: usize, y: usize| self.meters(PAD + x.min(WIDE - 1), PAD + y.min(HIGH - 1));
        let rock = RockGround::new(&self.map);
        let color = |x: usize, y: usize, m: f64| match &rock {
            Some(rock) => {
                let depth = rock.depth(dir(x as f64, y as f64), m);
                let list = &rock.rock().lists()[&rock.rock().current()];
                let k = list.layer(depth);
                let hard = list.layers()[k].hardness > 0.5;
                COLOR[if hard { 1 } else { 6 } + k / 2 % 5]
            }
            // At the ground, the height in the cell is not below its top.
            None => COLOR[self.cells[y / CELL * CW + x / CELL].kind(m) as usize],
        };
        let light = |x: usize, y: usize| {
            let land = |x: usize, y: usize| at(x, y).max(0.0);
            let gx = (land(x + 1, y) - land(x.saturating_sub(1), y)) * RELIEF;
            let gy = (land(x, y + 1) - land(x, y.saturating_sub(1))) * RELIEF;
            let light = (0.55 * gx + 0.55 * gy + 0.63) / (1.0 + gx * gx + gy * gy).sqrt();
            1.0 + 0.8 * (light.clamp(0.0, 1.0) - 0.63)
        };
        let picture = |part: &str, color: &dyn Fn(usize, usize) -> [f64; 3]| {
            let mut image = RgbImage::from_fn(WIDE as u32, HIGH as u32, |x, y| {
                Rgb(color(x as usize, y as usize).map(|c| c.clamp(0.0, 255.0) as u8))
            });
            if part == "rock" {
                for k in (0..900).filter(|k| k % 12 < 6) {
                    let (x, y) = along(cut, f64::from(k) / 900.0);
                    let (x, y) = (x as i64 - PAD as i64, y as i64 - PAD as i64);
                    if (0..WIDE as i64 - 1).contains(&x) && (0..HIGH as i64 - 1).contains(&y) {
                        image.put_pixel(x as u32, y as u32, Rgb([210, 0, 0]));
                        image.put_pixel(x as u32, y as u32 + 1, Rgb([210, 0, 0]));
                    }
                }
            }
            image
                .save(folder.join(format!("{name}-{part}.png")))
                .unwrap();
        };
        picture("ground", &|x, y| match at(x, y) {
            m if m <= 0.0 => SEA,
            m => topo(m).map(|c| c * light(x, y)),
        });
        picture("rock", &|x, y| match at(x, y) {
            m if m <= 0.0 => SEA,
            m => color(PAD + x, PAD + y, m).map(|c| c * light(x, y)),
        });
        picture("cut", &|x, y| {
            let (px, py) = along(cut, x as f64 / WIDE as f64);
            let (px, py) = (px as usize, py as usize);
            let m = 4500.0 * (1.0 - y as f64 / HIGH as f64);
            match m <= self.meters(px, py) {
                true => color(px, py, m),
                false => [251.0, 249.0, 245.0],
            }
        });
        self.report(name, &folder);
    }

    /// Prints the memory, and writes the planes of the rock to compress.
    fn report(&self, name: &str, folder: &std::path::Path) {
        let mut planes: [Vec<u8>; 4] = Default::default();
        let (mut touched, mut pieces, mut most, mut bytes) = (0, 0, 0, 0);
        if let Some(rock) = self.map.rock() {
            let mut last = 0;
            for i in 0..CW * CH {
                let cell = rock.at(dir((i % CW * CELL) as f64, (i / CW * CELL) as f64));
                touched += usize::from(cell.gone != 0 || cell.list != 0);
                planes[0].push(cell.list);
                let step = cell.gone.wrapping_sub(last).to_le_bytes();
                planes[1].push(step[0]);
                planes[2].push(step[1]);
                planes[3].push(cell.crack);
                last = cell.gone;
            }
            bytes = rock.memory_bytes();
        } else {
            let mut last = [0u16; MOST + 1];
            for cell in &self.cells {
                let count = cell.pieces.len();
                planes[0].push(count as u8);
                if count == 0 {
                    continue;
                }
                touched += 1;
                pieces += count;
                most = most.max(count);
                // A count, a source, the meters added, and 3 for each piece.
                bytes += 4 + 3 * count;
                let numbers = std::iter::once(cell.added).chain(cell.pieces.iter().map(|p| p.1));
                planes[0].push(cell.source);
                planes[3].extend(cell.pieces.iter().map(|p| p.0));
                for (value, last) in numbers.zip(&mut last) {
                    let step = value.wrapping_sub(*last).to_le_bytes();
                    planes[1].push(step[0]);
                    planes[2].push(step[1]);
                    *last = value;
                }
            }
            for (cell, ground) in self.cells.iter().zip(self.grounds()) {
                let sum: u16 = cell.pieces.iter().map(|p| p.1).sum();
                assert!(
                    cell.pieces.is_empty() || sum == ground,
                    "{sum} m is not {ground} m"
                );
            }
        }
        std::fs::write(folder.join(format!("{name}.planes")), planes.concat()).unwrap();
        println!(
            "{name} touched {touched} pieces {:.2} most {most} bytes {bytes}",
            pieces as f64 / touched.max(1) as f64
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [scene, model, seed] = &args[..] else {
        panic!("give a scene, a model, and a seed");
    };
    let seed: u64 = seed.parse().unwrap();
    let kind = match model.as_str() {
        "stroke" => Model::Stroke,
        "place" => Model::Place,
        "join" => Model::Join,
        "list" => Model::List,
        _ => panic!("no such model"),
    };
    let mut world = World::new(kind, seed);
    let name = |stage: &str| format!("{scene}-{model}-{seed}-{stage}");
    let r = |k: i64| hash(k, 5, seed * 53 + 1);
    let s = seed * 211;
    let (w, h) = (WIDE as f64, HIGH as f64);
    let mid = h / 2.0;
    let across = pen((w / 2.0, 0.0), (w / 2.0, h), 0.0, 1);
    let whole = pen((0.0, mid), (w, mid), 0.0, 1);
    match scene.as_str() {
        // Two strokes, a stroke that connects them, and strokes that go on.
        "dabs" => {
            let a = (150.0 + 40.0 * r(1), mid - 60.0 + 120.0 * r(2));
            let b = (540.0 + 40.0 * r(3), mid - 60.0 + 120.0 * r(4));
            let cut = [(0.0, a.1), a, b, (w, b.1)].map(|p| (p.0 + PAD as f64, p.1 + PAD as f64));
            world.lift(
                &pen((a.0 - 25.0, a.1), (a.0 + 25.0, a.1 + 15.0), 8.0, s),
                140.0,
                1300.0,
            );
            world.lift(
                &pen((b.0 - 25.0, b.1), (b.0 + 25.0, b.1 - 15.0), 8.0, s + 1),
                140.0,
                1100.0,
            );
            world.save(&name("1"), &cut);
            world.lift(&pen(a, b, 45.0, s + 2), 150.0, 1000.0);
            world.save(&name("2"), &cut);
            world.lift(
                &pen(b, (w - 40.0, mid + 160.0 * (r(5) - 0.5)), 45.0, s + 3),
                150.0,
                1100.0,
            );
            world.lift(&pen(a, b, 45.0, s + 4), 160.0, 700.0);
            world.save(&name("3"), &cut);
            world.erode(&cut, 190.0, 4, 5);
            world.save(&name("4"), &cut);
        }
        // One range from many short strokes.
        "many" => {
            let line = pen((60.0, mid), (w - 60.0, mid), 110.0, s + 5);
            for k in 0..24 {
                let t = 0.9 * r(20 + k);
                let off = |j: i64| 50.0 * (r(j + k) - 0.5);
                let p = |t: f64, j: i64| {
                    let q = along(&line, t);
                    (q.0 + off(j), q.1 + off(j + 50))
                };
                world.lift(
                    &[p(t, 100), p(t + 0.1, 200)],
                    150.0,
                    350.0 + 350.0 * r(300 + k),
                );
            }
            world.save(&name("1"), &across);
            world.erode(&line, 190.0, 4, 5);
            world.save(&name("2"), &across);
        }
        // A stroke that starts a little beside an eroded range.
        "beside" => {
            let line = pen((70.0, 200.0), (w - 90.0, 200.0), 60.0, s + 6);
            world.lift(&line, 160.0, 2600.0);
            world.erode(&line, 190.0, 2, 5);
            world.save(&name("1"), &across);
            let next = pen((150.0, 390.0), (w - 40.0, 370.0), 60.0, s + 7);
            world.lift(&next, 160.0, 2400.0);
            world.save(&name("2"), &across);
            world.erode(&line, 190.0, 1, 5);
            world.erode(&next, 190.0, 3, 5);
            world.save(&name("3"), &across);
        }
        // A range that crosses an eroded one.
        "cross" => {
            let line = pen((40.0, 150.0), (w - 40.0, 410.0), 60.0, s + 8);
            world.lift(&line, 160.0, 2600.0);
            world.erode(&line, 190.0, 3, 5);
            world.save(&name("1"), &whole);
            let next = pen((180.0, h - 30.0), (w - 180.0, 30.0), 60.0, s + 9);
            world.lift(&next, 150.0, 2200.0);
            world.save(&name("2"), &whole);
            world.erode(&next, 190.0, 3, 5);
            world.save(&name("3"), &whole);
        }
        // Lava on a range that is already eroded.
        "lava" => {
            let line = pen((60.0, mid), (w - 60.0, mid), 90.0, s + 10);
            world.lift(&line, 170.0, 2700.0);
            world.erode(&line, 190.0, 3, 5);
            world.save(&name("1"), &whole);
            world.lava((w / 2.0 + 120.0 * (r(6) - 0.5), mid + 40.0), 190.0, 350.0);
            world.save(&name("2"), &whole);
            world.erode(&line, 190.0, 2, 5);
            world.save(&name("3"), &whole);
        }
        // Layers of noise from the start and loose material that moves, as in
        // SoilMachine.
        "soil" => {
            world.raise(&|_, _| 900.0);
            let line = pen((40.0, mid), (w - 40.0, mid), 90.0, s + 11);
            world.lift(&line, 190.0, 1900.0);
            world.save(&name("1"), &across);
            for k in 0..6 {
                let old = world.grounds();
                world.erode(&line, 190.0, 1, 4);
                world.settle(&old, 0.4);
                if k == 2 {
                    world.save(&name("2"), &across);
                }
            }
            world.save(&name("3"), &across);
        }
        // Tilted layers from the start, as in the tutorial of Landlab.
        "tilt" => {
            let turn = r(7) * TAU;
            let ground = world.grounds();
            for (i, cell) in world.cells.iter_mut().enumerate() {
                let (x, y) = ((i % CW * CELL) as f64, (i / CW * CELL) as f64);
                let far =
                    (x - ALL_W as f64 / 2.0) * turn.cos() + (y - ALL_H as f64 / 2.0) * turn.sin();
                // A plate is 350 m thick, and it goes down 4.5 m in a texel.
                cell.source = 1;
                let top = i64::from(ground[i]) + 2200;
                let mut z = top;
                while z > 0 {
                    let plate = ((z as f64 + 4.5 * far + 9000.0) / 350.0).floor() as i64;
                    let low = ((plate as f64 * 350.0 - 9000.0 - 4.5 * far).ceil() as i64 - 1)
                        .clamp(0, z - 1);
                    let j = (hash(plate, 3, seed) * 5.0) as u8;
                    cell.add_bottom(if plate % 2 == 0 { 1 + j } else { 6 + j }, (z - low) as u16);
                    z = low;
                }
                cell.added = 2200;
            }
            for y in 0..ALL_H {
                for x in 0..ALL_W {
                    let level = world.map.elevation().level(world.meters(x, y) + 2200.0);
                    world.map.set(0, X0 + x, Y0 + y, level);
                }
            }
            // The level of a lifted texel is rounded again.
            for (i, new) in world.grounds().into_iter().enumerate() {
                let old = ground[i] + 2200;
                let cell = &mut world.cells[i];
                match new < old {
                    true => cell.take_top(old - new),
                    false => cell.pieces[0].1 += new - old,
                }
            }
            world.save(&name("1"), &whole);
            for y in [90.0, 280.0, 470.0] {
                world.erode(&pen((0.0, y), (w, y), 20.0, s), 200.0, 2, 5);
            }
            world.save(&name("2"), &whole);
        }
        _ => panic!("no such scene"),
    }
}
