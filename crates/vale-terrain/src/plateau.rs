//! The plateau brush.
//!
//! A stroke keeps a grid that is fixed on the sphere. Each node of the grid
//! has a dose: the time that it was under the brush, times the flow and the
//! weight of the brush. The growth of a node comes from its dose, so the
//! plateau fills in and spreads while the pen holds still. A step adds the
//! dose of the pen places since the last step, so its cost does not grow with
//! the length of the stroke, and the sizes of the steps do not change the
//! result. A node is in the plateau if the node and the center of its fault
//! cell have grown, so the edge runs along straight faults. A texel gets the
//! height of the plateau from its distance to the edge, so the slopes are
//! soft and have no steps. A texel moves from its level from before the
//! stroke toward the top of the plateau, and it does not go down. Thus a
//! second stroke over the plateau changes nothing, and two strokes side by
//! side join.

use std::collections::{BTreeSet, HashMap};
use std::f64::consts::FRAC_PI_2;

use crate::cube::{Elevation, FACES, face_dir, face_of, unwarp, warp};
use crate::heightmap::{Heightmap, Limits, TexelRect, brush_rect, hash, noise3};
use crate::line::{smoothstep, unit};
use crate::margin::smooth_min;
use crate::math::{V3, add, dot, length, normalize, scale};
use crate::seamount::{PenPlace, gdh1_depth, par_map};

/// The default height of the top above the floor when the plateau forms,
/// in meters, and the range of the setting.
pub const PLATEAU_HEIGHT_M: f64 = 4000.0;
pub const PLATEAU_HEIGHT_RANGE: std::ops::RangeInclusive<f64> = 500.0..=8000.0;

/// The default age of the plateau in millions of years.
pub const PLATEAU_AGE_MYR: f64 = 120.0;

/// The most nodes of the grid in a plan.
pub const PLATEAU_NODES: usize = 160 * 160;

/// The number of 32-bit numbers before the nodes in `PlateauPlan::floats`,
/// and the largest number of a plan.
pub const PLATEAU_HEADER: usize = 16;
pub const PLATEAU_FLOATS: usize = PLATEAU_HEADER + PLATEAU_NODES;

/// The cells of the grid of a stroke across the ground that one pen place
/// can change.
const GRID_CELLS: f64 = 159.0;

/// The distances to the edge stop at this angle in radians, on a small world.
const FAR_MOST: f64 = 0.5;

/// The settings of a plateau stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plateau {
    /// The height of the top above the floor when the plateau forms, in
    /// meters.
    pub height_m: f64,
    /// The age of the plateau in millions of years.
    pub age_myr: f64,
    pub world_km: f64,
    pub seed: u32,
    pub limits: Limits,
}

/// The top sinks by this part of the GDH1 curve from age 0, because the
/// thick crust is light and the plate under it is only partly hot.
const SINK: f64 = 0.5;

/// The top keeps at least this part of the height.
const KEEP: f64 = 0.2;

/// The floor is this percentile of the ground in a window of `FLOOR_REACH`
/// brush radii.
const FLOOR_PERCENTILE: f64 = 0.1;
const FLOOR_REACH: f64 = 6.0;

/// The top stays below a ceiling in meters, under sea level, and it rounds
/// into the ceiling over a height in meters. Thus a plateau never reaches
/// the sea surface.
const CEILING_M: f64 = -50.0;
const CEILING_ROUND_M: f64 = 300.0;

/// The warp of the growth: each octave moves a point by up to this part of
/// its wavelength. The first wavelength is 2 brush radii, and the last is
/// 3 texels. The warp moves a point by at most `WARP_REACH` brush radii.
const WARP: f64 = 0.08;
const WARP_TEXELS: f64 = 3.0;
const WARP_REACH: f64 = 0.56;

/// A node of the grid is in the plateau if the growth there is above
/// `GROWN`, and the growth at the center of its fault cell is above
/// `CELL_GROWN`. A fault cell is a cell of a seeded Voronoi field. Its size
/// is a part of the brush radius, at least a number of texels and at most a
/// size in kilometers, and it is this many times as long along a seeded
/// axis of the world.
const GROWN: f64 = 0.15;
const CELL_GROWN: f64 = 0.6;
const CELL_PART: f64 = 0.45;
const CELL_TEXELS: f64 = 8.0;
const CELL_MAX_KM: f64 = 150.0;
const CELL_STRETCH: f64 = 1.6;

/// The distances are blurred this many times over 3 by 3 nodes, so the
/// corners of the faults are round.
const BLURS: usize = 3;

/// The edge of the plateau is a foot and a long ramp, as the edges of the
/// Manihiki Plateau are. The foot rises to `FOOT` of the height over
/// `SCARP` times the height of the top, and it steps up in 3 fault blocks.
/// The ramp rises to the top with a length of `RAMP` times the height of
/// the top, and at most `RAMP_WARP` brush radii, so a small plateau still
/// reaches its top.
const SCARP: f64 = 8.0;
const FOOT: f64 = 0.35;
const RAMP: f64 = 24.0;
const RAMP_WARP: f64 = 0.25;
const FAULTS: [(f64, f64, f64); 3] = [(0.45, 0.0, 0.22), (0.35, 0.4, 0.58), (0.2, 0.8, 0.95)];
/// The faults move by up to this part of the foot along the edge, with
/// this wavelength in kilometers.
const FAULT_SHIFT: f64 = 0.25;
const FAULT_KM: f64 = 60.0;

/// A fractal noise moves the edge, so the outline is uneven at small
/// scales. The first octave has this wavelength in kilometers, and each
/// next octave has half the wavelength and `EDGE_GAIN` of the amplitude,
/// down to 3 texels. The sum of the octaves is at most `EDGE_REACH` brush
/// radii.
const EDGE_KM: f64 = 160.0;
const EDGE_GAIN: f64 = 0.5;
const EDGE_REACH: f64 = 0.2;

/// The relief of the top in meters, with the wavelength of each octave in
/// kilometers.
const RELIEF: [(f64, f64); 3] = [(300.0, 250.0), (120.0, 60.0), (40.0, 15.0)];

/// The salts of the seeded fields.
const SALT_WARP: u32 = 0x5a17_0000;
const SALT_FAULT: u32 = 0x5a17_1000;
const SALT_AXIS: u32 = 0x5a17_3000;
const SALT_RELIEF: u32 = 0x5a17_4000;
const SALT_EDGE: u32 = 0x5a17_6000;
const SALT_CELL: u32 = 0x5a17_7000;

/// The slots of the header of `PlateauPlan::floats`. The nodes come after it,
/// `NODES_X` nodes in each of `NODES_Y` rows. A node holds the signed distance
/// to the edge in kilometers, positive in the plateau. `FIRST_X` and `FIRST_Y`
/// are the first texel of the rectangle, `CELL_X` and `CELL_Y` its place on
/// the nodes, and `CELL_STEP` is the width of a texel in cells.
const FLOOR_LEVEL: usize = 0;
const TOP_LEVEL: usize = 1;
const TOP_M: usize = 2;
const WORLD_KM: usize = 3;
const SEED_LOW: usize = 4;
const SEED_HIGH: usize = 5;
const WARP_KM: usize = 6;
const TEXEL_KM: usize = 7;
const NODES_X: usize = 8;
const NODES_Y: usize = 9;
const FIRST_X: usize = 10;
const FIRST_Y: usize = 11;
const CELL_X: usize = 12;
const CELL_Y: usize = 13;
const CELL_STEP: usize = 14;

