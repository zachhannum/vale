//! The edges of the bands. `field.wgsl` has the same functions on the GPU.
//!
//! The spline of the heights gives a smooth edge on an even slope. At flat
//! ground near a stop and at a cliff, its edge follows the outline of the
//! texels. There, the edge of a stop is the line where the edge value is 0.
//!
//! The edge value of a texel for a stop is from -1 to 1, and it is positive
//! above the stop. It is a blend of two values by `Texel::rough`:
//!
//! - On an even slope, it is the distance to the stop from the height and
//!   the slope.
//! - On other ground, it is the mean side of the texels around it. A texel of
//!   an island or a channel that is a few texels wide keeps its own side.
//!
//! Between the texel centers, the edge value is bilinear.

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

/// The weights of the texels around a texel, from the middle out.
const KERNEL: [f64; 4] = [0.18968, 0.1751, 0.13773, 0.09233];
/// The change of the edge value across one texel at a straight edge.
const PER_TEXEL: f64 = 0.38;
/// A height this near below a stop is at the stop. It is a hundredth of a
/// level, so that 32-bit numbers find the same side.
const TIE: f64 = 0.01 / 65535.0;
/// The least edge value of a texel with 8 neighbors on its side.
const INSIDE: f64 = 0.3;
/// The least edge values of a texel of a feature 1, 2, and 3 texels wide.
const THIN: [f64; 3] = [1.0, 0.6, 0.4];
/// The part of the least edge values that a texel above the stop has, so that
/// a channel wins where it crosses land as thin as the channel.
const LAND: f64 = 0.9;
/// The largest gap between the edge values of two stops at one cliff, and
/// the largest sum of the gaps.
const GAP: (f64, f64) = (0.1, 0.25);
/// The part of the variance of 3 by 3 heights that a plane does not explain,
/// where the change starts and where it is full.
const ROUGH: (f64, f64) = (0.02, 0.1);
/// The largest edge value of the zone at a stop where the height is linear.
const ZONE: f64 = 0.05;
/// The largest change of the height in that zone.
const RISE: f64 = 1e-3;

/// The heights around a texel, row by row.
pub(crate) type Window = [[f64; 7]; 7];

/// The shape of the ground at a texel.
struct Texel {
    /// 0 on an even slope, and 1 at flat ground and at a cliff.
    rough: f64,
    /// The spline of the heights at the texel center.
    height: f64,
    /// The change of the height across one texel.
    slope: f64,
}

impl Texel {
    fn of(w: &Window) -> Texel {
        let base = w[3][3];
        let (mut height, mut sum, mut squares) = (0.0, 0.0, 0.0);
        let (mut sx, mut sy) = (0.0, 0.0);
        for j in 0..3 {
            for i in 0..3 {
                let v = w[2 + j][2 + i] - base;
                let weight = |k: usize| if k == 1 { 4.0 / 6.0 } else { 1.0 / 6.0 };
                height += weight(i) * weight(j) * v;
                sum += v;
                squares += v * v;
                sx += (i as f64 - 1.0) * v / 6.0;
                sy += (j as f64 - 1.0) * v / 6.0;
            }
        }
        let total = squares - sum * sum / 9.0;
        let plane = 6.0 * (sx * sx + sy * sy);
        // The heights of flat ground differ by less than half a level.
        let flat = total < (0.5 / 65535.0f64).powi(2);
        let rest = if flat { 1.0 } else { 1.0 - plane / total };
        Texel {
            rough: smoothstep(ROUGH.0, ROUGH.1, rest),
            height: base + height,
            slope: sx.hypot(sy),
        }
    }
}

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

/// The edge value of the middle texel for one stop from the sides of the
/// texels around it.
fn side_value(w: &Window, stop: f64) -> f64 {
    let own = up(w[3][3], stop);
    let mut mean = 0.0;
    for (j, row) in w.iter().enumerate() {
        for (i, &v) in row.iter().enumerate() {
            let weight = KERNEL[i.abs_diff(3)] * KERNEL[j.abs_diff(3)];
            mean += if up(v, stop) == own { weight } else { -weight };
        }
    }
    let other = |x: i32, y: i32| up(w[(3 + y) as usize][(3 + x) as usize], stop) != own;
    let around = [
        (1, 0),
        (0, 1),
        (1, 1),
        (1, -1),
        (-1, 0),
        (0, -1),
        (-1, -1),
        (-1, 1),
    ];
    let inside = around.iter().all(|&(x, y)| !other(x, y));
    let mut least = if inside { INSIDE } else { -1.0 };
    // Along a line, a straight edge has the other side on one end only.
    for &(x, y) in &around[..4] {
        let [a1, a2] = [other(x, y), other(2 * x, 2 * y)];
        let [b1, b2] = [other(-x, -y), other(-2 * x, -2 * y)];
        let thin = if a1 && b1 {
            THIN[0]
        } else if (a1 && b2) || (a2 && b1) {
            THIN[1]
        } else if a2 && b2 {
            THIN[2]
        } else {
            -1.0
        };
        least = least.max(thin);
    }
    // A channel that goes on across a corner of a texel stays connected.
    let corner = |x: i32, y: i32| !other(x, y) && other(x, 0) && other(0, y);
    if !own
        && [(1, 1), (1, -1), (-1, 1), (-1, -1)]
            .iter()
            .any(|&(x, y)| corner(x, y))
    {
        least = THIN[0];
    }
    if own {
        mean.max(LAND * least)
    } else {
        -mean.max(least)
    }
}

