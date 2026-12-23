//! The edges of the bands. `field.wgsl` has the same functions on the GPU.
//!
//! The spline of the heights gives a smooth edge on an even slope. At flat
//! ground near a stop and at a cliff, its edge follows the outline of the
//! texels. There, the edge of a stop is the line where the edge value is 0.
//! On uneven ground with no such part, the spline keeps the detail of the
//! heights, so its edge stays.
//!
//! The edge value of a place for a stop is from -1 to 1, and it is positive
//! above the stop. It is a blend of three values:
//!
//! - On an even slope, it is the distance to the stop from the height and
//!   the slope.
//! - On other ground, it is the mean side of the 8 by 8 texels around the
//!   place.
//! - At an island or a channel up to 3 texels wide, it is the mean side of
//!   the 4 by 4 texels around the place, with more weight for the island or
//!   the channel.

use crate::smooth::{spline_slopes, spline_weights};

/// The stops whose edges the display draws, for `Pyramid::shown_slope`.
#[derive(Clone, Copy, Debug)]
pub struct BandEdges<'a> {
    /// The values of the stops, from 0 to 1, in order, with no end of the
    /// range.
    pub stops: &'a [f64],
    /// The size of a texel of level 0 on the screen or the page, in points.
    /// The edges of texels smaller than one point come from the spline.
    pub texel_points: f64,
}

impl BandEdges<'_> {
    /// The spline of the heights with no change.
    pub const NONE: BandEdges<'static> = BandEdges {
        stops: &[],
        texel_points: 0.0,
    };

    /// The part of the change at a level of the pyramid, from 0 to 1.
    pub(crate) fn strength(&self, level: u32) -> f64 {
        smoothstep(1.0, 2.0, self.texel_points * f64::from(1u32 << level))
    }
}

/// The change of the edge value across one texel at a straight edge.
const PER_TEXEL: f64 = 0.375;
/// A height this near below a stop is at the stop. It is a hundredth of a
/// level, so that 32-bit numbers find the same side.
const TIE: f64 = 0.01 / 65535.0;
/// The part of the variance of the 4 by 4 heights that a plane does not
/// explain, where the change starts and where it is full.
const ROUGH: (f64, f64) = (0.02, 0.1);
/// The part of the variance of the 8 by 8 heights that the heights on one
/// side of the stop have, on the side with the smaller part. At flat ground
/// near the stop and at a cliff, it is small. The change is full at the first
/// number, and it ends at the second.
const SPREAD: (f64, f64) = (0.12, 0.25);
/// The weight of the whole variance in the variance of one side. With it, a
/// side of a few texels does not count as flat.
const PRIOR: f64 = 0.02;
/// The part of the mean side of the 4 by 4 texels, to the power of 3, in the
/// edge value of wide ground. It keeps the corners of an island.
const CORNERS: f64 = 0.5;
/// The weight that a texel of a feature 1 or 2 texels wide has more than
/// other texels, and the weight of a channel that goes on across the corner
/// of a texel.
const THIN: [f64; 3] = [1.0, 0.2, 1.3];
/// The part of thin texels around a place where the edge value of a thin
/// feature is full.
const FULL_THIN: f64 = 0.4;
/// The largest edge value of the zone at a stop where the height is linear.
const ZONE: f64 = 0.05;
/// The largest change of the height in that zone.
const RISE: f64 = 1e-4;
/// Where the distance to the stop and the mean side both have this edge value
/// or more on the same side, the place is far from the edge. The change is 0
/// there.
const FAR: f64 = 0.5;

/// The heights around a place, row by row. The place is between the texels 3
/// and 4 of both axes.
pub(crate) type Window = [[f64; 8]; 8];

fn up(v: f64, stop: f64) -> bool {
    v >= stop - TIE
}

