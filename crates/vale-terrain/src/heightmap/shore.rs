//! The distance to the shore for the coastline mode, from the ground at the
//! start of the stroke.
//!
//! The field has one tile for each tile of the heightmap near a brush. The
//! CPU stamp and the GPU stamp read the same numbers.

use std::collections::{HashSet, VecDeque};
use std::sync::{Mutex, PoisonError};

use super::*;
use crate::par;

/// The number of steps from the shore to `Shore::limit`.
const STEPS: f64 = 32767.0;

/// The number of texels along one side of a block. The texels of a block
/// share one list of shore points.
const BLOCK: usize = 16;

/// The number of texels along one side of a cell of the mean slopes.
const CELL: usize = 32;

/// The number of parts of one level for each texel step in a stored slope.
pub(crate) const SLOPE_PARTS: f64 = 16.0;

/// The distance to the shore and the slopes of the ground near it at one
/// texel.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Shore {
    /// The distance to the shore in radians. It is above 0 on land and below
    /// 0 in the sea.
    pub(crate) distance: f64,
    /// The mean slope of the land and of the sea floor near the shore, in
    /// levels for each radian.
    pub(crate) land: f64,
    pub(crate) sea: f64,
    /// In the sea, how much the texel is in front of the mouth of an inlet,
    /// from 0 to 1. New land does not grow there, so the inlet stays open to
    /// the sea. On land, how much an inlet cuts the texel between a pit where
    /// its river ends and the open sea.
    pub(crate) open: f64,
}

/// The shore at the texels of one tile, row by row. A texel has the distance
/// in steps, plus 32,768, then the slope of the land, that of the sea floor,
/// and `Shore::open` in parts of 65,535.
#[derive(Debug)]
pub struct ShoreTile {
    pub(crate) texels: Vec<[u16; 4]>,
}

/// The number of parts of a side in a `ProfileTable`.
pub(crate) const PROFILE_PARTS: usize = 64;

/// The profile of a coastline stamp as numbers that the shader also reads: the
/// land and then the sea.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ProfileTable {
    /// The width of each side in radians. 0 is a side with no profile.
    pub(crate) widths: [f32; 2],
    /// The levels above the sea or below it, at equal steps from the shore.
    pub(crate) heights: [[f32; PROFILE_PARTS + 1]; 2],
}

impl ProfileTable {
    fn new(profile: Option<CoastProfile>) -> ProfileTable {
        let profile = profile.unwrap_or_default();
        let sides = [profile.land, profile.sea];
        ProfileTable {
            widths: sides.map(|side| side.map_or(0.0, |s| s.width.max(0.0) as f32)),
            heights: sides.map(|side| {
                std::array::from_fn(|i| {
                    let x = i as f64 / PROFILE_PARTS as f64;
                    side.map_or(0.0, |s| (s.height * s.curve.at(x)).max(0.0) as f32)
                })
            }),
        }
    }

    /// The height of a side (0 for the land, 1 for the sea) at `x`, from 0 at
    /// the shore to 1 at its width.
    pub(crate) fn height(&self, side: usize, x: f64) -> f64 {
        let at = x.clamp(0.0, 1.0) * PROFILE_PARTS as f64;
        let i = (at as usize).min(PROFILE_PARTS - 1);
        let [a, b] = [i, i + 1].map(|i| f64::from(self.heights[side][i]));
        a + (b - a) * (at - i as f64)
    }
}

/// The shore near one stamp.
#[derive(Clone, Debug)]
pub struct ShoreField {
    /// The number of texels along one side of a tile.
    #[cfg_attr(not(feature = "gpu"), allow(dead_code))]
    pub(crate) tile: usize,
    /// The number of tiles along one side of a face.
    #[cfg_attr(not(feature = "gpu"), allow(dead_code))]
    pub(crate) per_side: usize,
    /// The largest distance of the field, in radians.
    pub(crate) limit: f64,
    /// The angle of one texel step, in radians.
    pub(crate) texel: f64,
    pub(crate) profile: Arc<ProfileTable>,
    /// The tiles with a shore within the limit, by their index.
    pub(crate) tiles: HashMap<usize, Arc<ShoreTile>>,
}

impl ShoreField {
    /// The tile that holds a texel, if a shore is within the limit of it.
    pub(crate) fn tile(&self, index: usize) -> Option<&ShoreTile> {
        self.tiles.get(&index).map(|tile| &**tile)
    }

