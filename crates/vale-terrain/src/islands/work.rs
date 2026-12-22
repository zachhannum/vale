//! The work of an island chain stroke, in parts.
//!
//! The chain is laid tile by tile and eroded group by group. The key of a
//! part holds all the inputs of its result. `early` computes the parts that
//! new points of the line are not likely to change, and `finish` computes
//! only the parts whose keys are new. Thus the result does not depend on the
//! work of `early`.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex, PoisonError};

use super::*;
use crate::heightmap::TexelRect;
use crate::line::{LinePlan, LineSegment, rect_circle};
use crate::margin::{circle_window, island_cell_window};
use crate::math::angle;
use crate::par;

/// The number of texels along one side of a tile.
const TILE: usize = 64;
/// The number of tiles between two checks of `stop` and two calls of
/// `progress`.
const BATCH: usize = 128;

/// The work of one island chain stroke on the ground from before it.
pub struct ChainWork {
    ground: Heightmap,
    /// The rate of the rivers, from 0 to 1.
    amount: f64,
    /// Sets the rain, the channels, and the branching of an erosion.
    settings: Box<dyn Fn(&mut Erosion) + Send + Sync>,
    done: Mutex<Done>,
}

#[derive(Default)]
struct Done {
    tiles: HashMap<TileId, Arc<Tile>>,
    /// The steps of each group, by their key.
    groups: HashMap<u64, Arc<Vec<ErodeStep>>>,
}

/// The face and the place of a tile on it.
type TileId = (usize, usize, usize);

/// A tile with the chain laid on it.
struct Tile {
    /// The hash of the segments of the line that can reach it.
    segments: u64,
    /// The first and the last place along the line of its texels.
    u: (f64, f64),
    /// The hash of all its inputs.
    key: u64,
    /// The levels, or no levels if the chain does not change the tile.
    levels: Vec<u16>,
}

/// A tile that the line can reach.
struct Near {
    id: TileId,
    rect: TexelRect,
    /// A circle around the tile.
    center: V3,
    radius: f64,
    /// The segments that can reach it.
    segments: Vec<LineSegment>,
    hash: u64,
}

/// A hash of numbers.
#[derive(Default)]
struct Key(DefaultHasher);

impl Key {
    fn add(&mut self, numbers: &[f64]) {
        for v in numbers {
            self.0.write_u64(v.to_bits());
        }
    }
}

/// A placed chain with its line.
struct View<'a> {
    line: &'a IslandLine,
    chain: Arc<Chain>,
    /// The whole line.
    plan: LinePlan,
    near: Vec<Near>,
}