/// The stops that some of the heights are above and some are below: the
/// first, and the one after the last.
pub(crate) fn between(values: impl IntoIterator<Item = f64>, stops: &[f64]) -> (usize, usize) {
    let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
    for v in values {
        low = low.min(v);
        high = high.max(v);
    }
    let above = |v: f64| stops.partition_point(|&s| up(v, s));
    (above(low), above(high).max(above(low)))
}

/// `between` for the 4 by 4 heights around a place.
pub(crate) fn between_near(w: &Window, stops: &[f64]) -> (usize, usize) {
    between(
        w[2..6].iter().flat_map(|row| row[2..6].iter().copied()),
        stops,
    )
}

/// The weights of 8 texels in a row at `t`, and their derivatives by `t`.
/// The weight is a parabola that is 0 at a distance of 4 texels.
fn wide_weights(t: f64) -> [[f64; 8]; 2] {
    let from = |j: usize| j as f64 - 3.0 - t;
    let raw: [f64; 8] = std::array::from_fn(|j| (1.0 - from(j) * from(j) / 16.0).max(0.0));
    let sum: f64 = raw.iter().sum();
    let slope = |j: usize| {
        if raw[j] > 0.0 {
            from(j) / 8.0 / sum
        } else {
            0.0
        }
    };
    [raw.map(|w| w / sum), std::array::from_fn(slope)]
}

/// The sides of the texels for one stop, one bit for each texel of a row, 1
/// above the stop, and the texels of thin features.
struct Sides {
    up: [u32; 8],
    /// The texels of the rows 2 to 5 of a feature 1, 2, and 3 texels wide,
    /// and of a channel that goes on across a corner.
    thin: [[u32; 4]; 4],
}

impl Sides {
    fn of(w: &Window, stop: f64) -> Sides {
        let row = |r: usize| (0..8).fold(0, |bits, c| bits | (u32::from(up(w[r][c], stop)) << c));
        let up: [u32; 8] = std::array::from_fn(row);
        let thin = std::array::from_fn(|k| {
            let r = k + 2;
            let own = up[r];
            // The texels whose neighbor `x`, `y` is on the other side.
            let other = |x: i32, y: i32| {
                let row = up[(r as i32 + y) as usize];
                own ^ if x < 0 { row << -x } else { row >> x }
            };
            // Along a line, a straight edge has the other side on one end
            // only.
            let mut thin = [0; 4];
            for (x, y) in [(1, 0), (0, 1), (1, 1), (1, -1)] {
                let (a1, a2) = (other(x, y), other(2 * x, 2 * y));
                let (b1, b2) = (other(-x, -y), other(-2 * x, -2 * y));
                thin[0] |= a1 & b1;
                thin[1] |= (a1 & b2) | (a2 & b1);
                thin[2] |= a2 & b2;
            }
            for (x, y) in [(1, 1), (1, -1), (-1, 1), (-1, -1)] {
                thin[3] |= !own & !other(x, y) & other(x, 0) & other(0, y);
            }
            thin
        });
        Sides { up, thin }
    }
}

/// The part of the change at a place of a face with `size` texels on a side.
/// `at` is the place in texels from the corner of the face. At a cube corner,
/// three faces meet, and the 8 by 8 texels around a place are not the same
/// from each face. The change is 0 there, and it is full 4 texels away.
pub(crate) fn corner_part(at: [f64; 2], size: f64) -> f64 {
    let past = at.map(|v| v.min(size - v));
    smoothstep(2.0, 4.0, past[0].max(past[1]))
}

/// The weights and the shape of the ground at a place.
pub(crate) struct Place {
    /// The weights of the 8 by 8 texels, or 0 on an even slope.
    wide: [[[f64; 8]; 2]; 2],
    near: [[[f64; 4]; 2]; 2],
    height: f64,
    /// The change of the height across one texel along both axes.
    slope: [f64; 2],
    /// 0 on an even slope, and 1 at flat ground and at a cliff.
    rough: f64,
}