/// The height of the top above the floor at an age, for a height when the
/// plateau formed. The top sinks by the GDH1 curve.
pub fn plateau_top_m(height_m: f64, age_myr: f64) -> f64 {
    let sink = SINK * (gdh1_depth(age_myr.max(0.0)) - gdh1_depth(0.0));
    (height_m - sink).max(KEEP * height_m)
}

/// The nodes along one side of a tile of the grid.
const TILE: usize = 16;

/// The nodes past the edge of a face that the blur reads.
const HALO: usize = BLURS;

/// The most texels that one plan, and thus one GPU draw, covers.
pub const PLATEAU_DRAW_TEXELS: usize = 512 * 512;

/// The rate of growth for each second under the brush, at full flow. At half
/// flow, the flow of a mouse, the first fault cell shows after 0.08 seconds,
/// so a quick stroke still makes a plateau.
pub const PLATEAU_RATE: f64 = 24.0;

/// A tile of the grid: its face and its place on the face, in tiles.
type TileKey = (usize, usize, usize);

/// The grid of a stroke. It covers the cube faces, `cells` cells along one
/// side of a face, with nodes at the corners of the cells. The nodes on an
/// edge between two faces are on both faces, at equal directions.
#[derive(Clone, Debug)]
struct Grid {
    cells: usize,
    cell_km: f64,
    fault_km: f64,
    axis: V3,
    /// The flat face coordinate of each node index from `-HALO`.
    flats: Vec<f64>,
    index: HashMap<TileKey, usize>,
    tiles: Vec<Tile>,
    /// The index of each fault cell in `sites`.
    site_index: HashMap<[u32; 3], u32>,
    sites: Vec<Site>,
}

/// The nodes of a tile, row by row, `w` nodes in a row.
#[derive(Clone, Debug)]
struct Tile {
    key: TileKey,
    w: usize,
    h: usize,
    /// The circle around the nodes: its center and its radius in radians.
    center: V3,
    radius: f64,
    dirs: Vec<V3>,
    /// The nodes after the warp of the growth.
    warped: Vec<V3>,
    /// The fault cell of each node, and each fault cell of the tile.
    sites: Vec<u32>,
    own_sites: Vec<u32>,
    /// The dose of each node: its time under the brush, times the rate, the
    /// flow, and the weight of the brush.
    dose: Vec<f64>,
    inside: Vec<bool>,
    /// The points where the edge of the plateau crosses between a node of the
    /// tile and the next node of its row or its column.
    edges: Vec<V3>,
    /// The signed distance to the edge in kilometers, before the blur and
    /// after it.
    raw: Vec<f32>,
    distance: Vec<f32>,
}

/// A fault cell: the place of its center after the warp, and its dose.
#[derive(Clone, Debug)]
struct Site {
    warped: V3,
    dose: f64,
}

/// A new tile, and the key and the place of the fault cell of each node.
struct NewTile {
    tile: Tile,
    sites: Vec<([u32; 3], V3)>,
}

/// A plateau stroke: its settings, and the grid of its growth.
#[derive(Clone, Debug)]
pub struct PlateauStroke {
    spec: Plateau,
    face_size: usize,
    /// The floor of the stroke in meters. The first step sets it.
    floor_m: Option<f64>,
    /// The brush radius of the first place, in radians. It sets the warp.
    warp: f64,
    grid: Option<Grid>,
    /// The number of threads of a step.
    threads: usize,
}

/// The texels of one rectangle that a step of a plateau stroke changes, and
/// what they need.
#[derive(Clone, Debug, PartialEq)]
pub struct PlateauPlan {
    pub limits: Limits,
    pub face_size: usize,
    /// One rectangle, of at most `PLATEAU_DRAW_TEXELS` texels.
    pub rects: [Option<TexelRect>; FACES],
    /// The elevation range of the heightmap.
    pub elevation: Elevation,
    floats: Vec<f32>,
}

/// The lengths of a stroke in kilometers that set the reach of a step.
#[derive(Clone, Copy)]
struct Reach {
    top_km: f64,
    /// The distance from the edge where the height reaches the top, and
    /// past which the distances of the grid stop.
    far_km: f64,
    /// The largest distance from the edge where the ground changes outside
    /// the plateau.
    foot_km: f64,
}

/// The dose of a point for a growth from 0 to 1.
fn dose_of(growth: f64) -> f64 {
    -(1.0 - growth).ln()
}

impl PlateauStroke {
    /// Starts a stroke on a heightmap with `face_size` texels along one side
    /// of a face.
    pub fn new(spec: Plateau, face_size: usize) -> PlateauStroke {
        let spec = Plateau {
            height_m: spec.height_m.max(1.0),
            age_myr: spec.age_myr.max(0.0),
            world_km: spec.world_km.max(1.0),
            ..spec
        };
        PlateauStroke {
            spec,
            face_size,
            floor_m: None,
            warp: 0.0,
            grid: None,
            threads: std::thread::available_parallelism().map_or(1, |t| t.get()),
        }
    }

    /// The floor of the stroke in meters. The first step sets it.
    pub fn floor_m(&self) -> Option<f64> {
        self.floor_m
    }

    fn reach(&self) -> Reach {
        let world = self.spec.world_km;
        let top_km = plateau_top_m(self.spec.height_m, self.spec.age_myr) / 1000.0;
        let ramp_km = (RAMP * top_km).min(RAMP_WARP * self.warp * world);
        Reach {
            top_km,
            far_km: (SCARP * top_km + 3.0 * ramp_km).min(FAR_MOST * world),
            foot_km: EDGE_REACH * self.warp * world + FAULT_SHIFT * SCARP * top_km,
        }
    }

    /// The size of a fault cell in kilometers.
    fn fault_km(&self) -> f64 {
        let world = self.spec.world_km;
        // A cell is at least a number of texels, even on a coarse map.
        (CELL_PART * self.warp * world)
            .min(CELL_MAX_KM)
            .max(CELL_TEXELS * FRAC_PI_2 / self.face_size as f64 * world)
    }

    /// The farthest that a fault cell reaches from its center, in radians.
    fn fault_reach(&self) -> f64 {
        1.5 * CELL_STRETCH * self.fault_km() / self.spec.world_km
    }