impl<'a> View<'a> {
    /// The view of a line with placed blocks.
    fn new(line: &'a IslandLine) -> Option<View<'a>> {
        let chain = line.chain.clone()?;
        let plan = line.line.plan_between(0.0..line.length());
        let n = plan.face_size;
        let reach = 1.02 * REACH * plan.radius;
        let hashes: Vec<u64> = plan.segments.iter().map(segment_hash).collect();
        let mut ids: Vec<TileId> = Vec::new();
        for (face, rect) in plan.rects.iter().enumerate() {
            let Some(rect) = *rect else { continue };
            for y in rect.y0 / TILE..rect.y1.div_ceil(TILE) {
                ids.extend((rect.x0 / TILE..rect.x1.div_ceil(TILE)).map(|x| (face, x, y)));
            }
        }
        let near = par::tasks(ids.len(), |k| {
            let id @ (face, x, y) = ids[k];
            let rect = TexelRect {
                x0: x * TILE,
                y0: y * TILE,
                x1: ((x + 1) * TILE).min(n),
                y1: ((y + 1) * TILE).min(n),
            };
            let (center, radius) = rect_circle(n, face, rect);
            let mut hash = DefaultHasher::new();
            let mut segments = Vec::new();
            for (segment, h) in plan.segments.iter().zip(&hashes) {
                if segment.distance(center) < radius + reach {
                    segments.push(*segment);
                    h.hash(&mut hash);
                }
            }
            (!segments.is_empty()).then(|| Near {
                id,
                rect,
                center,
                radius,
                segments,
                hash: hash.finish(),
            })
        });
        Some(View {
            line,
            chain,
            near: near.into_iter().flatten().collect(),
            plan,
        })
    }

    /// The plan with only these segments.
    fn plan_of(&self, segments: Vec<LineSegment>) -> LinePlan {
        LinePlan {
            face_size: self.plan.face_size,
            radius: self.plan.radius,
            rects: [None; FACES],
            tail: 0..segments.len(),
            segments,
            done: 0,
            joint: None,
            end: self.plan.end,
            length: self.plan.length,
        }
    }

    /// The key of a tile whose texels have the places `u` along the line,
    /// and the part of the chain that gives their heights.
    fn key(&self, near: &Near, u: (f64, f64)) -> (u64, Chain) {
        let r = self.line.spec.ridge();
        let part = self.chain.part(u, r);
        let mut key = Key::default();
        near.hash.hash(&mut key.0);
        for b in &part.blocks {
            b.seed.hash(&mut key.0);
            key.add(&[b.start, b.length, b.across.0, b.across.1]);
            key.add(&[b.width, b.level, b.tilt]);
        }
        for m in &part.massifs {
            m.seed.hash(&mut key.0);
            key.add(&[m.u, m.across, m.cos, m.sin, m.length, m.width, m.height_m]);
        }
        // The end of the line changes only the ground near it, and all the
        // ground of a short line.
        if part.short > 0.0 || part.length - u.1 < END * r {
            key.add(&[part.short, part.length]);
        }
        (key.0.finish(), part)
    }

    /// Whether new points of the line are not likely to change the tile.
    fn is_fixed(&self, near: &Near) -> bool {
        let r = self.line.spec.ridge();
        let pen = self.line.line.at(self.plan.length);
        if angle(pen, near.center) < near.radius + 1.03 * REACH * r {
            return false;
        }
        let plan = self.plan_of(near.segments.clone());
        let n = self.plan.face_size;
        let (x, y) = (near.rect.x0 as f64, near.rect.y0 as f64);
        let side = TILE as f64;
        let mut last = f64::NEG_INFINITY;
        for k in 0..9 {
            let at = |v: f64, k: i32| {
                crate::cube::unwarp((v + 0.5 * side * f64::from(k)) / n as f64 * 2.0 - 1.0)
            };
            let p = crate::cube::face_dir(near.id.0, at(x, k % 3), at(y, k / 3));
            if let Some(at) = plan.point_near(p) {
                last = last.max(at.u);
            }
        }
        // A block that is not placed yet can reach this far back.
        let back = (1.6 * WARP + (0.2 * LENGTH.1).max(1.01 * FOOTHILLS * MASSIF_LENGTH.1)) * r;
        last + back < self.chain.fixed && last + END * r < self.plan.length
    }

    /// The tiles that the window reads.
    fn tiles_of(&self, window: Window) -> Vec<usize> {
        let n = window.face_size as i64;
        let side = (window.cells * window.cell) as i64;
        let (x0, y0) = (window.x0 - 1, window.y0 - 1);
        let (x1, y1) = (window.x0 + side + 1, window.y0 + side + 1);
        // Past the edge of its face, the window reads the faces next to it.
        let past = x0 < 0 || y0 < 0 || x1 > n || y1 > n;
        let (center, radius) = window_circle(window);
        let reads = |near: &Near| {
            if near.id.0 == window.face {
                let t = near.rect;
                return (t.x0 as i64) < x1
                    && t.x1 as i64 > x0
                    && (t.y0 as i64) < y1
                    && t.y1 as i64 > y0;
            }
            past && angle(near.center, center) < 1.05 * radius + near.radius
        };
        (0..self.near.len())
            .filter(|&k| reads(&self.near[k]))
            .collect()
    }
}

/// The end of the line lowers the chain up to this many brush radii from
/// the end.
const END: f64 = 0.6;

/// A circle around a window: its center and its radius.
fn window_circle(window: Window) -> (V3, f64) {
    let half = window.cells as f64 / 2.0;
    let center = window.dir(half, half);
    let side = |k: i32| f64::from(k) * half;
    let radius = (0..9)
        .map(|k| angle(center, window.dir(side(k % 3), side(k / 3))))
        .fold(0.0, f64::max);
    (center, radius)
}

fn segment_hash(s: &LineSegment) -> u64 {
    let mut key = Key::default();
    for v in [s.n, s.m0, s.m1] {
        key.add(&v);
    }
    key.add(&[s.u0, s.len, s.q0, s.q1]);
    (s.first, s.last).hash(&mut key.0);
    key.0.finish()
}

/// A group of islands with the tiles that its erosion reads.
struct Part {
    group: Group,
    /// The window of the erosion, and the window of the fine pass if its
    /// cells are smaller.
    window: Window,
    fine: Option<Window>,
    key: u64,
}

impl ChainWork {
    /// The work on `ground`, the heightmap from before the stroke. `amount`
    /// from 0 to 1 is the rate of the rivers, and `settings` sets the rest of
    /// each erosion.
    pub fn new(
        ground: Heightmap,
        amount: f64,
        settings: impl Fn(&mut Erosion) + Send + Sync + 'static,
    ) -> ChainWork {
        ChainWork {
            ground,
            amount,
            settings: Box::new(settings),
            done: Mutex::default(),
        }
    }