impl Place {
    /// The place at `t` between the texels 3 and 4 of both axes. `part` is
    /// from `corner_part`.
    pub(crate) fn new(w: &Window, t: [f64; 2], part: f64) -> Place {
        let near = t.map(|t| [spline_weights(t), spline_slopes(t)]);
        // The weights of the spline have the middle at the place and a
        // variance of 1/3, so the sums are a fit of a plane.
        let base = w[3][3];
        let (mut mean, mut squares, mut slope) = (0.0, 0.0, [0.0; 2]);
        for r in 0..4 {
            for c in 0..4 {
                let v = w[r + 2][c + 2] - base;
                let weight = near[0][0][c] * near[1][0][r];
                mean += weight * v;
                squares += weight * v * v;
                slope[0] += 3.0 * weight * (c as f64 - 1.0 - t[0]) * v;
                slope[1] += 3.0 * weight * (r as f64 - 1.0 - t[1]) * v;
            }
        }
        let total = squares - mean * mean;
        let plane = (slope[0] * slope[0] + slope[1] * slope[1]) / 3.0;
        // The heights of flat ground differ by less than a level.
        let flat = total < (0.2 / 65535.0f64).powi(2);
        let rest = if flat { 1.0 } else { 1.0 - plane / total };
        let rough = part * smoothstep(ROUGH.0, ROUGH.1, rest);
        Place {
            wide: match rough > 0.0 {
                true => t.map(wide_weights),
                false => [[[0.0; 8]; 2]; 2],
            },
            near,
            height: base + mean,
            slope,
            rough,
        }
    }

    /// The part of the change for one stop, from the spread of the heights on
    /// each side of it. See `SPREAD`.
    fn step(&self, w: &Window, stop: f64) -> f64 {
        // The weight, the sum, and the sum of the squares of all texels, and
        // of the texels above the stop.
        let (mut all, mut high) = ([0.0; 3], [0.0; 3]);
        for (row, wy) in w.iter().zip(self.wide[1][0]) {
            let (mut row_all, mut row_high) = ([0.0; 3], [0.0; 3]);
            for (&height, wx) in row.iter().zip(self.wide[0][0]) {
                let v = height - w[3][3];
                let part = f64::from(u8::from(up(height, stop)));
                for (k, term) in [wx, wx * v, wx * v * v].into_iter().enumerate() {
                    row_all[k] += term;
                    row_high[k] += term * part;
                }
            }
            for k in 0..3 {
                all[k] += wy * row_all[k];
                high[k] += wy * row_high[k];
            }
        }
        let low: [f64; 3] = std::array::from_fn(|k| all[k] - high[k]);
        let total = (all[2] - all[1] * all[1]).max(1e-20);
        let spread = |[weight, sum, squares]: [f64; 3]| {
            let own = (squares - sum * sum / weight.max(1e-6)).max(0.0);
            (own / total + PRIOR) / (weight.max(0.0) + PRIOR)
        };
        1.0 - smoothstep(SPREAD.0, SPREAD.1, spread(low).min(spread(high)))
    }

