//! The result of a stroke on the CPU, and the comparison of two heightmaps.

use std::sync::Arc;

use vale_globe::gpu::{LineOp, Op, SeaOp};
use vale_terrain::{ChannelMap, ChannelWindow, Heightmap, LinePlan, TexelRect};

/// The rivers that the brush on the GPU follows.
pub type Rivers = (Option<Arc<ChannelMap>>, Option<Arc<ChannelWindow>>);

/// The result of a stroke on the CPU.
pub struct Replay {
    pub map: Heightmap,
    /// The plans that lay a feature along a line.
    lines: Vec<LinePlan>,
}

/// A texel with a smaller margin is as near to one segment of a line as to
/// another, in texels. The 32-bit numbers of the shader can pick the other
/// segment there.
const TIE_TEXELS: f64 = 0.05;
/// One wrong texel of this many changed texels can be a tie.
const TIE_PART: usize = 20;

impl Replay {
    /// Compares the result of the GPU with the result of the CPU. `changed`
    /// is the count of the texels that the stroke changed. The ties of a
    /// line do not count, unless they are too many.
    pub fn difference(&self, gpu: &Heightmap, tolerance: u16, changed: usize) -> Difference {
        let all = difference(gpu, &self.map, tolerance);
        if all.wrong == 0 || self.lines.is_empty() {
            return all;
        }
        let texel = std::f64::consts::FRAC_PI_2 / gpu.face_size() as f64;
        let tie = |p| {
            let mut margins = self.lines.iter().map(|line| line.margin(p));
            margins.any(|margin| margin < TIE_TEXELS * texel)
        };
        let mut found = Difference::default();
        for (face, x, y) in self::changed(gpu, &self.map) {
            let [a, b] = [gpu, &self.map].map(|m| m.get(face, x as i64, y as i64));
            if a.abs_diff(b) > tolerance && tie(gpu.texel_dir(face, x, y)) {
                continue;
            }
            found.add(&[a], &[b], tolerance);
        }
        if (all.wrong - found.wrong) * TIE_PART > changed {
            return all;
        }
        found
    }
}

/// Runs the changes that a stroke sent to the GPU on a copy of `before`.
/// `fill`: the stroke fills the holes at the coast after its last change.
pub fn replay(before: &Heightmap, rivers: Rivers, ops: Vec<Op>, fill: bool) -> Replay {
    let mut map = before.snapshot();
    map.set_channels(rivers.0);
    map.set_window(rivers.1);
    map.begin_stroke();
    let mut lines = Vec::new();
    for op in ops {
        match op {
            Op::Reset(level) => map.fill(level),
            Op::Upload { face, rect, data } => map.store_rect(face as usize, rect, &data),
            Op::Stamp { plan, .. } => {
                map.run_stamp(&plan);
            }
            Op::Sea { plan, .. } => {
                match &plan {
                    SeaOp::Abyssal(plan) => lines.push(plan.line.clone()),
                    SeaOp::Scarp(plan) => lines.push(plan.line.clone()),
                    _ => {}
                }
                match plan {
                    SeaOp::Seamounts(plan) => map.seamounts(&plan),
                    SeaOp::Abyssal(plan) => map.abyssal(&plan),
                    SeaOp::Margin(plan) => map.margin(&plan),
                    SeaOp::Plateau(plan) => map.plateau(&plan),
                    SeaOp::Scarp(plan) => map.scarp(&plan),
                    SeaOp::Land(plan) => map.land(&plan),
                };
            }
            Op::Erode { step, .. } => {
                map.erode(&step);
            }
            // The GPU gets the ground from before the stroke with each plan.
            // The CPU has it.
            Op::Line { plan, .. } => {
                lines.push(match &plan {
                    LineOp::Ridge(plan) => plan.line.clone(),
                    LineOp::Range(plan) => plan.line.clone(),
                    LineOp::Hotspot(plan) => plan.line.clone(),
                    LineOp::Trench(plan) => plan.line.clone(),
                });
                match plan {
                    LineOp::Ridge(plan) => map.ridge(&plan),
                    LineOp::Range(plan) => map.range(&plan),
                    LineOp::Hotspot(plan) => map.hotspot(&plan),
                    LineOp::Trench(plan) => map.trench(&plan),
                };
            }
            Op::Channels(channels) => map.set_channels(Some(channels)),
            Op::Window(window) => map.set_window(window),
            // The app copies the texels of the GPU to its heightmap now. A
            // later change is a copy of that heightmap.
            Op::Readback { .. } => break,
            Op::BeginStroke
            | Op::LayerChannels(_)
            | Op::UploadLevel { .. }
            | Op::ReleaseTile { .. } => {}
        }
    }
    if fill {
        map.fill_coast_holes();
    }
    map.end_stroke();
    Replay { map, lines }
}

/// The difference between two heightmaps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Difference {
    /// The count of the texels that differ by more than the tolerance.
    pub wrong: usize,
    /// The largest difference of a texel, in levels.
    pub largest: u16,
}

impl Difference {
    /// Adds the texels of two rows of the same length.
    pub fn add(&mut self, a: &[u16], b: &[u16], tolerance: u16) {
        if a == b {
            return;
        }
        for (a, b) in a.iter().zip(b) {
            let by = a.abs_diff(*b);
            self.largest = self.largest.max(by);
            self.wrong += usize::from(by > tolerance);
        }
    }
}

/// The face and the texels of each tile that holds memory in one of the two
/// heightmaps.
fn tiles(a: &Heightmap, b: &Heightmap) -> Vec<(usize, TexelRect)> {
    let mut rects: Vec<_> = a.allocated_rects().chain(b.allocated_rects()).collect();
    rects.sort_unstable_by_key(|(face, r)| (*face, r.y0, r.x0));
    rects.dedup();
    rects
}

/// Compares two heightmaps.
pub fn difference(a: &Heightmap, b: &Heightmap, tolerance: u16) -> Difference {
    let mut found = Difference::default();
    if a.face_size() != b.face_size() || a.base() != b.base() {
        let texels = 6 * a.face_size() * a.face_size();
        return Difference {
            wrong: texels,
            largest: a.base().abs_diff(b.base()),
        };
    }
    for (face, rect) in tiles(a, b) {
        let (mut left, mut right) = (Vec::new(), Vec::new());
        a.read_rect(face, rect, &mut left);
        b.read_rect(face, rect, &mut right);
        found.add(&left, &right, tolerance);
    }
    found
}

/// The face, the column, and the row of each texel that differs.
pub fn changed(a: &Heightmap, b: &Heightmap) -> Vec<(usize, usize, usize)> {
    let mut texels = Vec::new();
    for (face, rect) in tiles(a, b) {
        let (mut left, mut right) = (Vec::new(), Vec::new());
        a.read_rect(face, rect, &mut left);
        b.read_rect(face, rect, &mut right);
        if left == right {
            continue;
        }
        let width = rect.x1 - rect.x0;
        for (i, (a, b)) in left.iter().zip(&right).enumerate() {
            if a != b {
                texels.push((face, rect.x0 + i % width, rect.y0 + i / width));
            }
        }
    }
    texels
}