    /// The ground from before the stroke.
    pub fn ground(&self) -> &Heightmap {
        &self.ground
    }

    fn done(&self) -> std::sync::MutexGuard<'_, Done> {
        self.done.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The numbers of tiles and of groups that are done.
    #[cfg(test)]
    pub(super) fn parts(&self) -> (usize, usize) {
        let done = self.done();
        (done.tiles.len(), done.groups.len())
    }

    /// Computes the parts of the chain of `line` that new points of the line
    /// are not likely to change. Call it while the pen draws the line. It
    /// ends before it is done when `stop` returns true.
    pub fn early(&self, line: &IslandLine, stop: impl Fn() -> bool + Sync) {
        let mut line = line.clone();
        line.place(self.ground.elevation(), false);
        let Some(view) = View::new(&line) else { return };
        if view.chain.fixed <= 0.0 {
            return;
        }
        let (mut tiles, missing) = self.tiles(&view);
        let missing: Vec<usize> = (missing.into_iter())
            .filter(|&k| view.is_fixed(&view.near[k]))
            .collect();
        if !self.lay(&view, &missing, &mut tiles, &stop, |_| {}) {
            return;
        }
        let parts: Vec<Part> = (line.groups().into_iter())
            .filter(|group| group.fixed)
            .filter_map(|group| self.part(&view, group, &tiles))
            .collect();
        let missing: Vec<Part> = {
            let done = self.done();
            let new = |p: &Part| !done.groups.contains_key(&p.key);
            parts.into_iter().filter(new).collect()
        };
        if missing.is_empty() || stop() {
            return;
        }
        let laid = self.laid(&view, &tiles).0;
        par::tasks(missing.len(), |k| {
            if !stop() {
                let part = &missing[k];
                let steps = Arc::new(self.erode(&view, &laid, part));
                self.done().groups.insert(part.key, steps);
            }
        });
    }

    /// Lays and erodes the chain of a line after its last point. `progress`
    /// gets the share of the chain that is laid, from 0 to 1. `laid` gets the
    /// laid chain before its erosion, and the texels that changed. Returns
    /// the eroded chain, and the texels that the erosion changed.
    pub fn finish(
        &self,
        line: &IslandLine,
        progress: impl Fn(f64),
        laid: impl FnOnce(&Heightmap, [Option<TexelRect>; FACES]),
    ) -> (Heightmap, [Option<TexelRect>; FACES]) {
        let mut line = line.clone();
        line.finish(&self.ground);
        let Some(view) = View::new(&line).filter(|_| line.len() > 1) else {
            laid(&self.ground, [None; FACES]);
            return (self.ground.snapshot(), [None; FACES]);
        };
        let (mut tiles, missing) = self.tiles(&view);
        self.lay(&view, &missing, &mut tiles, &|| false, progress);
        let (mut map, rects) = self.laid(&view, &tiles);
        laid(&map, rects);
        let parts: Vec<Part> = (line.groups().into_iter())
            .filter_map(|group| self.part(&view, group, &tiles))
            .collect();
        let known: Vec<Option<Arc<Vec<ErodeStep>>>> = {
            let done = self.done();
            let known = parts.iter().map(|p| done.groups.get(&p.key).cloned());
            known.collect()
        };
        let steps = par::tasks(parts.len(), |k| {
            (known[k].clone()).unwrap_or_else(|| Arc::new(self.erode(&view, &map, &parts[k])))
        });
        let mut eroded: [Option<TexelRect>; FACES] = [None; FACES];
        for step in steps.iter().flat_map(|steps| steps.iter()) {
            map.erode(step);
            for (all, rect) in eroded.iter_mut().zip(step.rects()) {
                *all = union(*all, rect);
            }
        }
        (map, eroded)
    }

