//! The Gaussian filter of the smooth mode.
//!
//! The filter works on a grid of nodes, a few to each width of the filter. A
//! node starts as the mean of all texels around it, with weights that fall in
//! a straight line to zero at the next node. A Gaussian filter then goes over
//! the nodes, and a cubic B-spline gives the level between them. The variance
//! of the three parts adds up to that of the filter. `stamp/main.wgsl` does
//! the same steps.

use super::*;

/// The nodes on each side of a texel that the spline reads go from
/// `-SPLINE_BEFORE` to `SPLINE_AFTER`.
const SPLINE_BEFORE: i64 = 1;
const SPLINE_AFTER: i64 = 2;

/// The largest distance between two nodes that the GPU takes the mean of in one
/// pass, in texels. For a larger distance, it first takes the means at this
/// distance, and then the means of those. The weights of the two passes give
/// the same mean. The same number as `FINE_STEP` in `stamp/main.wgsl`.
const FINE_STEP: usize = 8;

/// The least distance between two nodes at which the first means are those of
/// blocks of `FINE_STEP` by `FINE_STEP` texels, so a large stamp reads each
/// texel one time. A node is then at the middle of a block. The same number as
/// `BLOCK_STEP` in `stamp/main.wgsl`.
const BLOCK_STEP: usize = 32;

/// The width of the filter of a stamp, and its grid of nodes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Blur {
    /// The distance between two nodes, in texels. A node is on each texel
    /// with a coordinate that is a multiple of it, or at the middle of the
    /// block that starts there. Above `FINE_STEP`, it is a
    /// multiple of `FINE_STEP`.
    pub step: usize,
    /// The variance of the filter on the nodes, in squared steps.
    pub variance: f64,
    /// The number of nodes on each side that the filter on the nodes reads.
    pub taps: usize,
}

impl Blur {
    /// The filter of a smooth stamp with the reach `reach`. Its standard
    /// deviation is about 0.8 times the reach.
    pub fn new(reach: usize) -> Blur {
        let variance = reach.pow(2) as f64 * 2.0 / 3.0;
        let half = variance.sqrt() / 2.0;
        let fine = FINE_STEP as f64;
        let step = if half > fine {
            (half / fine).round() * fine
        } else {
            half.round().max(1.0)
        };
        let mean = if step as usize >= BLOCK_STEP {
            (step * step - fine * fine) / 6.0 + (fine * fine - 1.0) / 12.0
        } else {
            (step * step - 1.0) / 6.0
        };
        let variance = (variance - mean) / (step * step) - 1.0 / 3.0;
        Blur {
            step: step as usize,
            variance,
            taps: (3.0 * variance.sqrt()).ceil() as usize,
        }
    }

    /// The last node before a texel, and the part of a step from it to the
    /// texel.
    fn place(&self, x: usize) -> (i64, f64) {
        // Twice the distance from the start of a block to its middle.
        let middle = if self.step >= BLOCK_STEP {
            FINE_STEP as i64 - 1
        } else {
            0
        };
        let (at, step) = (2 * x as i64 - middle, 2 * self.step as i64);
        let part = at.rem_euclid(step) as f64 / step as f64;
        (at.div_euclid(step), part)
    }

    /// The weights of the texels in the mean of a node, and the distance from
    /// the first of them to the texel of the node.
    fn mean_weights(&self) -> (Vec<f64>, usize) {
        let block = if self.step >= BLOCK_STEP {
            FINE_STEP
        } else {
            1
        };
        let count = self.step / block;
        let weights = (block..2 * self.step).map(|i| {
            let i = i / block;
            i.min(2 * count - i) as f64 / (count * count * block) as f64
        });
        (weights.collect(), self.step - block)
    }

    /// The first node and the number of nodes along each side that the
    /// texels of a rectangle read.
    pub fn nodes(&self, rect: TexelRect) -> ([i64; 2], [usize; 2]) {
        let first = [rect.x0, rect.y0].map(|x| self.place(x).0 - SPLINE_BEFORE);
        let last = [rect.x1, rect.y1].map(|x| self.place(x - 1).0 + SPLINE_AFTER);
        (first, [0, 1].map(|i| (last[i] - first[i] + 1) as usize))
    }

    /// Whether the first means are those of blocks of texels.
    #[cfg(feature = "gpu")]
    pub fn reads_blocks(&self) -> bool {
        self.step >= BLOCK_STEP
    }

    /// The number of fine nodes that `nodes` nodes in a row read.
    #[cfg(feature = "gpu")]
    pub fn fine_nodes(&self, nodes: usize) -> usize {
        (nodes + 1) * self.step.div_ceil(FINE_STEP) - 1
    }
}

/// The filtered level at each node that a rectangle of a face reads.
pub(super) struct Blurred {
    blur: Blur,
    first: [i64; 2],
    width: usize,
    levels: Vec<f64>,
}