    /// The shore at a texel of a tile. The steps are those of `shore_at` in
    /// `stamp/main.wgsl`.
    pub(crate) fn shore(&self, tile: &ShoreTile, offset: usize) -> Shore {
        let [distance, land, sea, open] = tile.texels[offset].map(f64::from);
        let slope = 1.0 / (SLOPE_PARTS * self.texel);
        Shore {
            distance: (distance - 32768.0) / STEPS * self.limit,
            land: land * slope,
            sea: sea * slope,
            open: open / 65535.0,
        }
    }
}

/// The part of the ground of one tile that the slopes read.
struct Raw {
    /// The distance to the shore in radians at each texel, or `None` if no
    /// shore is within the limit.
    distance: Option<Vec<f32>>,
    cells: Vec<Cell>,
}

/// The ground of a cell near the shore: the sum of the distances and the sum
/// of the heights on each side of the shore.
struct Cell {
    center: V3,
    land: [f64; 2],
    sea: [f64; 2],
}

/// The mouth of a river with an inlet.
struct Mouth {
    /// The place in the open sea.
    place: V3,
    /// The end of the river. It is at `place`, or in a pit below sea level near
    /// the shore.
    end: V3,
    /// The width of the inlet at the mouth, in radians.
    width: f64,
    /// 0 for a river with no inlet, and 1 for a full inlet.
    weight: f64,
}

/// Water of at most this number of texels is a pit and not the open sea.
const PIT_TEXELS: usize = 256;
/// The largest distance from a pit where a river ends to the open sea, as a
/// multiple of the width of the inlet.
const PIT_REACH: f64 = 3.0;

/// The settings that the parts of a field depend on: the limit, the reach of
/// the slopes, the inlets, the reference area of the channels, and the seed.
type Key = (f64, f64, Inlet, f64, u32);

/// The parts of the field that a stroke has made.
#[derive(Default)]
struct Parts {
    key: Option<Key>,
    limit: f64,
    /// The cells within this distance give the slopes of a place.
    reach: f64,
    mouths: Vec<Mouth>,
    /// The stamp that gives the noise of the mouths.
    stamp: Option<Stamp>,
    /// The center and the radius of each tile, as a chord.
    bounds: Arc<Vec<(V3, f64)>>,
    points: HashMap<usize, Arc<Vec<V3>>>,
    raw: HashMap<usize, Arc<Raw>>,
    tiles: HashMap<usize, Option<Arc<ShoreTile>>>,
}

/// The parts of the shore field of the open stroke.
#[derive(Default)]
pub(super) struct ShoreCache(Mutex<Parts>);

fn chord2(a: V3, b: V3) -> f64 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    dot(d, d)
}

fn chord(a: V3, b: V3) -> f64 {
    chord2(a, b).sqrt()
}

/// The distance from `p` to the straight line from `a` to `b`.
fn to_line(p: V3, a: V3, b: V3) -> f64 {
    let way = add(b, scale(a, -1.0));
    let t = dot(add(p, scale(a, -1.0)), way) / dot(way, way).max(1e-30);
    chord(p, add(a, scale(way, t.clamp(0.0, 1.0))))
}

fn angle_of(chord: f64) -> f64 {
    2.0 * (0.5 * chord).min(1.0).asin()
}

