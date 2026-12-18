//! The fill basins brush.
//!
//! The user paints an area. The brush fills each pit that is fully inside
//! the area up to its rim. A pit is a group of texels that a flood from the
//! ways out raises: the sea, and the edge of the texels around the area.
//! With drain on, the floor of a filled pit slopes down to the rim by one
//! level for each texel. With drain off, the floor is flat at the rim.

use crate::area::{AreaGrid, Plane};
use crate::cube::FACES;
use crate::flow::{self, NONE};
use crate::heightmap::{Heightmap, Limits, TexelRect};
use crate::math::V3;

/// The default of the drain switch.
pub const FILL_DRAIN: bool = true;
/// The room around the area on its grid, in texels.
const PAD: f64 = 4.0;
const MOST_NODES: usize = 3_000_000;
/// The most texels around an area. A larger area changes nothing.
const MOST_TEXELS: usize = 16 << 20;

/// The settings of a fill basins stroke.
#[derive(Clone, Debug, PartialEq)]
pub struct FillArea {
    /// The rings of the painted area, by the even-odd rule.
    pub rings: Vec<Vec<V3>>,
    /// A fixed place of the area, for example the first point of the paint.
    pub anchor: V3,
    /// Whether the floor of a filled pit slopes down to its rim.
    pub drain: bool,
    pub limits: Limits,
}

/// The texels of the rectangles of an area, across the face edges.
struct TexelGrid {
    face_size: usize,
    rects: [Option<TexelRect>; FACES],
    /// The index of the first texel of each rectangle.
    starts: [usize; FACES],
    len: usize,
}

impl TexelGrid {
    fn new(face_size: usize, rects: [Option<TexelRect>; FACES]) -> TexelGrid {
        let mut starts = [0; FACES];
        let mut len = 0;
        for (face, rect) in rects.iter().enumerate() {
            starts[face] = len;
            if let Some(r) = rect {
                len += (r.x1 - r.x0) * (r.y1 - r.y0);
            }
        }
        TexelGrid {
            face_size,
            rects,
            starts,
            len,
        }
    }

    fn index(&self, face: usize, x: usize, y: usize) -> Option<usize> {
        let r = self.rects[face]?;
        ((r.x0..r.x1).contains(&x) && (r.y0..r.y1).contains(&y))
            .then(|| self.starts[face] + (y - r.y0) * (r.x1 - r.x0) + x - r.x0)
    }

    fn texel(&self, i: usize) -> (usize, usize, usize) {
        let face = (0..FACES).rev().find(|&f| self.starts[f] <= i).unwrap();
        let r = self.rects[face].unwrap();
        let k = i - self.starts[face];
        let w = r.x1 - r.x0;
        (face, r.x0 + k % w, r.y0 + k / w)
    }

    /// The 8 neighbors of a texel. A neighbor outside the rectangles is
    /// `NONE`.
    fn neighbors(&self, i: usize) -> [u32; 8] {
        let m = self.face_size;
        let (face, x, y) = self.texel(i);
        flow::neighbors(m, (face * m + y) * m + x).map(|j| {
            let j = j as usize;
            let (face, x, y) = (j / (m * m), j % m, j / m % m);
            self.index(face, x, y).map_or(NONE, |k| k as u32)
        })
    }
}

/// The level of each texel after a flood from the ways out: the texels
/// below `sea` and the texels at the edge of the grid. With `raise`, each
/// texel that `raise` marks rises to one level above the texel that
/// floods it, so it has a lower neighbor. Each other texel gets the level
/// of the water on it.
fn flood(grid: &TexelGrid, levels: &[u16], sea: u16, raise: Option<&[bool]>) -> Vec<u16> {
    let mut out = levels.to_vec();
    let mut done = vec![false; levels.len()];
    // A queue with one stack for each level gives the lowest texel first.
    let mut queue: Vec<Vec<u32>> = vec![Vec::new(); 1 << 16];
    for (i, &level) in levels.iter().enumerate() {
        if level < sea || grid.neighbors(i).contains(&NONE) {
            done[i] = true;
            queue[usize::from(level)].push(i as u32);
        }
    }
    for water in 0..queue.len() {
        while let Some(i) = queue[water].pop() {
            let water = water as u16;
            for j in grid.neighbors(i as usize) {
                if j == NONE || done[j as usize] {
                    continue;
                }
                let j = j as usize;
                done[j] = true;
                let up = raise.is_some_and(|raise| raise[j]);
                let level = levels[j].max(if up { water.saturating_add(1) } else { water });
                out[j] = level;
                queue[usize::from(level)].push(j as u32);
            }
        }
    }
    out
}