impl Blurred {
    pub fn new(map: &Heightmap, face: usize, rect: TexelRect, reach: usize) -> Blurred {
        let blur = Blur::new(reach);
        let (step, taps) = (blur.step, blur.taps);
        let (first, size) = blur.nodes(rect);
        // The means are on the nodes of the result and on those that the
        // filter reads around them.
        let [w, h] = size.map(|size| size + 2 * taps);
        let (tent, before) = blur.mean_weights();
        let texel = |first: i64| (first - taps as i64) * step as i64 - before as i64;
        let texels = |nodes: usize| (nodes - 1) * step + tent.len();
        let (tw, th) = (texels(w), texels(h));
        let texels = map.read_past_edges(face, texel(first[0]), texel(first[1]), tw, th);
        let rows: Vec<f64> = texels
            .chunks_exact(tw)
            .flat_map(|row| (0..w).map(|i| weighted(&tent, |k| f64::from(row[i * step + k]))))
            .collect();
        let means: Vec<f64> = (0..h * w)
            .map(|at| weighted(&tent, |k| rows[(at / w * step + k) * w + at % w]))
            .collect();
        let gauss: Vec<f64> = (0..=2 * taps)
            .map(|k| (-0.5 * (k as f64 - taps as f64).powi(2) / blur.variance).exp())
            .collect();
        let sum: f64 = gauss.iter().sum();
        let gauss: Vec<f64> = gauss.iter().map(|weight| weight / sum).collect();
        let width = size[0];
        let rows: Vec<f64> = (0..h * width)
            .map(|at| weighted(&gauss, |k| means[at / width * w + at % width + k]))
            .collect();
        let levels = (0..size[1] * width)
            .map(|at| weighted(&gauss, |k| rows[at + k * width]))
            .collect();
        Blurred {
            blur,
            first,
            width,
            levels,
        }
    }

    /// The filtered level at a texel of the rectangle.
    pub fn level(&self, x: usize, y: usize) -> f64 {
        let place = |x: usize, first: i64| {
            let (node, part) = self.blur.place(x);
            ((node - SPLINE_BEFORE - first) as usize, spline(part))
        };
        let (i, across) = place(x, self.first[0]);
        let (j, down) = place(y, self.first[1]);
        weighted(&down, |b| {
            weighted(&across, |a| self.levels[(j + b) * self.width + i + a])
        })
    }
}

fn weighted(weights: &[f64], value: impl Fn(usize) -> f64) -> f64 {
    let parts = weights.iter().enumerate();
    parts.map(|(k, weight)| weight * value(k)).sum()
}

/// The weights of the uniform cubic B-spline at a place between two nodes,
/// from 0 to 1.
fn spline(t: f64) -> [f64; 4] {
    let s = 1.0 - t;
    [
        s * s * s / 6.0,
        (4.0 - 6.0 * t * t + 3.0 * t * t * t) / 6.0,
        (4.0 - 6.0 * s * s + 3.0 * s * s * s) / 6.0,
        t * t * t / 6.0,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The three parts of the filter keep a mean and add up to the variance
    /// of the reach.
    #[test]
    fn the_filter_has_the_width_of_its_reach() {
        for reach in [1, 2, 3, 4, 7, 20, 90, 391] {
            let blur = Blur::new(reach);
            let step = blur.step as f64;
            let spread = |weights: &[f64]| {
                let sum: f64 = weights.iter().sum();
                let middle = (weights.len() - 1) as f64 / 2.0;
                let parts = weights.iter().enumerate();
                let far = parts.map(|(k, w)| w * (k as f64 - middle).powi(2));
                far.sum::<f64>() / sum
            };
            let (mean, _) = blur.mean_weights();
            assert!((mean.iter().sum::<f64>() - 1.0).abs() < 1e-9);
            let gauss: Vec<f64> = (0..=2 * blur.taps)
                .map(|k| (-0.5 * (k as f64 - blur.taps as f64).powi(2) / blur.variance).exp())
                .collect();
            let variance = (spread(&gauss) + 1.0 / 3.0) * step * step + spread(&mean);
            let wanted = (reach * reach) as f64 * 2.0 / 3.0;
            assert!(
                (variance / wanted - 1.0).abs() < 0.05,
                "reach {reach}: {variance} is not {wanted}"
            );
            let whole: f64 = spline(0.3).iter().sum();
            assert!((whole - 1.0).abs() < 1e-12);
        }
    }

    /// The nodes of each stamp have room in the textures of the GPU.
    #[cfg(feature = "gpu")]
    #[test]
    fn the_nodes_of_each_stamp_have_room() {
        use crate::math::lonlat_to_dir;
        let mut most = 0;
        for n in [64, 1024, 8192, 16384] {
            let map = Heightmap::new(n, 0);
            let texel = FRAC_PI_2 / n as f64;
            for (lon, lat) in [(0.0, 0.0), (40.0, 0.0), (43.0, 33.0), (45.0, 35.264)] {
                for step in 0..200 {
                    let stamp = Stamp {
                        mode: Mode::Smooth,
                        ..super::super::tests::raise(
                            lonlat_to_dir(lon, lat),
                            texel * 1.05f64.powi(step),
                        )
                    };
                    let plan = map.stamp_plan(&stamp);
                    let blur = Blur::new(plan.reach);
                    for rect in plan.rects.into_iter().flatten() {
                        let (_, size) = blur.nodes(rect);
                        most = most.max(size[0].max(size[1]) + 2 * blur.taps);
                    }
                }
            }
        }
        assert!(most <= crate::gpu::MAX_NODES as usize, "{most} nodes");
    }
}