impl Heightmap {
    /// The shore for a coastline stamp that can touch `rects`. A stroke
    /// keeps the parts that it made.
    pub(super) fn shore_field(
        &self,
        stamp: &Stamp,
        rects: &[Option<TexelRect>; FACES],
    ) -> ShoreField {
        let texel = FRAC_PI_2 / self.n as f64;
        // No texel farther than this from the shore changes.
        let shift = stamp.strength.max(stamp.lower).max(0.0);
        let reach = 2.0 * shift + 2.0 * texel;
        let profile = ProfileTable::new(stamp.profile);
        let width = f64::from(profile.widths[0].max(profile.widths[1]));
        let limit = if width > 0.0 {
            reach.max(shift + width / (1.0 - noise::PROFILE_NOISE) + 2.0 * texel)
        } else {
            reach
        };
        let limit = if stamp.inlet.kind == InletKind::Fjord {
            limit.max(shift + noise::ISLAND_BELT * stamp.inlet.width + 2.0 * texel)
        } else {
            limit
        };
        // The shader gets the same 32-bit limit.
        let limit = f64::from(limit as f32);
        let mut fresh = Parts::default();
        let mut kept = (self.shore.0.lock()).unwrap_or_else(PoisonError::into_inner);
        // With no stroke, each stamp reads new ground.
        let parts = if self.stroke.is_some() {
            &mut *kept
        } else {
            &mut fresh
        };
        let key = Some((
            limit,
            reach,
            stamp.inlet,
            stamp.channel.reference,
            stamp.seed,
        ));
        if parts.key != key {
            *parts = Parts {
                key,
                limit,
                reach,
                mouths: self.mouths(stamp, texel),
                stamp: Some(*stamp),
                bounds: Arc::new(self.tile_bounds()),
                ..Parts::default()
            };
        }
        let t = self.tile;
        let mut wanted = Vec::new();
        for (face, rect) in rects.iter().enumerate() {
            let Some(rect) = rect else { continue };
            for row in rect.y0 / t..rect.y1.div_ceil(t) {
                wanted.extend(
                    (rect.x0 / t..rect.x1.div_ceil(t))
                        .map(|column| (face * self.per_side + row) * self.per_side + column),
                );
            }
        }
        self.make_shore(parts, &wanted);
        ShoreField {
            tile: t,
            per_side: self.per_side,
            limit,
            texel,
            profile: Arc::new(profile),
            tiles: (wanted.iter())
                .filter_map(|k| Some((*k, parts.tiles[k].clone()?)))
                .collect(),
        }
    }

    /// The mouths of the rivers with inlets. The window comes first where it
    /// covers a mouth.
    fn mouths(&self, stamp: &Stamp, texel: f64) -> Vec<Mouth> {
        let straight = match stamp.inlet.kind {
            InletKind::None => return Vec::new(),
            kind => kind == InletKind::Fjord,
        };
        let rivers = (self.channels.clone(), self.window.clone());
        let (channels, window) = self.stroke_rivers.as_ref().unwrap_or(&rivers);
        let sea = f64::from(self.elevation().sea_level());
        let covered = |p: V3| {
            window.as_ref().is_some_and(|channels| {
                let window = channels.window();
                (window.channel_of_dir(p)).is_some_and(|(u, v)| window.covers(u, v))
            })
        };
        let of = |lines: &ChannelLines, in_window: bool| -> Vec<Mouth> {
            (lines.curves().iter())
                .filter_map(|curve| {
                    let place = curve.points[2];
                    // The coarse end of a river can be on land beside the shore.
                    if curve.levels[2] >= sea || covered(place) != in_window {
                        return None;
                    }
                    let (width, weight) = noise::inlet_mouth(stamp, curve, texel);
                    if weight <= 0.0 {
                        return None;
                    }
                    Some(Mouth {
                        place: self.open_sea(place, PIT_REACH * width)?,
                        end: place,
                        width,
                        weight,
                    })
                })
                .collect()
        };
        let mut mouths = Vec::new();
        if let Some(channels) = channels {
            let lines = if straight {
                channels.straight_lines()
            } else {
                channels.lines()
            };
            mouths.extend(of(lines, false));
        }
        if let Some(channels) = window {
            let lines = if straight {
                channels.straight_lines()
            } else {
                channels.lines()
            };
            mouths.extend(of(lines, true));
        }
        mouths
    }

    /// The place of the open sea where the water at `end` goes: `end`, or the
    /// nearest open sea within `reach` radians if `end` is in a pit.
    fn open_sea(&self, end: V3, reach: f64) -> Option<V3> {
        let sea = self.elevation().sea_level();
        let wet = |(f, x, y)| u32::from(self.level_before(f, x, y)) < sea;
        // The water that joins the water at a texel, or `None` if it is large.
        let pit = |from: (usize, usize, usize)| {
            let mut seen = HashSet::from([from]);
            let mut way = vec![from];
            while let Some((f, x, y)) = way.pop() {
                for (dx, dy) in [(1, 0), (0, 1), (-1, 0), (0, -1)] {
                    let next = self.neighbor(f, x as i64 + dx, y as i64 + dy);
                    if wet(next) && seen.insert(next) {
                        if seen.len() > PIT_TEXELS {
                            return None;
                        }
                        way.push(next);
                    }
                }
            }
            Some(seen)
        };
        let from = self.texel_of(end);
        let mut pits = HashSet::new();
        if wet(from) {
            match pit(from) {
                None => return Some(end),
                Some(texels) => pits.extend(texels),
            }
        }
        // The texels around `end`, the nearest first.
        let mut seen = HashSet::from([from]);
        let mut way = VecDeque::from([from]);
        while let Some((f, x, y)) = way.pop_front() {
            for (dx, dy) in [(1, 0), (0, 1), (-1, 0), (0, -1)] {
                let next = self.neighbor(f, x as i64 + dx, y as i64 + dy);
                let place = self.texel_dir(next.0, next.1, next.2);
                if chord(place, end) > reach || !seen.insert(next) {
                    continue;
                }
                if wet(next) && !pits.contains(&next) {
                    match pit(next) {
                        None => return Some(place),
                        Some(texels) => pits.extend(texels),
                    }
                }
                way.push_back(next);
            }
        }
        None
    }