    /// The grid of the stroke. `GRID_CELLS` cells cover the reach of one
    /// place, and a cell is at least a texel.
    fn new_grid(&self) -> Grid {
        let world = self.spec.world_km;
        let reach = self.reach();
        let half = (1.0 + WARP_REACH) * self.warp
            + self.fault_reach()
            + (2.0 * reach.far_km + reach.foot_km) / world;
        let cells = (FRAC_PI_2 * GRID_CELLS / (2.0 * half)).ceil() as usize;
        let cells = cells.min(self.face_size).max(4 * TILE);
        // The coordinates of two nodes that mirror each other are equal but
        // for the sign, and those of the face edge are 1, so the two faces of
        // an edge give its nodes the same bits.
        let halo = HALO as i64;
        let flats = (-halo..=cells as i64 + halo)
            .map(|i| {
                let k = 2 * i - cells as i64;
                if k.unsigned_abs() as usize == cells {
                    k.signum() as f64
                } else {
                    unwarp(k as f64 / cells as f64)
                }
            })
            .collect();
        Grid {
            cells,
            cell_km: FRAC_PI_2 / cells as f64 * world,
            fault_km: self.fault_km(),
            axis: fault_axis(self.spec.seed),
            flats,
            index: HashMap::new(),
            tiles: Vec::new(),
            site_index: HashMap::new(),
            sites: Vec::new(),
        }
    }

    /// Grows the plateau under the pen places since the last step, for
    /// `seconds` in all. The places share the time. `map` holds the ground
    /// from before the stroke. Returns the plans of the texels that change.
    pub fn step(&mut self, map: &Heightmap, places: &[PenPlace], seconds: f64) -> Vec<PlateauPlan> {
        assert_eq!(map.face_size(), self.face_size, "the face size");
        let Some(first) = places.first() else {
            return Vec::new();
        };
        let texel = FRAC_PI_2 / self.face_size as f64;
        if self.floor_m.is_none() {
            let radius = first.radius.max(2.0 * texel);
            self.floor_m = Some(plateau_floor(
                map,
                normalize(first.center),
                FLOOR_REACH * radius,
            ));
            self.warp = radius;
        }
        let rate = PLATEAU_RATE * seconds.max(0.0) / places.len() as f64;
        // Each place, with the dose at its center in the place of the flow.
        let places: Vec<PenPlace> = places
            .iter()
            .map(|p| PenPlace {
                center: normalize(p.center),
                radius: p.radius.max(2.0 * texel),
                hardness: p.hardness.clamp(0.0, 0.999),
                flow: rate * p.flow.clamp(0.0, 1.0),
                joined: false,
            })
            .filter(|p| p.flow > 0.0)
            .collect();
        if places.is_empty() {
            return Vec::new();
        }
        let mut grid = self.grid.take().unwrap_or_else(|| self.new_grid());
        let changed = self.grow(&mut grid, &places);
        let plans = self.plans(&grid, map.elevation(), &changed);
        self.grid = Some(grid);
        plans
    }

    /// Adds the dose of the places to the grid, and finds the new distances.
    /// Returns the rectangle of the changed nodes of each tile that has some,
    /// as the first and the last node along each side.
    fn grow(&self, grid: &mut Grid, places: &[PenPlace]) -> Vec<(usize, [usize; 4])> {
        let threads = self.threads;
        let world = self.spec.world_km;
        let reach = self.reach();
        let cell = grid.cell_km / world;
        // Each node of a fault cell that the places reach is in one of the
        // tiles, so a fault cell gets its full dose from its first step on.
        let margin = WARP_REACH * self.warp + self.fault_reach() + 2.0 * cell;
        let circles = places.iter().map(|p| (p.center, p.radius + margin));
        let tiles = self.tiles_near(grid, circles);

        let doses = par_map(threads, &tiles, |&t| {
            let tile = &grid.tiles[t];
            let near: Vec<&PenPlace> = places
                .iter()
                .filter(|p| {
                    let far = p.radius + tile.radius + WARP_REACH * self.warp;
                    chord_angle(p.center, tile.center) < far
                })
                .collect();
            let add = |(&d, &q): (&f64, &V3)| d + dose_at(&near, q);
            (!near.is_empty()).then(|| tile.dose.iter().zip(&tile.warped).map(add).collect())
        });
        for (&t, dose) in tiles.iter().zip(doses) {
            if let Some(dose) = dose {
                grid.tiles[t].dose = dose;
            }
        }
        let mut sites: Vec<u32> = tiles
            .iter()
            .flat_map(|&t| grid.tiles[t].own_sites.iter().copied())
            .collect();
        sites.sort_unstable();
        sites.dedup();
        let all: Vec<&PenPlace> = places.iter().collect();
        let blocks: Vec<&[u32]> = sites.chunks(256).collect();
        let doses = par_map(threads, &blocks, |block| {
            let dose = |&s: &u32| dose_at(&all, grid.sites[s as usize].warped);
            block.iter().map(dose).collect::<Vec<_>>()
        });
        for (&s, dose) in sites.iter().zip(doses.into_iter().flatten()) {
            grid.sites[s as usize].dose += dose;
        }

        let (grown, cell_grown) = (dose_of(GROWN), dose_of(CELL_GROWN));
        let insides = par_map(threads, &tiles, |&t| {
            let tile = &grid.tiles[t];
            let inside: Vec<bool> = (tile.dose.iter().zip(&tile.sites))
                .map(|(&dose, &s)| dose > grown && grid.sites[s as usize].dose > cell_grown)
                .collect();
            (inside != tile.inside).then_some(inside)
        });
        let mut grew = Vec::new();
        for (&t, inside) in tiles.iter().zip(insides) {
            if let Some(inside) = inside {
                grid.tiles[t].inside = inside;
                grew.push(t);
            }
        }
        if grew.is_empty() {
            return Vec::new();
        }

        // The edge points of a tile use the first nodes of the next tiles.
        let mut edged = grew.clone();
        for &t in &grew {
            let (face, tx, ty) = grid.tiles[t].key;
            let before = [
                tx.checked_sub(1).map(|tx| (face, tx, ty)),
                ty.checked_sub(1).map(|ty| (face, tx, ty)),
            ];
            edged.extend((before.iter().flatten()).filter_map(|key| grid.index.get(key).copied()));
        }
        edged.sort_unstable();
        edged.dedup();
        let edges = par_map(threads, &edged, |&t| grid.edges(t));
        for (&t, edges) in edged.iter().zip(edges) {
            grid.tiles[t].edges = edges;
        }

        // The tiles with a node whose distance can change, and the nodes that
        // the blur reads around them.
        let far = reach.far_km / world;
        let around = far + (2 * HALO + 1) as f64 * std::f64::consts::SQRT_2 * cell;
        let circles: Vec<(V3, f64)> = grew
            .iter()
            .map(|&t| (grid.tiles[t].center, grid.tiles[t].radius + around))
            .collect();
        let tiles = self.tiles_near(grid, circles.into_iter());
        let with_edges: Vec<usize> = (0..grid.tiles.len())
            .filter(|&t| !grid.tiles[t].edges.is_empty())
            .collect();
        let raws = par_map(threads, &tiles, |&t| {
            grid.raw(t, &with_edges, reach.far_km, world)
        });
        for (&t, raw) in tiles.iter().zip(raws) {
            grid.tiles[t].raw = raw;
        }
        let far_km = reach.far_km as f32;
        let mut distances = par_map(threads, &tiles, |&t| grid.blurred(t, far_km));
        // The two faces of an edge take one value at each node of the edge.
        let slots: HashMap<usize, usize> = tiles.iter().enumerate().map(|(k, &t)| (t, k)).collect();
        for k in 0..tiles.len() {
            let tile = &grid.tiles[tiles[k]];
            for (at, other, other_at) in grid.shared(tile) {
                distances[k][at] = match slots.get(&other) {
                    Some(&slot) => distances[slot][other_at],
                    None => grid.tiles[other].distance[other_at],
                };
            }
        }

        // A node below `lowest` has no cell with a part of the plateau.
        let lowest = (-reach.foot_km - 3.0 * grid.cell_km) as f32;
        let mut changed = Vec::new();
        for (&t, distance) in tiles.iter().zip(distances) {
            let tile = &mut grid.tiles[t];
            let (_, tx, ty) = tile.key;
            let mut nodes: Option<[usize; 4]> = None;
            for (k, (&new, &old)) in distance.iter().zip(&tile.distance).enumerate() {
                if new != old && new > lowest {
                    let (i, j) = (tx * TILE + k % tile.w, ty * TILE + k / tile.w);
                    let [x0, y0, x1, y1] = nodes.unwrap_or([i, j, i, j]);
                    nodes = Some([x0.min(i), y0.min(j), x1.max(i), y1.max(j)]);
                }
            }
            tile.distance = distance;
            changed.extend(nodes.map(|nodes| (tile.key.0, nodes)));
        }
        changed
    }