/// The edge values of the middle texel for `stops[from..to]`, in `out`.
/// The values go down from stop to stop. Returns `Texel::rough`.
pub(crate) fn texel_values(
    w: &Window,
    stops: &[f64],
    (from, to): (usize, usize),
    out: &mut Vec<f64>,
) -> f64 {
    let texel = Texel::of(w);
    let (first, last) = between(w.iter().flatten().copied(), stops);
    let at = |j: usize| (j.clamp(first, last) - first) as f64;
    // The stops of the window, with the rest of `from..to`.
    let (lo, hi) = (first.min(from), last.max(to));
    let mut sides: Vec<f64> = (lo..hi)
        .map(|j| match j {
            _ if j < first => 1.0,
            _ if j >= last => -1.0,
            _ => side_value(w, stops[j]),
        })
        .collect();
    // A thin feature at one stop keeps its side at the stops before it.
    let own = stops.partition_point(|&s| up(w[3][3], s)).clamp(lo, hi) - lo;
    for j in (1..own).rev() {
        sides[j - 1] = sides[j - 1].max(sides[j]);
    }
    for j in own + 1..sides.len() {
        sides[j] = sides[j].min(sides[j - 1]);
    }
    let count = last - first;
    let gap = if count > 1 {
        GAP.0.min(GAP.1 / (count - 1) as f64)
    } else {
        0.0
    };
    out.clear();
    out.extend((from..to).map(|j| {
        let even = PER_TEXEL * (texel.height - stops[j]) / texel.slope.max(1e-9);
        let even = even.clamp(-1.0, 1.0);
        let side = sides[j - lo] - gap * at(j);
        even + (side - even) * texel.rough
    }));
    texel.rough
}

/// The spline value `h` with its slope, changed so that it crosses each stop
/// where the edge value of the stop is 0. `w` has the 8 by 8 heights around
/// the place, and the place is at `t` between the texels 3 and 4 of both
/// axes. `strength` is from 0 to 1.
pub(crate) fn edged(
    h: [f64; 3],
    w: &[[f64; 8]; 8],
    t: [f64; 2],
    stops: &[f64],
    strength: f64,
) -> [f64; 3] {
    let near = w[2..6].iter().flat_map(|row| row[2..6].iter().copied());
    let (from, to) = between(near, stops);
    if from == to || strength <= 0.0 {
        return h;
    }
    // The edge value of each stop with its slope.
    let mut values = vec![[0.0; 3]; to - from];
    let mut rough = 0.0;
    let mut texel = Vec::new();
    for k in 0..4 {
        let (i, j) = (k % 2, k / 2);
        let window: Window = std::array::from_fn(|y| std::array::from_fn(|x| w[y + j][x + i]));
        let part = texel_values(&window, stops, (from, to), &mut texel);
        let (wx, wy) = ([1.0 - t[0], t[0]][i], [1.0 - t[1], t[1]][j]);
        rough += wx * wy * part;
        for (sum, v) in values.iter_mut().zip(&texel) {
            sum[0] += wx * wy * v;
            sum[1] += [-1.0, 1.0][i] * wy * v;
            sum[2] += [-1.0, 1.0][j] * wx * v;
        }
    }
    let part = smoothstep(0.0, 0.2, rough) * strength;
    if part <= 0.0 {
        return h;
    }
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
        let limit = stops[from + j] + sign * rise(j);
        if (out[0] - limit) * sign < 0.0 {
            out = [limit, 0.0, 0.0];
        }
    }
    for (side, sign) in sides.into_iter().zip([1.0, -1.0]) {
        let Some(j) = side else { continue };
        let [value, gx, gy] = values[j];
        let (zone, rise) = (zone(j), rise(j));
        let d = sign * value / zone;
        if d >= 2.0 {
            continue;
        }
        let base = stops[from + j] + sign * rise * d.min(1.0);
        let base_slope = if d < 1.0 { rise / zone } else { 0.0 };
        let u = (d - 1.0).max(0.0);
        let s = u * u * (3.0 - 2.0 * u);
        let ds = 6.0 * u * (1.0 - u) * sign / zone * (out[0] - base);
        let slope = |old: f64, g: f64| base_slope * g * (1.0 - s) + old * s + ds * g;
        out = [
            base + (out[0] - base) * s,
            slope(out[1], gx),
            slope(out[2], gy),
        ];
    }
    std::array::from_fn(|i| h[i] + (out[i] - h[i]) * part)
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