    /// The center and the radius of each tile.
    fn tile_bounds(&self) -> Vec<(V3, f64)> {
        let flat = |t: usize| unwarp(t as f64 / self.n as f64 * 2.0 - 1.0);
        (0..self.tiles.len())
            .map(|index| {
                let (face, r) = self.tile_rect(index);
                let middle =
                    |a: usize, b: usize| unwarp((a + b) as f64 / (2 * self.n) as f64 * 2.0 - 1.0);
                let center = face_dir(face, middle(r.x0, r.x1), middle(r.y0, r.y1));
                let corners = [(r.x0, r.y0), (r.x1, r.y0), (r.x0, r.y1), (r.x1, r.y1)];
                let radius = corners
                    .map(|(x, y)| chord(center, face_dir(face, flat(x), flat(y))))
                    .into_iter()
                    .fold(0.0, f64::max);
                (center, radius)
            })
            .collect()
    }

    /// Makes the tiles of `wanted` that `parts` does not have.
    fn make_shore(&self, parts: &mut Parts, wanted: &[usize]) {
        let new: Vec<usize> = (wanted.iter().copied())
            .filter(|k| !parts.tiles.contains_key(k))
            .collect();
        if new.is_empty() {
            return;
        }
        let bounds = parts.bounds.clone();
        // The tiles within a distance of a tile. A chord is shorter than its
        // angle.
        let near = |index: usize, reach: f64| -> Vec<usize> {
            let (center, radius) = bounds[index];
            (0..bounds.len())
                .filter(|&k| chord(center, bounds[k].0) <= radius + bounds[k].1 + reach)
                .collect()
        };
        let missing = |sets: &[Vec<usize>], has: &dyn Fn(&usize) -> bool| -> Vec<usize> {
            let all: BTreeSet<usize> = sets.iter().flatten().copied().collect();
            all.into_iter().filter(|k| !has(k)).collect()
        };
        let around = par::tasks(new.len(), |i| near(new[i], parts.reach));
        // The slopes of a tile read the distances of the tiles around it.
        let raws = missing(&around, &|k| parts.raw.contains_key(k));
        let reads = par::tasks(raws.len(), |i| near(raws[i], parts.limit));
        let points = missing(&reads, &|k| parts.points.contains_key(k));
        let made = par::tasks(points.len(), |i| Arc::new(self.shore_points(points[i])));
        parts.points.extend(points.into_iter().zip(made));
        let (limit, reach) = (parts.limit, parts.reach);
        let made = par::tasks(raws.len(), |i| {
            let near = reads[i].iter().flat_map(|k| parts.points[k].iter());
            let points: Vec<V3> = near.copied().collect();
            Arc::new(self.shore_distances(raws[i], &points, limit, reach))
        });
        parts.raw.extend(raws.into_iter().zip(made));
        let made = par::tasks(new.len(), |i| {
            let cells: Vec<&Cell> = (around[i].iter())
                .flat_map(|k| parts.raw[k].cells.iter())
                .collect();
            let (center, radius) = bounds[new[i]];
            let mouths: Vec<&Mouth> = (parts.mouths.iter())
                .filter(|m| chord(center, m.place) <= radius + limit + (3.0 + PIT_REACH) * m.width)
                .collect();
            self.shore_tile(
                new[i],
                &parts.raw[&new[i]],
                &cells,
                (&mouths, parts.stamp.as_ref()),
                limit,
                reach,
            )
        });
        parts.tiles.extend(new.into_iter().zip(made));
    }