    /// The tiles that touch the circles, in the order of their keys. Makes
    /// the tiles that the grid does not have.
    fn tiles_near(&self, grid: &mut Grid, circles: impl Iterator<Item = (V3, f64)>) -> Vec<usize> {
        let mut keys = BTreeSet::new();
        for (center, radius) in circles {
            for face in 0..FACES {
                let Some(r) = brush_rect(grid.cells, face, center, radius) else {
                    continue;
                };
                for ty in r.y0 / TILE..=r.y1 / TILE {
                    keys.extend((r.x0 / TILE..=r.x1 / TILE).map(|tx| (face, tx, ty)));
                }
            }
        }
        let missing: Vec<TileKey> = (keys.iter().copied())
            .filter(|key| !grid.index.contains_key(key))
            .collect();
        let new = par_map(self.threads, &missing, |&key| self.new_tile(grid, key));
        for (key, new) in missing.into_iter().zip(new) {
            let NewTile { mut tile, sites } = new;
            for (site, warped) in sites {
                let next = grid.sites.len() as u32;
                let index = *grid.site_index.entry(site).or_insert(next);
                if index == next {
                    grid.sites.push(Site { warped, dose: 0.0 });
                }
                tile.sites.push(index);
            }
            tile.own_sites = tile.sites.clone();
            tile.own_sites.sort_unstable();
            tile.own_sites.dedup();
            grid.index.insert(key, grid.tiles.len());
            grid.tiles.push(tile);
        }
        keys.iter().map(|key| grid.index[key]).collect()
    }

    /// A tile with no dose.
    fn new_tile(&self, grid: &Grid, key: TileKey) -> NewTile {
        let (face, tx, ty) = key;
        let w = (grid.cells + 1 - tx * TILE).min(TILE);
        let h = (grid.cells + 1 - ty * TILE).min(TILE);
        let node = |i: usize, j: usize| grid.dir(face, i as i64, j as i64);
        let dirs: Vec<V3> = (0..w * h)
            .map(|k| node(tx * TILE + k % w, ty * TILE + k / w))
            .collect();
        let center = normalize(dirs.iter().fold([0.0; 3], |sum, &p| add(sum, p)));
        let radius = (dirs.iter())
            .map(|&p| chord_angle(p, center))
            .fold(0.0, f64::max);
        let (world, axis) = (self.spec.world_km, grid.axis);
        let sites = dirs
            .iter()
            .map(|&p| {
                let q = scale(p, world / grid.fault_km);
                let q = add(q, scale(axis, -dot(q, axis) * (1.0 - 1.0 / CELL_STRETCH)));
                let (site, place) = nearest_site(q, self.spec.seed ^ SALT_CELL);
                let at = add(place, scale(axis, dot(place, axis) * (CELL_STRETCH - 1.0)));
                (site, self.warped(normalize(at), grid.cell_km))
            })
            .collect();
        let far = -self.reach().far_km as f32;
        NewTile {
            tile: Tile {
                key,
                w,
                h,
                center,
                radius,
                warped: dirs.iter().map(|&p| self.warped(p, grid.cell_km)).collect(),
                dirs,
                sites: Vec::with_capacity(w * h),
                own_sites: Vec::new(),
                dose: vec![0.0; w * h],
                inside: vec![false; w * h],
                edges: Vec::new(),
                raw: vec![far; w * h],
                distance: vec![far; w * h],
            },
            sites,
        }
    }

    /// The point after the warp of the growth.
    fn warped(&self, p: V3, cell_km: f64) -> V3 {
        let world = self.spec.world_km;
        let seed = self.spec.seed;
        let mut wavelength = 2.0 * self.warp * world;
        // The grid does not show the octaves that are shorter than its cells.
        let last = (WARP_TEXELS * FRAC_PI_2 / self.face_size as f64 * world).max(cell_km);
        let mut q = p;
        let mut k = 0;
        while wavelength >= last && k < 16 {
            let n = noise3(scale(p, world / wavelength), seed ^ (SALT_WARP + k));
            q = add(q, scale(n, WARP * wavelength / world));
            wavelength *= 0.5;
            k += 1;
        }
        normalize(q)
    }

    /// The plans of the texels around the changed nodes.
    fn plans(
        &self,
        grid: &Grid,
        elevation: Elevation,
        changed: &[(usize, [usize; 4])],
    ) -> Vec<PlateauPlan> {
        let n = self.face_size;
        let per_cell = n as f64 / grid.cells as f64;
        let mut draws = Vec::new();
        for face in 0..FACES {
            // A node changes the texels of the cells around it.
            let rects: Vec<TexelRect> = (changed.iter().filter(|c| c.0 == face))
                .map(|&(_, [i0, j0, i1, j1])| {
                    let low = |i: usize| (i.saturating_sub(1) as f64 * per_cell).floor() as usize;
                    let high = |i: usize| (((i + 1) as f64 * per_cell).ceil() as usize).min(n);
                    TexelRect {
                        x0: low(i0),
                        y0: low(j0),
                        x1: high(i1),
                        y1: high(j1),
                    }
                })
                .collect();
            split(&rects, &|r| grid.nodes_of(n, r), &mut |r| {
                draws.push((face, r))
            });
        }
        par_map(self.threads, &draws, |&(face, rect)| {
            self.plan(grid, elevation, face, rect)
        })
    }

