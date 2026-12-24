//! The cells that a change of texels changes.

use vale_terrain::{TexelRect, face_dir, unwarp, warp};

use super::{Rect, cells};

/// A cell reads the texels from 4 before it to 3 after it.
const BEFORE: i64 = 3;
const AFTER: i64 = 4;
/// Near a cube corner, a cell also reads texels that turn around the corner.
const CORNER: i64 = 8;

/// Gives the cells of `level` that read texels of `rect` of a face, also the
/// cells of the faces next to it. `rect` is in texels of that level. The
/// rectangles can overlap.
pub(super) fn cells_of(
    face_size: u32,
    level: u32,
    face: usize,
    rect: TexelRect,
    mut add: impl FnMut(usize, Rect),
) {
    let count = i64::from(cells(face_size, level));
    let m = count - 1;
    let on = |v: i64| v.clamp(0, count) as u32;
    let mut put = |face: usize, x: [i64; 2], y: [i64; 2]| {
        let out = Rect {
            low: [on(x[0]), on(y[0])],
            high: [on(x[1]), on(y[1])],
        };
        if out.low[0] < out.high[0] && out.low[1] < out.high[1] {
            add(face, out);
        }
    };
    // The first and the last texel.
    let low = [rect.x0 as i64, rect.y0 as i64];
    let high = [rect.x1 as i64 - 1, rect.y1 as i64 - 1];
    if low[0] > high[0] || low[1] > high[1] {
        return;
    }
    let span = |i: usize| [low[i] - BEFORE, high[i] + AFTER + 1];
    put(face, span(0), span(1));
    let axis = face / 2;
    let sign = if face.is_multiple_of(2) { 1.0 } else { -1.0 };
    // The sides of the face that the texels are near, as the axis of the grid
    // and the end of it.
    let near = |i: usize, end: bool| {
        if end {
            high[i] >= m - AFTER
        } else {
            low[i] < AFTER
        }
    };
    for (i, end) in [(0, false), (0, true), (1, false), (1, true)] {
        if !near(i, end) {
            continue;
        }
        let to = (axis + 1 + i) % 3;
        let next = to * 2 + usize::from(!end);
        // The axis of this face goes away from the edge on the next face.
        let away = usize::from((to + 1) % 3 != axis);
        let strip = |end: bool, width: i64| {
            if end {
                [count - width, count]
            } else {
                [0, width]
            }
        };
        let ends = [low[1 - i], high[1 - i] + 1].map(|at| {
            let flat = |t: f64| unwarp((2.0 * t / m as f64 - 1.0).clamp(-1.0, 1.0));
            let edge = if end { 1.0 } else { -1.0 };
            let along = flat(at as f64);
            let (x, y) = if i == 0 { (edge, along) } else { (along, edge) };
            let d = face_dir(face, x, y);
            let other = (to + 1 + (1 - away)) % 3;
            let depth = d[to].abs();
            ((warp(d[other] / depth) + 1.0) / 2.0 * m as f64).round() as i64
        });
        let along = [
            ends[0].min(ends[1]) - AFTER - 1,
            ends[0].max(ends[1]) + AFTER + 1,
        ];
        let across = strip(sign > 0.0, AFTER);
        let (x, y) = if away == 0 {
            (across, along)
        } else {
            (along, across)
        };
        put(next, x, y);
    }
    for corner in 0..4 {
        let ends = [corner & 1 == 1, corner & 2 == 2];
        let close = (0..2).all(|i| {
            if ends[i] {
                high[i] >= m - CORNER
            } else {
                low[i] < CORNER
            }
        });
        if !close {
            continue;
        }
        // The three faces that meet at the corner.
        let mut at = [0.0; 3];
        at[axis] = sign;
        for i in 0..2 {
            at[(axis + 1 + i) % 3] = if ends[i] { 1.0 } else { -1.0 };
        }
        for axis in 0..3 {
            let side = |i: usize| {
                if at[(axis + 1 + i) % 3] > 0.0 {
                    [count - CORNER, count]
                } else {
                    [0, CORNER]
                }
            };
            put(axis * 2 + usize::from(at[axis] < 0.0), side(0), side(1));
        }
    }
}