    /// The places where the ground crosses sea level between each texel of a
    /// tile and the next texel along the row and along the column.
    fn shore_points(&self, index: usize) -> Vec<V3> {
        let coast = f64::from(self.elevation().sea_level()) - 0.5;
        let (face, rect) = self.tile_rect(index);
        let mut points = Vec::new();
        let height = |(f, x, y)| f64::from(self.level_before(f, x, y)) - coast;
        for y in rect.y0..rect.y1 {
            for x in rect.x0..rect.x1 {
                let h = height((face, x, y));
                for (dx, dy) in [(1, 0), (0, 1), (-1, 0), (0, -1)] {
                    let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                    // A pair inside a face is in the list one time.
                    if (dx < 0 && x > 0) || (dy < 0 && y > 0) {
                        continue;
                    }
                    let next = self.neighbor(face, nx, ny);
                    let g = height(next);
                    if (h > 0.0) != (g > 0.0) {
                        let (a, b) = (
                            self.texel_dir(face, x, y),
                            self.texel_dir(next.0, next.1, next.2),
                        );
                        let t = h / (h - g);
                        points.push(normalize(add(scale(a, 1.0 - t), scale(b, t))));
                    }
                }
            }
        }
        points
    }

    /// The distance from each texel of a tile to the nearest of `points`, and
    /// the cells of the slopes.
    fn shore_distances(&self, index: usize, points: &[V3], limit: f64, reach: f64) -> Raw {
        let (face, rect) = self.tile_rect(index);
        let t = self.tile;
        let sea = f64::from(self.elevation().sea_level());
        let mut distance = vec![0.0f32; t * t];
        let mut any = false;
        let mut near = Vec::new();
        for y0 in (rect.y0..rect.y1).step_by(BLOCK) {
            for x0 in (rect.x0..rect.x1).step_by(BLOCK) {
                let (x1, y1) = ((x0 + BLOCK).min(rect.x1), (y0 + BLOCK).min(rect.y1));
                let center = self.texel_dir(face, (x0 + x1 - 1) / 2, (y0 + y1 - 1) / 2);
                let corners = [(x0, y0), (x1 - 1, y0), (x0, y1 - 1), (x1 - 1, y1 - 1)];
                let radius = corners
                    .map(|(x, y)| chord(center, self.texel_dir(face, x, y)))
                    .into_iter()
                    .fold(0.0, f64::max);
                let least = (points.iter())
                    .map(|&p| chord2(center, p))
                    .fold(f64::INFINITY, f64::min)
                    .sqrt();
                near.clear();
                if least <= limit + radius {
                    let far = least + 2.0 * radius + 1e-12;
                    near.extend(points.iter().filter(|&&p| chord2(center, p) <= far * far));
                }
                for y in y0..y1 {
                    for x in x0..x1 {
                        let p = self.texel_dir(face, x, y);
                        let d = (near.iter())
                            .map(|&q| chord2(p, q))
                            .fold(f64::INFINITY, f64::min)
                            .sqrt();
                        let d = if d.is_finite() { angle_of(d) } else { limit };
                        any |= d < limit;
                        let land = f64::from(self.level_before(face, x, y)) >= sea;
                        let d = d.min(limit) as f32;
                        distance[self.offset(x, y)] = if land { d } else { -d };
                    }
                }
            }
        }
        let mut cells = Vec::new();
        if any {
            for y0 in (rect.y0..rect.y1).step_by(CELL) {
                for x0 in (rect.x0..rect.x1).step_by(CELL) {
                    let (x1, y1) = ((x0 + CELL).min(rect.x1), (y0 + CELL).min(rect.y1));
                    let mut cell = Cell {
                        center: self.texel_dir(face, (x0 + x1) / 2, (y0 + y1) / 2),
                        land: [0.0; 2],
                        sea: [0.0; 2],
                    };
                    for y in y0..y1 {
                        for x in x0..x1 {
                            let d = f64::from(distance[self.offset(x, y)]);
                            if d.abs() > 0.5 * reach {
                                continue;
                            }
                            let h = f64::from(self.level_before(face, x, y)) - sea;
                            let side = if d > 0.0 {
                                &mut cell.land
                            } else {
                                &mut cell.sea
                            };
                            side[0] += d.abs();
                            side[1] += h.abs();
                        }
                    }
                    if cell.land[0] + cell.sea[0] > 0.0 {
                        cells.push(cell);
                    }
                }
            }
        }
        Raw {
            distance: any.then_some(distance),
            cells,
        }
    }