    /// The plan of one rectangle.
    fn plan(&self, grid: &Grid, elevation: Elevation, face: usize, rect: TexelRect) -> PlateauPlan {
        let n = self.face_size;
        let world = self.spec.world_km;
        let reach = self.reach();
        let top_m = reach.top_km * 1000.0;
        let floor_m = self.floor_m.unwrap_or(0.0);
        let seed = self.spec.seed;
        let step = grid.cells as f64 / n as f64;
        let ([i0, j0], [w, h]) = grid.nodes_of(n, rect);
        let mut floats = vec![0.0f32; PLATEAU_HEADER];
        floats[FLOOR_LEVEL] = ((floor_m - elevation.min) / elevation.meters_per_level()) as f32;
        floats[TOP_LEVEL] = (top_m / elevation.meters_per_level()) as f32;
        floats[TOP_M] = top_m as f32;
        floats[WORLD_KM] = world as f32;
        floats[SEED_LOW] = (seed & 0xffff) as f32;
        floats[SEED_HIGH] = (seed >> 16) as f32;
        floats[WARP_KM] = (self.warp * world) as f32;
        floats[TEXEL_KM] = (FRAC_PI_2 / n as f64 * world) as f32;
        floats[NODES_X] = w as f32;
        floats[NODES_Y] = h as f32;
        floats[FIRST_X] = rect.x0 as f32;
        floats[FIRST_Y] = rect.y0 as f32;
        floats[CELL_X] = ((rect.x0 as f64 + 0.5) * step - i0 as f64) as f32;
        floats[CELL_Y] = ((rect.y0 as f64 + 0.5) * step - j0 as f64) as f32;
        floats[CELL_STEP] = step as f32;
        let far = -reach.far_km as f32;
        for j in j0..j0 + h {
            floats.extend((i0..i0 + w).map(|i| grid.distance(face, i, j, far)));
        }
        let mut rects = [None; FACES];
        rects[face] = Some(rect);
        PlateauPlan {
            limits: self.spec.limits,
            face_size: n,
            rects,
            elevation,
            floats,
        }
    }
}

/// The dose of the places at a unit direction.
fn dose_at(places: &[&PenPlace], q: V3) -> f64 {
    let mut sum = 0.0;
    for p in places {
        let k = chord_angle(q, p.center) / p.radius;
        if k < 1.0 {
            sum += p.flow * (1.0 - smoothstep(p.hardness, 1.0, k));
        }
    }
    sum
}

/// Gives `draw` rectangles that cover the rectangles of `rects`, each with at
/// most `PLATEAU_DRAW_TEXELS` texels and `PLATEAU_NODES` nodes. `nodes` gives
/// the nodes of a rectangle.
fn split(
    rects: &[TexelRect],
    nodes: &impl Fn(TexelRect) -> ([usize; 2], [usize; 2]),
    draw: &mut impl FnMut(TexelRect),
) {
    let Some(all) = rects.iter().copied().reduce(|a, b| a.union(b)) else {
        return;
    };
    let (w, h) = (all.x1 - all.x0, all.y1 - all.y0);
    let [i, j] = nodes(all).1;
    if w * h <= PLATEAU_DRAW_TEXELS && i * j <= PLATEAU_NODES {
        draw(all);
        return;
    }
    let (mut low, mut high) = (all, all);
    if w >= h {
        low.x1 = all.x0 + w / 2;
        high.x0 = low.x1;
    } else {
        low.y1 = all.y0 + h / 2;
        high.y0 = low.y1;
    }
    for half in [low, high] {
        let parts: Vec<TexelRect> = rects
            .iter()
            .map(|r| TexelRect {
                x0: r.x0.max(half.x0),
                y0: r.y0.max(half.y0),
                x1: r.x1.min(half.x1),
                y1: r.y1.min(half.y1),
            })
            .filter(|r| r.x0 < r.x1 && r.y0 < r.y1)
            .collect();
        split(&parts, nodes, draw);
    }
}

impl Grid {
    /// The unit direction of a node. A node can be `HALO` nodes past the face
    /// edge.
    fn dir(&self, face: usize, i: i64, j: i64) -> V3 {
        let flat = |i: i64| self.flats[(i + HALO as i64) as usize];
        face_dir(face, flat(i), flat(j))
    }

    /// The tile of a node, and its place in the tile.
    fn place(&self, face: usize, i: usize, j: usize) -> Option<(usize, usize)> {
        let t = *self.index.get(&(face, i / TILE, j / TILE))?;
        Some((t, j % TILE * self.tiles[t].w + i % TILE))
    }

    /// The node nearest to a unit direction. At an edge between faces, it is
    /// on the first face of the edge.
    fn nearest(&self, p: V3) -> (usize, usize, usize) {
        let (face, a, b) = face_of(p);
        let index = |a: f64| {
            let i = ((warp(a) + 1.0) * 0.5 * self.cells as f64).round();
            (i.max(0.0) as usize).min(self.cells)
        };
        (face, index(a), index(b))
    }

    /// The nodes around the texels of a rectangle on a map with `n` texels
    /// along one side of a face: the first node and the number of nodes along
    /// each side.
    fn nodes_of(&self, n: usize, rect: TexelRect) -> ([usize; 2], [usize; 2]) {
        let step = self.cells as f64 / n as f64;
        let cell = |x: usize| (((x as f64 + 0.5) * step) as usize).min(self.cells - 1);
        let (i0, j0) = (cell(rect.x0), cell(rect.y0));
        let (i1, j1) = (cell(rect.x1 - 1), cell(rect.y1 - 1));
        ([i0, j0], [i1 - i0 + 2, j1 - j0 + 2])
    }

    /// The distance of a node, or `far` in a tile that the grid does not have.
    fn distance(&self, face: usize, i: usize, j: usize, far: f32) -> f32 {
        self.place(face, i, j)
            .map_or(far, |(t, at)| self.tiles[t].distance[at])
    }

    /// The points between a node in the plateau and a node outside it, for
    /// each node of a tile and the next node of its row and of its column.
    fn edges(&self, t: usize) -> Vec<V3> {
        let tile = &self.tiles[t];
        let (face, tx, ty) = tile.key;
        let mut edges = Vec::new();
        for (k, &inside) in tile.inside.iter().enumerate() {
            let (i, j) = (tx * TILE + k % tile.w, ty * TILE + k / tile.w);
            for (i, j) in [(i + 1, j), (i, j + 1)] {
                if i > self.cells || j > self.cells {
                    continue;
                }
                let next = self.place(face, i, j);
                if next.is_some_and(|(t, at)| self.tiles[t].inside[at]) != inside {
                    let to = self.dir(face, i as i64, j as i64);
                    edges.push(normalize(add(tile.dirs[k], to)));
                }
            }
        }
        edges
    }