/// The texels of `level` that hold a rectangle of texels of level 0.
pub(super) fn at_level(rect: TexelRect, level: u32) -> TexelRect {
    let up = |v: usize| (v + (1 << level) - 1) >> level;
    TexelRect {
        x0: rect.x0 >> level,
        y0: rect.y0 >> level,
        x1: up(rect.x1),
        y1: up(rect.y1),
    }
}

#[cfg(test)]
mod tests {
    use vale_terrain::{BandEdges, FACES, Heightmap, Pyramid};

    use super::*;

    /// The values of the field at places in each cell of a level.
    fn field(map: &Heightmap, level: u32) -> Vec<[f64; 3]> {
        let pyramid = Pyramid::new(map);
        let edges = BandEdges {
            stops: &[0.5],
            texel_points: 4.0,
        };
        let count = cells(pyramid.face_size(), level) as usize;
        let m = (count - 1) as f64;
        let mut out = Vec::new();
        for face in 0..FACES {
            for i in 0..count * count {
                for t in [0.3, 0.8] {
                    let at = [i % count, i / count].map(|c| (c as f64 - 0.5 + t) / m * 2.0 - 1.0);
                    if at.iter().any(|at| at.abs() >= 1.0) {
                        out.push([0.0; 3]);
                        continue;
                    }
                    let d = face_dir(face, unwarp(at[0]), unwarp(at[1]));
                    out.push(pyramid.field_slope(d, f64::from(level), edges));
                }
            }
        }
        out
    }

    #[test]
    fn a_change_marks_each_cell_that_it_changes() {
        const N: usize = 32;
        let mut state = 7u64;
        let mut random = |most: usize| {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (state >> 40) as usize % most
        };
        let mut map = Heightmap::new(N, 32768);
        for face in 0..FACES {
            for i in 0..N * N {
                map.set(face, i % N, i / N, (32768 - 3000 + random(6000)) as u16);
            }
        }
        let corners = [(0, 0), (0, N - 1), (N - 1, 0), (N - 1, N - 1), (1, 2)];
        for round in 0..60 {
            let face = round % FACES;
            let (x, y) = match corners.get(round / FACES) {
                Some(place) => *place,
                None => match random(3) {
                    0 => (random(N), random(4)),
                    1 => (N - 1 - random(4), random(N)),
                    _ => (random(N), random(N)),
                },
            };
            let size = 1 + random(2);
            let rect = TexelRect {
                x0: x,
                y0: y,
                x1: (x + size).min(N),
                y1: (y + size).min(N),
            };
            let level = (round % 2) as u32;
            let before = field(&map, level);
            for y in rect.y0..rect.y1 {
                for x in rect.x0..rect.x1 {
                    let old = map.get(face, x as i64, y as i64);
                    let new = if old < 32768 { 60000 } else { 5000 };
                    map.set(face, x, y, new);
                }
            }
            let after = field(&map, level);
            let count = cells(N as u32, level) as usize;
            let mut marked = vec![false; FACES * count * count];
            cells_of(
                N as u32,
                level,
                face,
                at_level(rect, level),
                |face, cells| {
                    for y in cells.low[1]..cells.high[1] {
                        for x in cells.low[0]..cells.high[0] {
                            marked[(face * count + y as usize) * count + x as usize] = true;
                        }
                    }
                },
            );
            for (i, (a, b)) in before.iter().zip(&after).enumerate() {
                let cell = i / 2;
                assert!(
                    a == b || marked[cell],
                    "a change of {rect:?} on face {face} changes the cell {} {} of face {}",
                    cell % count,
                    cell / count % count,
                    cell / count / count
                );
            }
            let all = marked.iter().filter(|marked| **marked).count();
            assert!(all < 500, "{rect:?} marks {all} cells");
        }
    }
}