    /// The tiles of the view that are done, by their number, and the numbers
    /// of the other tiles.
    fn tiles(&self, view: &View) -> (HashMap<usize, Arc<Tile>>, Vec<usize>) {
        let known: Vec<Option<Arc<Tile>>> = {
            let done = self.done();
            (view.near.iter())
                .map(|near| done.tiles.get(&near.id).cloned())
                .collect()
        };
        let valid = par::cells(view.near.len(), |k| {
            known[k].as_ref().is_some_and(|tile| {
                let near = &view.near[k];
                tile.segments == near.hash && tile.key == view.key(near, tile.u).0
            })
        });
        let missing = (0..view.near.len()).filter(|&k| !valid[k]).collect();
        let tiles = (known.into_iter().enumerate())
            .filter_map(|(k, tile)| Some((k, tile.filter(|_| valid[k])?)))
            .collect();
        (tiles, missing)
    }

    /// Lays the chain on the `missing` tiles and adds them to `tiles`.
    /// Returns false if `stop` ended the work.
    fn lay(
        &self,
        view: &View,
        missing: &[usize],
        tiles: &mut HashMap<usize, Arc<Tile>>,
        stop: &impl Fn() -> bool,
        progress: impl Fn(f64),
    ) -> bool {
        let count = missing.len().max(1) as f64;
        for (i, batch) in missing.chunks(BATCH).enumerate() {
            if stop() {
                return false;
            }
            progress((i * BATCH) as f64 / count);
            let laid = par::tasks(batch.len(), |k| {
                Arc::new(self.lay_tile(view, &view.near[batch[k]]))
            });
            let mut done = self.done();
            for (&k, tile) in batch.iter().zip(laid) {
                done.tiles.insert(view.near[k].id, tile.clone());
                tiles.insert(k, tile);
            }
        }
        progress(1.0);
        true
    }

    fn lay_tile(&self, view: &View, near: &Near) -> Tile {
        let plan = view.plan_of(near.segments.clone());
        let (face, rect) = (near.id.0, near.rect);
        let mut levels = Vec::with_capacity(TILE * TILE);
        self.ground.read_rect(face, rect, &mut levels);
        let mut places = Vec::with_capacity(levels.len());
        let mut u = (f64::INFINITY, f64::NEG_INFINITY);
        for y in rect.y0..rect.y1 {
            for x in rect.x0..rect.x1 {
                let p = self.ground.texel_dir(face, x, y);
                let at = plan.point_near(p);
                if let Some(at) = &at {
                    u = (u.0.min(at.u), u.1.max(at.u));
                }
                places.push(at.map(|at| (at, p)));
            }
        }
        let (key, part) = view.key(near, u);
        let mut changed = false;
        for (level, place) in levels.iter_mut().zip(places) {
            if let Some((at, p)) = place {
                let new = part.level_of(*level, at, p, &view.line.spec);
                changed |= new != *level;
                *level = new;
            }
        }
        if !changed {
            levels = Vec::new();
        }
        Tile {
            segments: near.hash,
            u,
            key,
            levels,
        }
    }