    /// The signed distances of the nodes of a tile to the edge, from the edge
    /// points of the tiles `with_edges`.
    fn raw(&self, t: usize, with_edges: &[usize], far_km: f64, world: f64) -> Vec<f32> {
        let tile = &self.tiles[t];
        let far = far_km / world;
        // Each edge point that can be the nearest one of a node.
        let mut near: Vec<(f64, V3)> = Vec::new();
        for &e in with_edges {
            let from = &self.tiles[e];
            // The edge points are between nodes, so they can be a cell past
            // the circle of their tile.
            let most = tile.radius + from.radius + far + 2.0 * self.cell_km / world;
            if chord_angle(tile.center, from.center) < most {
                near.extend((from.edges.iter()).map(|&p| (chord_angle(p, tile.center), p)));
            }
        }
        let nearest = near.iter().map(|e| e.0).fold(f64::MAX, f64::min);
        let most = nearest + 2.0 * tile.radius + 1e-9;
        near.retain(|e| e.0 <= most);
        (tile.dirs.iter().zip(&tile.inside))
            .map(|(&p, &inside)| {
                let mut best = f64::MAX;
                for (_, e) in &near {
                    let d = [p[0] - e[0], p[1] - e[1], p[2] - e[2]];
                    best = best.min(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
                }
                let km = 2.0 * (0.5 * best.sqrt()).min(1.0).asin() * world;
                let km = km.min(far_km) as f32;
                if inside { km } else { -km }
            })
            .collect()
    }

    /// The distances of the nodes of a tile after the blur. Past the face
    /// edge, the blur takes the nearest nodes of the next face.
    fn blurred(&self, t: usize, far_km: f32) -> Vec<f32> {
        let tile = &self.tiles[t];
        let (face, tx, ty) = tile.key;
        let (mut w, mut h) = (tile.w + 2 * HALO, tile.h + 2 * HALO);
        let mut d = Vec::with_capacity(w * h);
        let cells = self.cells as i64;
        for y in 0..h {
            for x in 0..w {
                let i = (tx * TILE + x) as i64 - HALO as i64;
                let j = (ty * TILE + y) as i64 - HALO as i64;
                let (face, i, j) = if (0..=cells).contains(&i) && (0..=cells).contains(&j) {
                    (face, i as usize, j as usize)
                } else {
                    self.nearest(self.dir(face, i, j))
                };
                let place = self.place(face, i, j);
                d.push(place.map_or(-far_km, |(t, at)| self.tiles[t].raw[at]));
            }
        }
        for _ in 0..BLURS {
            let (nw, nh) = (w - 2, h - 2);
            let mut out = Vec::with_capacity(nw * nh);
            for y in 0..nh {
                for x in 0..nw {
                    let sum: f32 = (0..3)
                        .map(|k| d[(y + k) * w + x..][..3].iter().sum::<f32>())
                        .sum();
                    out.push(sum / 9.0);
                }
            }
            (d, w, h) = (out, nw, nh);
        }
        d
    }

    /// The nodes of a tile whose value comes from another face: the place in
    /// the tile, and the other tile and the place in it.
    fn shared(&self, tile: &Tile) -> Vec<(usize, usize, usize)> {
        let (face, tx, ty) = tile.key;
        let on_edge = |i: usize| i == 0 || i == self.cells;
        (0..tile.w * tile.h)
            .filter(|k| on_edge(tx * TILE + k % tile.w) || on_edge(ty * TILE + k / tile.w))
            .filter_map(|k| {
                let (first, i, j) = self.nearest(tile.dirs[k]);
                let (t, at) = self.place(first, i, j).filter(|_| first != face)?;
                Some((k, t, at))
            })
            .collect()
    }
}

/// The nearest point of a seeded Voronoi field to a point, as the cell of
/// the lattice that holds it and its place.
fn nearest_site(q: V3, seed: u32) -> ([u32; 3], V3) {
    let (cell, _) = cell_of(q);
    let mut best = (f64::MAX, cell, q);
    for k in 0..27u32 {
        let c: [u32; 3] = std::array::from_fn(|i| {
            cell[i]
                .wrapping_add((k / 3u32.pow(i as u32)) % 3)
                .wrapping_sub(1)
        });
        let (point, _) = cell_point(c, seed);
        let at: V3 = std::array::from_fn(|i| f64::from(c[i] as i32) + point[i]);
        let to = add(q, scale(at, -1.0));
        let d = dot(to, to);
        if d < best.0 {
            best = (d, c, at);
        }
    }
    (best.1, best.2)
}

/// The floor under a window with a radius in radians around a unit
/// direction, in meters: a low percentile of the ground, so a plateau in
/// the window does not raise it.
pub fn plateau_floor(map: &Heightmap, center: V3, radius: f64) -> f64 {
    let step = FRAC_PI_2 / map.face_size() as f64;
    let spacing = (2.0 * step).max(radius / 32.0);
    let half = (radius / spacing).ceil().min(32.0) as i64;
    let (east, north) = tangent_frame(center);
    let elevation = map.elevation();
    let mut depths = Vec::new();
    for j in -half..=half {
        for i in -half..=half {
            let (dx, dy) = (i as f64 * spacing, j as f64 * spacing);
            if dx * dx + dy * dy > radius * radius {
                continue;
            }
            let p = normalize(add(center, add(scale(east, dx), scale(north, dy))));
            depths.push(elevation.min + map.level_at(p) * elevation.meters_per_level());
        }
    }
    depths.sort_by(f64::total_cmp);
    depths[((depths.len() - 1) as f64 * FLOOR_PERCENTILE).round() as usize]
}

fn tangent_frame(center: V3) -> (V3, V3) {
    let east = crate::math::cross([0.0, 0.0, 1.0], center);
    let east = if dot(east, east) < 1e-18 {
        [1.0, 0.0, 0.0]
    } else {
        normalize(east)
    };
    (east, crate::math::cross(center, east))
}

/// The axis along which the fault cells of a world are long.
fn fault_axis(seed: u32) -> V3 {
    let h = |k: u32| 2.0 * unit(hash(k, 0, 0, seed ^ SALT_AXIS)) - 1.0;
    let a = [h(1), h(2), h(3)];
    if length(a) < 1e-3 {
        [0.0, 0.0, 1.0]
    } else {
        normalize(a)
    }
}

/// The angle between two unit vectors.
fn chord_angle(a: V3, b: V3) -> f64 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    2.0 * (0.5 * length(d)).min(1.0).asin()
}

/// The cell of a lattice with a cell size of 1 at a point, and the place of
/// the point in it.
fn cell_of(q: V3) -> ([u32; 3], V3) {
    let c = q.map(f64::floor);
    (
        c.map(|c| c as i32 as u32),
        [q[0] - c[0], q[1] - c[1], q[2] - c[2]],
    )
}

/// The point of a cell of a seeded lattice, inside the middle half of the
/// cell, and three numbers from 0 to 1 for its other parts.
fn cell_point(cell: [u32; 3], seed: u32) -> (V3, [f64; 3]) {
    let h = |k: u32| unit(hash(cell[0], cell[1], cell[2], seed.wrapping_add(k)));
    let point = [0.25 + 0.5 * h(0), 0.25 + 0.5 * h(1), 0.25 + 0.5 * h(2)];
    (point, [h(3), h(4), h(5)])
}