    /// The edge value from the sides of the texels, and its slope.
    fn side_value(&self, w: &Window, stop: f64) -> [f64; 3] {
        let sides = Sides::of(w, stop);
        let is_up = |r: usize, c: usize| sides.up[r] >> c & 1 == 1;
        let mut wide = [0.0; 3];
        for (r, row) in w.iter().enumerate() {
            let (mut sum, mut slope) = (0.0, 0.0);
            for (c, &height) in row.iter().enumerate() {
                let side = 2.0 * f64::from(u8::from(up(height, stop))) - 1.0;
                sum += side * self.wide[0][0][c];
                slope += side * self.wide[0][1][c];
            }
            wide[0] += self.wide[1][0][r] * sum;
            wide[1] += self.wide[1][0][r] * slope;
            wide[2] += self.wide[1][1][r] * sum;
        }
        let (mut near, mut more, mut thin) = ([0.0; 3], [0.0; 3], 0.0);
        for r in 0..4 {
            for c in 0..4 {
                let side = if is_up(r + 2, c + 2) { 1.0 } else { -1.0 };
                let on = |k: usize| sides.thin[r][k] >> (c + 2) & 1 == 1;
                let extra = match () {
                    _ if on(3) => THIN[2],
                    _ if on(0) => THIN[0],
                    _ if on(1) => THIN[1],
                    _ => 0.0,
                };
                let ([wx, dx], [wy, dy]) = (self.near[0], self.near[1]);
                let weights = [wx[c] * wy[r], dx[c] * wy[r], wx[c] * dy[r]];
                for i in 0..3 {
                    near[i] += weights[i] * side;
                    more[i] += weights[i] * side * extra;
                }
                if (0..4).any(on) {
                    thin += weights[0];
                }
            }
        }
        let part = smoothstep(0.0, FULL_THIN, thin);
        let power = [
            near[0] * near[0] / 3.0,
            near[0] * near[0],
            near[0] * near[0],
        ];
        let mut out = std::array::from_fn(|i| {
            let ground = wide[i] + 3.0 * CORNERS * power[i] * near[i];
            ground + (near[i] + more[i] - ground) * part
        });
        out[0] = out[0].clamp(-1.0, 1.0);
        out
    }

    /// The edge values of `stops[from..to]` with their slopes, in `out`. The
    /// values go down from stop to stop. The last number is the part of the
    /// change for the stop.
    pub(crate) fn values(
        &self,
        w: &Window,
        stops: &[f64],
        (from, to): (usize, usize),
        out: &mut Vec<[f64; 4]>,
    ) {
        out.clear();
        let scale = PER_TEXEL / self.slope[0].hypot(self.slope[1]).max(1e-9);
        // The number of stops before, whose edges are at the same place. The
        // edges of the stops at one cliff go a little apart.
        let mut before = 0.0;
        let mut last = f64::INFINITY;
        for &stop in &stops[from..to] {
            let even = [
                (scale * (self.height - stop)).clamp(-1.0, 1.0),
                scale * self.slope[0],
                scale * self.slope[1],
            ];
            let side = match self.rough > 0.0 {
                true => self.side_value(w, stop),
                false => even,
            };
            let far = (side[0] * even[0].signum()).min(even[0].abs()) >= FAR;
            let rough = match self.rough > 0.0 && !far {
                true => self.rough * self.step(w, stop),
                false => 0.0,
            };
            let mut value: [f64; 3] =
                std::array::from_fn(|i| even[i] + (side[i] - even[i]) * rough);
            last = last.min(value[0] - rough * 0.3 * before / (before + 2.0));
            value[0] = last;
            before += rough * (1.0 - 2.0 * side[0].abs()).max(0.0);
            out.push([value[0], value[1], value[2], rough]);
        }
    }
}