    /// The ground with the tiles laid on it, and the texels that changed.
    fn laid(
        &self,
        view: &View,
        tiles: &HashMap<usize, Arc<Tile>>,
    ) -> (Heightmap, [Option<TexelRect>; FACES]) {
        let mut map = self.ground.snapshot();
        let mut rects: [Option<TexelRect>; FACES] = [None; FACES];
        for (&k, tile) in tiles.iter().filter(|(_, tile)| !tile.levels.is_empty()) {
            let Near { id, rect, .. } = view.near[k];
            map.store_rect(id.0, rect, &tile.levels);
            rects[id.0] = union(rects[id.0], Some(rect));
        }
        (map, rects)
    }

    /// The erosion of a group, if `tiles` holds each tile that it reads.
    fn part(&self, view: &View, group: Group, tiles: &HashMap<usize, Arc<Tile>>) -> Option<Part> {
        let n = view.plan.face_size;
        let window = island_cell_window(&group.circles, n, view.line.spec.ridge());
        let fine = circle_window(&group.circles, n);
        let fine = (fine != window).then_some(fine);
        let mut key = Key::default();
        for window in [Some(window), fine].into_iter().flatten() {
            let Window { face, x0, y0, .. } = window;
            (face, x0, y0, window.cell, window.cells).hash(&mut key.0);
            for k in view.tiles_of(window) {
                view.near[k].id.hash(&mut key.0);
                tiles.get(&k)?.key.hash(&mut key.0);
            }
        }
        key.add(&[group.own.0, group.own.1]);
        for (center, radius) in &group.circles {
            key.add(center);
            key.add(&[*radius]);
        }
        Some(Part {
            group,
            window,
            fine,
            key: key.0.finish(),
        })
    }

    /// The steps of the erosion of a group on the `laid` ground: the step of
    /// the rivers and the waves, and the step of the fine valleys.
    fn erode(&self, view: &View, laid: &Heightmap, part: &Part) -> Vec<ErodeStep> {
        let spec = view.line.spec;
        let chain = &view.chain;
        let r = spec.ridge();
        let own = part.group.own;
        let brushes = brushes_of(&part.group.circles);
        let shaping = || Shaping {
            elevation: chain.elevation,
            limits: spec.limits,
            r,
            world_km: spec.world_km,
            size: spec.radius * spec.world_km / ISLANDS_RADIUS_KM,
        };
        let cells_of = |map: &Heightmap, window: Window| {
            let mut cells = Erosion::window_alone(&WindowHeights::new(map, window));
            cells.set_limits(spec.limits);
            (self.settings)(&mut cells);
            cells
        };
        let (center, radius) = window_circle(part.fine.unwrap_or(part.window));
        let reach = 1.1 * radius + 1.02 * REACH * r;
        let near = view.plan.segments.iter();
        let near = near.filter(|s| s.distance(center) < reach);
        let plan = view.plan_of(near.copied().collect());
        let is_own = |dir| {
            let at = plan.point_near(dir)?;
            Some(at.u >= own.0 && at.u < own.1)
        };
        let place = |dir| Some((is_own(dir)?, chain.hardness(dir, r)));
        // The fine pass does not use the hardness.
        let own_place = |dir| Some((is_own(dir)?, 0.0));
        let mut cells = cells_of(laid, part.window);
        let before = WindowHeights::new(&self.ground, part.window);
        let step = erode_cells(
            &mut cells,
            &before,
            &brushes,
            shaping(),
            self.amount,
            place,
            true,
        );
        // The fine pass adds the valleys that are smaller than the cells.
        let Some(window) = part.fine else {
            return vec![step];
        };
        let mut eroded = laid.snapshot();
        eroded.erode(&step);
        let mut cells = cells_of(&eroded, window);
        let before = WindowHeights::new(&self.ground, window);
        let laid = WindowHeights::new(laid, window);
        let amount = self.amount;
        let fine = refine_cells(
            &mut cells,
            &before,
            &laid,
            &brushes,
            shaping(),
            amount,
            own_place,
            true,
        );
        vec![step, fine]
    }
}

fn union(a: Option<TexelRect>, b: Option<TexelRect>) -> Option<TexelRect> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.union(b)),
        (a, b) => a.or(b),
    }
}