impl PlateauPlan {
    /// The plan as 32-bit numbers: a header and the nodes.
    pub fn floats(&self) -> &[f32] {
        &self.floats
    }

    /// Whether the plan changes nothing.
    pub fn is_empty(&self) -> bool {
        self.rects.iter().all(Option::is_none)
    }

    fn get(&self, slot: usize) -> f64 {
        f64::from(self.floats[slot])
    }

    fn seed(&self) -> u32 {
        self.get(SEED_LOW) as u32 | ((self.get(SEED_HIGH) as u32) << 16)
    }

    /// The level of texel (`x`, `y`) of the rectangle, at unit direction `p`,
    /// with level `start` from before the stroke.
    pub fn level(&self, start: u16, x: usize, y: usize, p: V3) -> u16 {
        let f = self.part(x, y, p);
        if f <= 0.0 {
            return start;
        }
        // The profile rises from the floor, or from the ground where it is
        // below the floor, to the top. A texel takes the profile where it is
        // higher, so a stroke that comes again raises nothing.
        let start = f64::from(start);
        let base = start.min(self.get(FLOOR_LEVEL));
        let new = (base + f * (self.target(p) - base))
            .max(start)
            .round()
            .clamp(0.0, 65535.0);
        self.limits.apply(start, new) as u16
    }

    /// The signed distance to the edge at a texel in kilometers, between the
    /// 4 nodes around it.
    fn distance_at(&self, x: usize, y: usize) -> f64 {
        let (w, h) = (self.get(NODES_X) as usize, self.get(NODES_Y) as usize);
        let step = self.get(CELL_STEP);
        let x = self.get(CELL_X) + (x as f64 - self.get(FIRST_X)) * step;
        let y = self.get(CELL_Y) + (y as f64 - self.get(FIRST_Y)) * step;
        let (i, j) = ((x as usize).min(w - 2), (y as usize).min(h - 2));
        let (tx, ty) = (x - i as f64, y - j as f64);
        let at = |i: usize, j: usize| f64::from(self.floats[PLATEAU_HEADER + j * w + i]);
        let low = at(i, j) + (at(i + 1, j) - at(i, j)) * tx;
        let high = at(i, j + 1) + (at(i + 1, j + 1) - at(i, j + 1)) * tx;
        low + (high - low) * ty
    }

    /// The part of the height of the plateau at a texel, from 0 at the foot
    /// to 1 on the top.
    fn part(&self, x: usize, y: usize, p: V3) -> f64 {
        let world = self.get(WORLD_KM);
        let d = self.distance_at(x, y) + self.edge_noise(p);
        let top_km = self.get(TOP_M) / 1000.0;
        let u = d / (SCARP * top_km);
        if u <= -FAULT_SHIFT {
            return 0.0;
        }
        let n = noise3(scale(p, world / FAULT_KM), self.seed() ^ SALT_FAULT);
        let mut foot = 0.0;
        // The faults move together, and a small part of each move is its
        // own, so two faults never meet.
        for (k, (h, a, b)) in FAULTS.into_iter().enumerate() {
            let shift = FAULT_SHIFT * (0.8 * n[0] + 0.2 * n[k]);
            foot += h * smoothstep(a + shift, b + shift, u);
        }
        let ramp = (RAMP * top_km).min(RAMP_WARP * self.get(WARP_KM));
        let rise = 1.0 - (-d.max(0.0) / ramp).exp();
        FOOT * foot + (1.0 - FOOT) * rise * smoothstep(0.0, 1.0, u)
    }

    /// How far the fractal noise moves the edge out at a texel, in
    /// kilometers.
    fn edge_noise(&self, p: V3) -> f64 {
        let world = self.get(WORLD_KM);
        let last = WARP_TEXELS * self.get(TEXEL_KM);
        let mut wavelength = EDGE_KM;
        let mut amplitude = EDGE_REACH * (1.0 - EDGE_GAIN) * self.get(WARP_KM);
        let mut sum = 0.0;
        let mut k = 0;
        while wavelength >= last && k < 12 {
            let n = noise3(scale(p, world / wavelength), self.seed() ^ (SALT_EDGE + k));
            sum += amplitude * n[0];
            wavelength *= 0.5;
            amplitude *= EDGE_GAIN;
            k += 1;
        }
        sum
    }

    /// The level of the top of the plateau at a texel, with its low relief,
    /// below the ceiling.
    fn target(&self, p: V3) -> f64 {
        let world = self.get(WORLD_KM);
        let elevation = self.elevation;
        let per_m = 1.0 / elevation.meters_per_level();
        let mut level = self.get(FLOOR_LEVEL) + self.get(TOP_LEVEL);
        for (k, (m, km)) in RELIEF.into_iter().enumerate() {
            let n = noise3(scale(p, world / km), self.seed() ^ (SALT_RELIEF + k as u32));
            level += per_m * m * n[0];
        }
        let ceiling = (CEILING_M - elevation.min) * per_m;
        smooth_min(level, ceiling, CEILING_ROUND_M * per_m)
    }
}