/// The fill of a painted area, ready to lay.
#[derive(Clone, Debug)]
pub struct FillBasins {
    area: FillArea,
    grid: AreaGrid,
    rects: [Option<TexelRect>; FACES],
    /// The texels that fill, by their index in the rectangles in order,
    /// with their new levels.
    fills: Vec<(u32, u16)>,
}

impl FillBasins {
    /// Builds the fill of an area. `map` holds the ground from before the
    /// stroke.
    pub fn new(area: FillArea, map: &Heightmap) -> FillBasins {
        let texel = std::f64::consts::FRAC_PI_2 / map.face_size() as f64;
        let pad = PAD * texel;
        let grid = AreaGrid::new(
            Plane::new(area.anchor),
            &area.rings,
            pad,
            |[x0, y0, x1, y1]| {
                let mut cell = texel;
                while ((x1 - x0 + 2.0 * pad) / cell).ceil() * ((y1 - y0 + 2.0 * pad) / cell).ceil()
                    > MOST_NODES as f64
                {
                    cell *= 2.0;
                }
                cell
            },
        );
        let rects = grid.rects(map);
        let mut fill = FillBasins {
            area,
            grid,
            rects,
            fills: Vec::new(),
        };
        fill.fills = fill.fills_of(map);
        fill
    }

    /// The settings.
    pub fn area(&self) -> &FillArea {
        &self.area
    }

    fn fills_of(&self, map: &Heightmap) -> Vec<(u32, u16)> {
        let grid = TexelGrid::new(map.face_size(), self.rects);
        if grid.len == 0 || grid.len > MOST_TEXELS {
            return Vec::new();
        }
        let levels: Vec<u16> = (0..grid.len)
            .map(|i| {
                let (face, x, y) = grid.texel(i);
                map.get(face, x as i64, y as i64)
            })
            .collect();
        let sea = map.elevation().sea_level();
        let filled = flood(&grid, &levels, sea, None);

        // Each group of joined pit texels fills only if it is fully inside
        // the area and its rim is above sea level.
        let mut fills = vec![false; grid.len];
        let mut seen = vec![false; grid.len];
        let mut any = false;
        for start in 0..grid.len {
            if seen[start] || filled[start] <= levels[start] {
                continue;
            }
            seen[start] = true;
            let mut group = vec![start];
            let mut k = 0;
            while k < group.len() {
                for j in grid.neighbors(group[k]) {
                    let j = j as usize;
                    if j != NONE as usize && !seen[j] && filled[j] > levels[j] {
                        seen[j] = true;
                        group.push(j);
                    }
                }
                k += 1;
            }
            let inside = group.iter().all(|&i| {
                let (face, x, y) = grid.texel(i);
                self.grid
                    .sample_at(&self.grid.signed, map.texel_dir(face, x, y))
                    > 0.0
            });
            if inside && filled[start] > sea {
                any = true;
                for i in group {
                    fills[i] = true;
                }
            }
        }
        if !any {
            return Vec::new();
        }
        let target = if self.area.drain {
            flood(&grid, &levels, sea, Some(&fills))
        } else {
            filled
        };
        (0..grid.len)
            .filter(|&i| fills[i] && target[i] > levels[i])
            .map(|i| (i as u32, target[i]))
            .collect()
    }

    /// The rectangle of each face that holds the texels of the area.
    pub fn rects(&self, _map: &Heightmap) -> [Option<TexelRect>; FACES] {
        self.rects
    }
}