/// The spline value `h` with its slope, changed so that it crosses each stop
/// where the edge value of the stop is 0. `w` has the 8 by 8 heights around
/// the place, and the place is at `t` between the texels 3 and 4 of both
/// axes. `corner` is from `corner_part`, and `strength` is from 0 to 1.
pub(crate) fn edged(
    h: [f64; 3],
    w: &Window,
    t: [f64; 2],
    corner: f64,
    stops: &[f64],
    strength: f64,
) -> [f64; 3] {
    let (from, to) = between_near(w, stops);
    if from == to || strength <= 0.0 {
        return h;
    }
    let place = Place::new(w, t, corner);
    // The edge value of each stop with its slope, and the part of the change.
    let mut values = Vec::new();
    place.values(w, stops, (from, to), &mut values);
    // The zone of a stop in edge values, and the change of the height there.
    let zone = |j: usize| {
        let below = if j > 0 {
            values[j - 1][0] - values[j][0]
        } else {
            1.0
        };
        let above = match values.get(j + 1) {
            Some(next) => values[j][0] - next[0],
            None => 1.0,
        };
        (0.5 * below.min(above)).clamp(1e-4, ZONE)
    };
    let rise = |j: usize| {
        let s = from + j;
        let below = if s > 0 { stops[s - 1] } else { 0.0 };
        let above = stops.get(s + 1).copied().unwrap_or(1.0);
        RISE.min(0.25 * (stops[s] - below).min(above - stops[s]))
    };
    let split = values.iter().take_while(|v| v[0] >= 0.0).count();
    let mut out = h;
    // The nearest stop below the place, and the nearest stop above it.
    let sides = [
        split.checked_sub(1),
        (split < values.len()).then_some(split),
    ];
    for (side, sign) in sides.into_iter().zip([1.0, -1.0]) {
        let Some(j) = side else { continue };
        let [value, gx, gy, step] = values[j];
        let part = smoothstep(0.0, 0.2, step) * strength;
        let (zone, rise) = (zone(j), rise(j));
        let mut new = out;
        let limit = stops[from + j] + sign * rise;
        if (new[0] - limit) * sign < 0.0 {
            new = [limit, 0.0, 0.0];
        }
        let d = sign * value / zone;
        if d < 2.0 {
            let base = stops[from + j] + sign * rise * d.min(1.0);
            let u = (d - 1.0).max(0.0);
            let s = u * u * (3.0 - 2.0 * u);
            new[0] = base + (new[0] - base) * s;
        }
        // The slope gives the distance to the edge that the edge value has.
        // A steeper slope gives a soft pixel far from the edge.
        let per_value = (new[0] - stops[from + j]) / (value + sign * 1e-9);
        let most = per_value * gx.hypot(gy);
        let old = new[1].hypot(new[2]);
        if d < 2.0 {
            (new[1], new[2]) = (per_value * gx, per_value * gy);
        } else if old > most {
            (new[1], new[2]) = (new[1] * most / old, new[2] * most / old);
        }
        out = std::array::from_fn(|i| out[i] + (new[i] - out[i]) * part);
    }
    out
}

fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cube::{face_dir, unwarp};
    use crate::heightmap::{Heightmap, TexelRect};
    use crate::math::V3;
    use crate::polygonize::{Trace, polygonize};
    use crate::smooth::Pyramid;

    const N: usize = 64;
    /// Sea level and a stop on land.
    const STOPS: [f64; 2] = [32767.5, 40000.0];
    const SLOPE: f64 = 0.13;

    /// A map with the level `level` at each place of face 0, in texels from
    /// the middle of the face, and the level of the place (0, -30)
    /// elsewhere.
    fn map(level: impl Fn(f64, f64) -> f64) -> Heightmap {
        let mut map = Heightmap::new(N, level(0.0, -30.0) as u16);
        let at = |i: usize| i as f64 + 0.5 - N as f64 / 2.0;
        let data: Vec<u16> = (0..N * N)
            .map(|i| level(at(i % N), at(i / N)).round() as u16)
            .collect();
        let full = TexelRect {
            x0: 0,
            y0: 0,
            x1: N,
            y1: N,
        };
        map.store_rect(0, full, &data);
        map
    }

    /// The direction of a place of face 0, in texels from its middle.
    fn dir(x: f64, y: f64) -> V3 {
        face_dir(0, unwarp(2.0 * x / N as f64), unwarp(2.0 * y / N as f64))
    }

    fn value(p: &Pyramid, x: f64, y: f64, edges: BandEdges) -> f64 {
        p.shown_slope(dir(x, y), [0.0; 2], [0.0, -1.0], edges)[0]
    }

    fn stops() -> [f64; 2] {
        STOPS.map(|s| s / 65535.0)
    }

    fn edges(stops: &[f64]) -> BandEdges<'_> {
        BandEdges {
            stops,
            texel_points: 10.0,
        }
    }

    /// The largest distance between two places of a straight edge from side
    /// to side, in texels.
    fn stairs(p: &Pyramid, stop: f64, edges: BandEdges) -> f64 {
        let off = |i: i32| {
            let x = f64::from(i) * 0.25;
            let up = |t: f64| value(p, x, SLOPE * x + t, edges) >= stop;
            let (mut low, mut high) = (-6.0, 6.0);
            assert!(!up(low) && up(high));
            for _ in 0..30 {
                let mid = (low + high) / 2.0;
                if up(mid) { high = mid } else { low = mid }
            }
            low
        };
        let all: Vec<f64> = (-60..60).map(off).collect();
        let most = all.iter().copied().fold(f64::MIN, f64::max);
        most - all.iter().copied().fold(f64::MAX, f64::min)
    }

    #[test]
    fn a_straight_edge_has_no_stairs_at_flat_ground_and_at_a_cliff() {
        let s = stops();
        for (k, stop) in STOPS.into_iter().enumerate() {
            let flat = stop.floor() - 1.0;
            for (low, high) in [(flat, stop + 5000.0), (stop - 5000.0, stop + 5000.0)] {
                let p = Pyramid::new(&map(|x, y| if y > SLOPE * x { high } else { low }));
                let before = stairs(&p, s[k], BandEdges::NONE);
                let after = stairs(&p, s[k], edges(&s));
                assert!(before > 0.8 && after < 0.45, "{low} {before} {after}");
            }
        }
    }

    #[test]
    fn the_edges_of_two_stops_at_one_cliff_have_no_stairs() {
        let s = stops();
        let p = Pyramid::new(&map(|x, y| if y > SLOPE * x { 50000.0 } else { 20000.0 }));
        for stop in s {
            assert!(stairs(&p, stop, edges(&s)) < 0.45);
        }
    }

    #[test]
    fn an_even_slope_does_not_change() {
        let s = stops();
        let p = Pyramid::new(&map(|x, y| STOPS[0] + 300.0 * (y - SLOPE * x)));
        for i in 0..400 {
            let (x, y) = (f64::from(i % 20) - 9.7, f64::from(i / 20) - 9.6);
            let d = dir(x, y);
            let at = |e| p.shown_slope(d, [0.0; 2], [0.0, -1.0], e);
            assert_eq!(at(edges(&s)), at(BandEdges::NONE));
        }
    }

    /// Islands at x of -20 and -12, and channels at -4, 4, and 12: 1 and 2
    /// texels wide along the grid, and 1 texel wide on a diagonal.
    fn features(low: f64, high: f64) -> Heightmap {
        map(move |x, y| {
            let (i, j) = (x.floor() as i32, y.floor() as i32);
            let island =
                (i, j) == (-20, -10) || ((-12..-10).contains(&i) && (-10..-8).contains(&j));
            let channel = i == -4 || (4..6).contains(&i) || i - j == 6;
            if island || (j >= 0 && !channel) {
                high
            } else {
                low
            }
        })
    }

    #[test]
    fn a_thin_island_and_a_thin_channel_stay() {
        let s = stops();
        for low in [STOPS[0].floor(), 20000.0] {
            let p = Pyramid::new(&features(low, 39000.0));
            let up = |x: f64, y: f64| value(&p, x, y, edges(&s)) >= s[0];
            assert!(up(-19.5, -9.5) && up(-11.0, -9.0));
            assert!(!up(-17.5, -9.5) && !up(-8.0, -9.0));
            for i in 0..200 {
                let y = f64::from(i) * 0.1;
                assert!(!up(-3.5, y) && !up(5.0, y), "{y}");
                assert!(!up(6.0 + y, y), "the diagonal at {y}");
            }
            assert!(up(0.5, 8.0) && up(9.0, 12.0));
        }
    }

    #[test]
    fn the_rings_of_polygonize_are_on_the_edges() {
        let s = stops();
        let trace = Trace {
            sigma: 0.0,
            tolerance: 0.0,
        };
        for (low, high) in [(STOPS[0].floor(), 39000.0), (20000.0, 50000.0)] {
            let map = features(low, high);
            let p = Pyramid::new(&map);
            let found = polygonize(&map, &STOPS, trace, &|_| true).unwrap();
            let mut count = 0;
            for (rings, stop) in found.limits.iter().zip(s) {
                for d in rings.iter().flatten().filter(|d| d[0] > 0.9) {
                    let near = |x: f64, y: f64| {
                        let q = [d[0], d[1] + x * 0.05 / N as f64, d[2] + y * 0.05 / N as f64];
                        p.shown_slope(q, [0.0; 2], [0.0, -1.0], edges(&s))[0] >= stop
                    };
                    let sides = [(3.0, 0.0), (-3.0, 0.0), (0.0, 3.0), (0.0, -3.0)];
                    let up = sides.iter().filter(|&&(x, y)| near(x, y)).count();
                    assert!((1..4).contains(&up), "{d:?}");
                    count += 1;
                }
            }
            assert!(count > 100, "{count}");
        }
    }

    #[test]
    fn the_simple_rings_of_stops_at_one_cliff_do_not_cross() {
        let r = |x: f64, y: f64| x.hypot(y) + 2.0 * (0.4 * x).sin();
        let map = map(|x, y| if r(x, y) < 18.0 { 60000.0 } else { 5000.0 });
        let limits: Vec<f64> = (1..8).map(|i| 7000.0 * f64::from(i)).collect();
        let trace = Trace {
            sigma: 0.0,
            tolerance: 0.5,
        };
        let rings = polygonize(&map, &limits, trace, &|_| true).unwrap().limits;
        // Each ring is near the middle of face 0, so a plane is enough.
        let sides = |ring: &[V3]| -> Vec<[[f64; 2]; 2]> {
            let at = |i: usize| {
                let p = ring[i % ring.len()];
                [p[1] / p[0], p[2] / p[0]]
            };
            (0..ring.len()).map(|i| [at(i), at(i + 1)]).collect()
        };
        let turn = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
            (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
        };
        for (t, pair) in rings.windows(2).enumerate() {
            assert_eq!((pair[0].len(), pair[1].len()), (1, 1));
            for [a, b] in sides(&pair[0][0]) {
                for [c, d] in sides(&pair[1][0]) {
                    let apart = turn(a, b, c) * turn(a, b, d) >= 0.0
                        || turn(c, d, a) * turn(c, d, b) >= 0.0;
                    assert!(apart, "limits {t} and {}: {a:?} {b:?} {c:?} {d:?}", t + 1);
                }
            }
        }
    }

    #[test]
    fn the_edge_values_go_down_from_stop_to_stop() {
        let stops: Vec<f64> = (1..12).map(|i| f64::from(i) / 12.0).collect();
        let mut values = Vec::new();
        let mut seed = 1u32;
        let mut random = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f64::from(seed >> 16) / 65536.0
        };
        for i in 0..4000 {
            // Two flat parts with a cliff between them, and noise.
            let (noise, cut) = (0.3 * random(), 8.0 * random());
            let w: Window = std::array::from_fn(|r| {
                std::array::from_fn(|c| {
                    let side = if (r + c) as f64 / 2.0 < cut { 0.2 } else { 0.7 };
                    side + noise * random()
                })
            });
            let place = Place::new(&w, [random(), random()], 1.0);
            place.values(&w, &stops, (0, stops.len()), &mut values);
            assert!(values.is_sorted_by(|a, b| a[0] >= b[0]), "{i}: {values:?}");
        }
    }

    #[test]
    fn a_texel_smaller_than_a_point_has_no_change() {
        let s = stops();
        let p = Pyramid::new(&features(20000.0, 50000.0));
        let small = BandEdges {
            stops: &s,
            texel_points: 0.9,
        };
        for i in 0..100 {
            let (x, y) = (f64::from(i) * 0.21 - 10.0, 0.3);
            assert_eq!(value(&p, x, y, small), value(&p, x, y, BandEdges::NONE));
        }
    }
}