impl Heightmap {
    /// Grows the plateau of a plan on the ground from before the stroke.
    /// Call this in a stroke. Returns the number of texels that changed.
    pub fn plateau(&mut self, plan: &PlateauPlan) -> usize {
        assert_eq!(
            plan.face_size,
            self.face_size(),
            "the face size of the plan"
        );
        let mut changed = 0;
        for (face, rect) in plan.rects.into_iter().enumerate() {
            let Some(rect) = rect else { continue };
            for y in rect.y0..rect.y1 {
                for x in rect.x0..rect.x1 {
                    let p = self.texel_dir(face, x, y);
                    let new = plan.level(self.level_before(face, x, y), x, y, p);
                    if new != self.texel(face, x, y) {
                        self.set(face, x, y, new);
                        changed += 1;
                    }
                }
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::lonlat_to_dir;

    const N: usize = 1024;
    const FLOOR_M: f64 = -5000.0;
    const RADIUS: f64 = 0.08;
    /// The time of a pen place, in seconds.
    const SECONDS: f64 = 0.1;

    fn spec() -> Plateau {
        Plateau {
            height_m: 3000.0,
            age_myr: 0.0,
            world_km: 1000.0,
            seed: 7,
            limits: Limits::default(),
        }
    }

    fn flat() -> Heightmap {
        Heightmap::with_tile_size(N, 64, Elevation::default().level(FLOOR_M))
    }

    fn place(center: V3) -> PenPlace {
        PenPlace {
            center,
            radius: RADIUS,
            hardness: 0.5,
            flow: 0.7,
            joined: false,
        }
    }

    fn line(from: (f64, f64), to: (f64, f64), count: usize) -> Vec<PenPlace> {
        (0..count)
            .map(|i| {
                let t = i as f64 / (count - 1).max(1) as f64;
                let (lon, lat) = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
                place(lonlat_to_dir(lon, lat))
            })
            .collect()
    }

    /// Paints one stroke with a step for each `per_step` places. Returns the
    /// plans of each step.
    fn paint(
        map: &mut Heightmap,
        spec: Plateau,
        places: &[PenPlace],
        per_step: usize,
    ) -> Vec<Vec<PlateauPlan>> {
        let mut stroke = PlateauStroke::new(spec, map.face_size());
        let start = map.snapshot();
        map.begin_stroke();
        let plans: Vec<_> = places
            .chunks(per_step)
            .map(|places| stroke.step(&start, places, SECONDS * places.len() as f64))
            .collect();
        for plan in plans.iter().flatten() {
            map.plateau(plan);
        }
        map.end_stroke();
        plans
    }

    fn levels(map: &Heightmap) -> Vec<u16> {
        (0..FACES * N * N)
            .map(|k| map.get(k / (N * N), (k % N) as i64, (k / N % N) as i64))
            .collect()
    }

    fn highest(map: &Heightmap) -> f64 {
        let top = levels(map).into_iter().max().unwrap();
        Elevation::default().meters(top)
    }

    #[test]
    fn equal_strokes_give_equal_results_and_one_undo_puts_back_the_ground() {
        let places = line((8.0, 4.0), (12.0, 6.0), 20);
        let (mut a, mut b) = (flat(), flat());
        let before = levels(&a);
        paint(&mut a, spec(), &places, 3);
        paint(&mut b, spec(), &places, 3);
        assert!(levels(&a) == levels(&b));
        assert!(levels(&a) != before);
        assert!(a.undo());
        assert!(levels(&a) == before);
    }

    /// The stroke crosses the edge between two faces. The steps of 1 place
    /// update the grid 40 times, and the one step makes it new.
    #[test]
    fn the_sizes_of_the_steps_do_not_change_the_result() {
        let places = line((38.0, 2.0), (52.0, 8.0), 40);
        let mut maps = [1, 7, 40].map(|per_step| {
            let mut map = flat();
            paint(&mut map, spec(), &places, per_step);
            levels(&map)
        });
        let raised = (maps[0].iter())
            .filter(|&&l| l > Elevation::default().level(FLOOR_M))
            .count();
        assert!(raised > 5000, "{raised} texels");
        let last = maps[2].split_off(0);
        assert!(maps[0] == last);
        assert!(maps[1] == last);
    }

    #[test]
    fn the_plans_do_not_depend_on_the_number_of_threads() {
        let places = line((38.0, 2.0), (52.0, 8.0), 12);
        let plans = |threads: usize| {
            let mut stroke = PlateauStroke::new(spec(), N);
            stroke.threads = threads;
            let steps = places.chunks(3);
            let plans = steps.map(|places| stroke.step(&flat(), places, 0.3));
            plans.collect::<Vec<_>>()
        };
        let one = plans(1);
        assert!(one.iter().any(|plans| !plans.is_empty()));
        assert!(one == plans(3));
        assert!(one == plans(16));
    }

    #[test]
    fn a_longer_hold_and_more_flow_cover_more_ground() {
        let center = lonlat_to_dir(10.0, 5.0);
        let area = |steps: usize, flow: f64| {
            let mut map = flat();
            paint(
                &mut map,
                spec(),
                &vec![
                    PenPlace {
                        flow,
                        ..place(center)
                    };
                    steps
                ],
                1,
            );
            let floor = Elevation::default().level(FLOOR_M);
            levels(&map).into_iter().filter(|&l| l > floor).count()
        };
        assert!(area(40, 0.7) > area(8, 0.7));
        assert!(area(8, 1.0) > area(8, 0.5));
        assert_eq!(area(8, 0.0), 0);
    }

    #[test]
    fn no_plan_covers_more_than_the_limit() {
        let n = 8192;
        let map = Heightmap::new(n, Elevation::default().level(FLOOR_M));
        for (km, count) in [(750.0, 4), (20.0, 12)] {
            let mut stroke = PlateauStroke::new(
                Plateau {
                    world_km: 6371.0,
                    ..spec()
                },
                n,
            );
            let mut plans = 0;
            for i in 0..count {
                let radius: f64 = km / 6371.0;
                let lon = 0.12 * radius.to_degrees() * f64::from(i);
                let place = PenPlace {
                    radius,
                    ..place(lonlat_to_dir(lon, 0.0))
                };
                for plan in stroke.step(&map, &[place], 0.3) {
                    let texels: usize = (plan.rects.iter().flatten())
                        .map(|r| (r.x1 - r.x0) * (r.y1 - r.y0))
                        .sum();
                    assert!(texels > 0 && texels <= PLATEAU_DRAW_TEXELS, "{texels}");
                    assert!(plan.floats().len() <= PLATEAU_FLOATS);
                    plans += 1;
                }
            }
            assert!(plans > 0, "{km} km");
        }
    }

    #[test]
    fn the_plateau_lowers_no_texel_and_a_second_stroke_raises_nothing() {
        let mut map = flat();
        let before = levels(&map);
        let places = line((6.0, 5.0), (10.0, 5.0), 20);
        paint(&mut map, spec(), &places, 2);
        let once = levels(&map);
        assert!(once.iter().zip(&before).all(|(a, b)| a >= b));
        paint(&mut map, spec(), &places, 2);
        assert!(levels(&map) == once, "raised again");
    }

    #[test]
    fn the_height_raises_the_top_and_the_age_lowers_it() {
        let top = |height_m: f64, age_myr: f64| {
            let mut map = flat();
            let spec = Plateau {
                height_m,
                age_myr,
                ..spec()
            };
            paint(&mut map, spec, &line((6.0, 5.0), (12.0, 5.0), 30), 3);
            highest(&map)
        };
        assert!(top(3000.0, 0.0) > top(1500.0, 0.0));
        assert!(top(3000.0, 120.0) < top(3000.0, 0.0));
    }

    #[test]
    fn the_plateau_stays_below_sea_level() {
        let mut map = flat();
        let tall = Plateau {
            height_m: 8000.0,
            ..spec()
        };
        for _ in 0..3 {
            paint(&mut map, tall, &line((4.0, 5.0), (16.0, 5.0), 30), 3);
        }
        assert!(highest(&map) < 0.0, "a top at {} m", highest(&map));
    }

    /// The two faces of an edge have one distance at each node of the edge, so
    /// the plateau has no seam there.
    #[test]
    fn the_faces_of_an_edge_share_its_nodes() {
        let mut stroke = PlateauStroke::new(spec(), N);
        for places in line((38.0, 30.0), (52.0, 38.0), 20).chunks(4) {
            stroke.step(&flat(), places, 0.4);
        }
        let grid = stroke.grid.as_ref().unwrap();
        let mut shared = 0;
        for tile in &grid.tiles {
            for (at, t, other) in grid.shared(tile) {
                assert_eq!(tile.dirs[at], grid.tiles[t].dirs[other]);
                assert_eq!(tile.inside[at], grid.tiles[t].inside[other]);
                assert_eq!(tile.distance[at], grid.tiles[t].distance[other]);
                shared += usize::from(tile.inside[at]);
            }
        }
        assert!(shared > 10, "{shared} nodes");
    }
}