impl Heightmap {
    /// Lays a fill on `ground`, or on the ground from before the stroke if
    /// `ground` is `None`. Returns the rectangle of each face that holds the
    /// texels that changed.
    pub fn fill_basins(
        &mut self,
        fill: &FillBasins,
        ground: Option<&Heightmap>,
    ) -> [Option<TexelRect>; FACES] {
        let limits = fill.area.limits;
        let mut fills = fill.fills.iter().peekable();
        let mut index = 0u32;
        let mut touched: [Option<TexelRect>; FACES] = [None; FACES];
        for (face, rect) in fill.rects.iter().enumerate() {
            let Some(rect) = *rect else { continue };
            for y in rect.y0..rect.y1 {
                for x in rect.x0..rect.x1 {
                    let start = match ground {
                        Some(g) => g.get(face, x as i64, y as i64),
                        None => self.level_before(face, x, y),
                    };
                    let mut new = start;
                    if let Some(&&(i, level)) = fills.peek()
                        && i == index
                    {
                        fills.next();
                        let level = limits.apply(f64::from(start), f64::from(level.max(start)));
                        new = level as u16;
                    }
                    index += 1;
                    if new != self.get(face, x as i64, y as i64) {
                        self.set(face, x, y, new);
                        let t = TexelRect {
                            x0: x,
                            y0: y,
                            x1: x + 1,
                            y1: y + 1,
                        };
                        touched[face] = Some(match touched[face] {
                            Some(old) => TexelRect::union(old, t),
                            None => t,
                        });
                    }
                }
            }
        }
        touched
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{angle, lonlat_to_dir};

    const N: usize = 256;
    const PLAIN_M: f64 = 1000.0;

    /// A circle of `radius` degrees.
    fn ring(lon: f64, lat: f64, radius: f64) -> Vec<V3> {
        (0..64)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / 64.0;
                lonlat_to_dir(lon + radius * a.cos(), lat + radius * a.sin())
            })
            .collect()
    }

    fn area(lon: f64, lat: f64, drain: bool, limits: Limits) -> FillArea {
        let ring = ring(lon, lat, 10.0);
        FillArea {
            anchor: ring[0],
            rings: vec![ring],
            drain,
            limits,
        }
    }

    /// A bowl: its center, its radius in radians, and its depth in meters.
    type Bowl = (V3, f64, f64);

    fn bowl(lon: f64, lat: f64, radius: f64, depth_m: f64) -> Bowl {
        (lonlat_to_dir(lon, lat), radius.to_radians(), depth_m)
    }

    /// A plain at `plain_m` with bowls. The floor of each bowl is flat at
    /// its inner half.
    fn ground(plain_m: f64, bowls: &[Bowl]) -> Heightmap {
        let mut map = Heightmap::new(N, 0);
        let e = map.elevation();
        for face in 0..FACES {
            for y in 0..N {
                for x in 0..N {
                    let p = map.texel_dir(face, x, y);
                    let mut m = plain_m;
                    for &(c, r, depth) in bowls {
                        let t = angle(p, c) / r;
                        if t < 1.0 {
                            m -= depth * ((1.0 - t) * 2.0).min(1.0);
                        }
                    }
                    map.set(face, x, y, e.level(m));
                }
            }
        }
        map
    }

    fn lay(area: FillArea, before: &Heightmap) -> (FillBasins, Heightmap) {
        let mut map = before.snapshot();
        let f = FillBasins::new(area, &map);
        map.begin_stroke();
        map.fill_basins(&f, None);
        map.end_stroke();
        (f, map)
    }

    /// Each texel: its face, its place, and its levels before and after.
    fn texels(before: &Heightmap, after: &Heightmap) -> Vec<(usize, V3, u16, u16)> {
        let mut out = Vec::new();
        for face in 0..FACES {
            for y in 0..N {
                for x in 0..N {
                    let (i, j) = (x as i64, y as i64);
                    out.push((
                        face,
                        before.texel_dir(face, x, y),
                        before.get(face, i, j),
                        after.get(face, i, j),
                    ));
                }
            }
        }
        out
    }

    fn in_bowl(p: V3, b: Bowl) -> bool {
        angle(p, b.0) < b.1
    }

    #[test]
    fn a_pit_fully_inside_fills_and_no_texel_goes_down() {
        let pit = bowl(0.0, 0.0, 4.0, 500.0);
        let before = ground(PLAIN_M, &[pit]);
        for drain in [true, false] {
            let after = lay(area(0.0, 0.0, drain, Limits::default()), &before).1;
            let mut raised = 0;
            for (_, p, old, new) in texels(&before, &after) {
                assert!(new >= old);
                if in_bowl(p, pit) && old < before.elevation().level(PLAIN_M) {
                    assert!(new > old, "{drain}");
                    raised += 1;
                }
            }
            assert!(raised > 0);
        }
    }

    #[test]
    fn ground_outside_the_area_and_a_pit_across_the_edge_do_not_change() {
        let edge = bowl(10.0, 0.0, 3.0, 500.0);
        let before = ground(PLAIN_M, &[bowl(0.0, 0.0, 4.0, 500.0), edge]);
        let (f, after) = lay(area(0.0, 0.0, true, Limits::default()), &before);
        let mut changed = 0;
        for (_, p, old, new) in texels(&before, &after) {
            if f.grid.signed_at(p) <= 0.0 || in_bowl(p, edge) {
                assert_eq!(old, new);
            }
            changed += usize::from(old != new);
        }
        assert!(changed > 0);
    }

    #[test]
    fn a_pit_with_its_rim_at_or_below_sea_level_does_not_change() {
        for plain_m in [0.0, -200.0] {
            let before = ground(plain_m, &[bowl(0.0, 0.0, 4.0, 500.0)]);
            for drain in [true, false] {
                let (f, after) = lay(area(0.0, 0.0, drain, Limits::default()), &before);
                assert!(f.fills.is_empty());
                assert!(texels(&before, &after).iter().all(|t| t.2 == t.3));
            }
        }
    }

    #[test]
    fn with_drain_each_filled_texel_has_a_path_down_and_no_pit_remains() {
        let pits = [bowl(-3.0, 0.0, 3.0, 500.0), bowl(3.0, 1.0, 3.0, 300.0)];
        let before = ground(PLAIN_M, &pits);
        let (f, after) = lay(area(0.0, 0.0, true, Limits::default()), &before);
        let grid = TexelGrid::new(N, f.rects);
        let levels: Vec<u16> = (0..grid.len)
            .map(|i| {
                let (face, x, y) = grid.texel(i);
                after.get(face, x as i64, y as i64)
            })
            .collect();
        let old = |i: usize| {
            let (face, x, y) = grid.texel(i);
            before.get(face, x as i64, y as i64)
        };
        let sea = after.elevation().sea_level();
        let filled = flood(&grid, &levels, sea, None);
        let mut raised = 0;
        for i in 0..grid.len {
            assert_eq!(filled[i], levels[i], "{i}");
            if levels[i] != old(i) {
                raised += 1;
                let near = grid.neighbors(i);
                assert!(
                    near.iter()
                        .any(|&j| j != NONE && levels[j as usize] < levels[i]),
                    "{i}"
                );
            }
        }
        assert!(raised > 0);
    }

    #[test]
    fn without_drain_each_filled_texel_is_at_its_rim() {
        let before = ground(PLAIN_M, &[bowl(0.0, 0.0, 4.0, 500.0)]);
        let rim = before.elevation().level(PLAIN_M);
        let after = lay(area(0.0, 0.0, false, Limits::default()), &before).1;
        let mut raised = 0;
        for (_, _, old, new) in texels(&before, &after) {
            if old != new {
                assert_eq!(new, rim);
                raised += 1;
            }
        }
        assert!(raised > 0);
    }

    #[test]
    fn a_pit_across_a_face_edge_fills() {
        let pit = bowl(45.0, 5.0, 4.0, 500.0);
        let before = ground(PLAIN_M, &[pit]);
        let rim = before.elevation().level(PLAIN_M);
        let after = lay(area(45.0, 5.0, false, Limits::default()), &before).1;
        let mut faces = [false; FACES];
        for (face, p, old, new) in texels(&before, &after) {
            if in_bowl(p, pit) && old < rim {
                assert_eq!(new, rim);
                faces[face] = true;
            }
        }
        assert!(faces.iter().filter(|&&f| f).count() >= 2);
    }

    #[test]
    fn the_floor_and_the_ceiling_hold() {
        let before = ground(PLAIN_M, &[bowl(0.0, 0.0, 4.0, 500.0)]);
        let e = before.elevation();
        let limits = Limits {
            floor: e.level(PLAIN_M - 400.0),
            ceiling: e.level(PLAIN_M - 100.0),
        };
        for drain in [true, false] {
            let after = lay(area(0.0, 0.0, drain, limits), &before).1;
            let mut changed = 0;
            for (_, _, old, new) in texels(&before, &after) {
                if !limits.holds(f64::from(old)) {
                    assert_eq!(old, new);
                } else {
                    assert!(new <= limits.ceiling);
                }
                changed += usize::from(old != new);
            }
            assert!(changed > 0);
        }
    }

    #[test]
    fn equal_areas_give_equal_results() {
        let before = ground(PLAIN_M, &[bowl(0.0, 0.0, 4.0, 500.0)]);
        let all = |map: &Heightmap| texels(&before, map).iter().map(|t| t.3).collect::<Vec<_>>();
        let a = lay(area(0.0, 0.0, true, Limits::default()), &before).1;
        let b = lay(area(0.0, 0.0, true, Limits::default()), &before).1;
        assert!(all(&a) == all(&b));
        let c = lay(area(0.0, 0.0, false, Limits::default()), &before).1;
        assert!(all(&a) != all(&c));
    }
}