    /// The tile of the field from its distances and the cells near it.
    #[allow(clippy::too_many_arguments)]
    fn shore_tile(
        &self,
        index: usize,
        raw: &Raw,
        cells: &[&Cell],
        (mouths, stamp): (&[&Mouth], Option<&Stamp>),
        limit: f64,
        reach: f64,
    ) -> Option<Arc<ShoreTile>> {
        let distance = raw.distance.as_ref()?;
        let (face, rect) = self.tile_rect(index);
        let t = self.tile;
        let texel = FRAC_PI_2 / self.n as f64;
        let size = CELL as f64 * texel;
        // The slopes at the corners of the cells. Two tiles share the corners
        // on their common edge, so the slopes have no step there.
        let corners = |a: usize, b: usize| (b - a).div_ceil(CELL) + 1;
        let (w, h) = (corners(rect.x0, rect.x1), corners(rect.y0, rect.y1));
        let flat = |t: usize| unwarp(t.min(self.n) as f64 / self.n as f64 * 2.0 - 1.0);
        let mut slopes = Vec::with_capacity(w * h);
        for j in 0..h {
            for i in 0..w {
                let p = face_dir(face, flat(rect.x0 + i * CELL), flat(rect.y0 + j * CELL));
                let (mut land, mut sea) = ([0.0; 2], [0.0; 2]);
                for cell in cells {
                    let d = chord(p, cell.center);
                    let k = d / (reach + size);
                    if k >= 1.0 {
                        continue;
                    }
                    let weight = (1.0 - k * k).powi(2) / (d * d + size * size);
                    for a in 0..2 {
                        land[a] += weight * cell.land[a];
                        sea[a] += weight * cell.sea[a];
                    }
                }
                let slope = |[d, h]: [f64; 2]| if d > 0.0 { h / d * texel } else { 0.0 };
                slopes.push([slope(land), slope(sea)]);
            }
        }
        let mut texels = vec![[32768, 0, 0, 0]; t * t];
        for y in rect.y0..rect.y1 {
            for x in rect.x0..rect.x1 {
                let at = |v: usize| (v as f64 + 0.5) / CELL as f64;
                let (u, v) = (at(x - rect.x0), at(y - rect.y0));
                let (i, j) = (u as usize, v as usize);
                let (u, v) = (u - i as f64, v - j as f64);
                let slope = |side: usize| {
                    let s = |i: usize, j: usize| slopes[j * w + i][side];
                    let low = s(i, j) + (s(i + 1, j) - s(i, j)) * u;
                    let high = s(i, j + 1) + (s(i + 1, j + 1) - s(i, j + 1)) * u;
                    ((low + (high - low) * v) * SLOPE_PARTS)
                        .round()
                        .clamp(1.0, 65535.0) as u16
                };
                let offset = self.offset(x, y);
                let d = f64::from(distance[offset]);
                // A texel of land is at least one step from the shore.
                let steps = (d / limit * STEPS).round().abs().clamp(1.0, STEPS);
                let steps = if d.is_sign_positive() { steps } else { -steps };
                let p = self.texel_dir(face, x, y);
                // A texel in front of a mouth is as far from the mouth as
                // from the shore. The gap gets wider toward the sea.
                let mut wall = None;
                let land = d.is_sign_positive();
                let open = (mouths.iter())
                    .map(|m| {
                        let aside = if !land {
                            chord(p, m.place) - d.abs()
                        } else if m.place == m.end {
                            return 0.0;
                        } else {
                            to_line(p, m.end, m.place)
                        };
                        if aside >= 2.6 * m.width {
                            return 0.0;
                        }
                        // The noise of the walls goes on into the new land.
                        let noise = || stamp.map_or(0.0, |stamp| noise::inlet_wall(p, stamp));
                        let wall = *wall.get_or_insert_with(noise);
                        let core = smoothstep(aside, 0.2 * m.width, m.width);
                        let aside = aside + 0.8 * m.width * wall * core;
                        m.weight * (1.0 - smoothstep(aside, 0.6 * m.width, 1.8 * m.width))
                    })
                    .fold(0.0, f64::max);
                texels[offset] = [
                    (steps + 32768.0) as u16,
                    slope(0),
                    slope(1),
                    (open * 65535.0).round() as u16,
                ];
            }
        }
        Some(Arc::new(ShoreTile { texels }))
    }
}
