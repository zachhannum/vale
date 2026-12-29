//! The undo and the redo of the globe.

use vale_globe::gpu::Op;
use vale_terrain::Mode;

use super::math::V3;
use super::mountains::Step as MountainStep;
use super::{BrushLine, Globe};

impl Globe {
    /// True while a stroke, a stroke test, or an import is not complete,
    /// texels wait for the full heightmap on the GPU, or the brush waits for
    /// another raster layer.
    pub fn busy(&self) -> bool {
        self.pending.is_some()
            || self.test_wanted.is_some()
            || self.stroke.is_some()
            || !self.inputs.is_empty()
            || self.test.is_some()
            || self.uploading()
            || self.import.is_some()
            || self.fitting.is_some()
    }

    /// Records the changes that go to the brush heightmap on the GPU.
    pub fn start_recording(&self) {
        self.link.start_recording();
    }

    /// Ends the recording, and returns its changes.
    pub fn take_recording(&self) -> Vec<Op> {
        self.link.take_recording()
    }

    /// True after the GPU failed. The brush does not paint then.
    pub fn gpu_failed(&self) -> bool {
        self.gpu_failed || self.link.gpu_failed()
    }

    /// The count of the strokes and the imports that changed the heightmap.
    pub fn edits(&self) -> u64 {
        self.edits
    }

    /// With `false`, the heightmap keeps no undo and redo steps, because
    /// the project file keeps them.
    pub fn set_memory_undo(&mut self, on: bool) {
        if self.memory_undo != on {
            self.memory_undo = on;
            self.map.set_undo_steps(on);
            for map in self.layers.iter_mut().filter_map(|l| l.full.as_mut()) {
                map.set_undo_steps(on);
            }
        }
    }

    /// True if the floor or the ceiling of the brush locks the ground at a
    /// point.
    pub fn locked(&self, dir: V3) -> bool {
        self.brush.locks(self.map.sample(dir))
    }

    /// True if an undo can put back the heightmap from before the last
    /// stroke, or change or discard the held stroke.
    pub fn can_undo(&self) -> bool {
        if let Some((undo, _, _)) = self.area_steps() {
            return undo;
        }
        self.holding().is_some() || (!self.busy() && self.map.can_undo())
    }

    /// Whether the held area of the Mountains, Island, Compress, or Tilt mode, or
    /// the held basin, can take back a stroke, whether it can paint one again, and its number of
    /// strokes. `None` if no area is held.
    fn area_steps(&self) -> Option<(bool, bool, usize)> {
        let active = self.stroke.as_ref()?;
        match self.holding()? {
            Mode::Mountains | Mode::Island | Mode::Compress | Mode::Tilt => {
                let mountains = active.mountains.as_ref()?;
                let idle = mountains.done && !mountains.rebuild;
                let strokes = mountains.history.len();
                Some((
                    idle && strokes > 0,
                    idle && !mountains.redo.is_empty(),
                    strokes,
                ))
            }
            Mode::Basin => {
                let basin = active.basin.as_ref()?;
                let strokes = basin.history.len();
                Some((strokes > 0, !basin.redo.is_empty(), strokes))
            }
            _ => None,
        }
    }

    /// Takes back the last stroke of the held area, or paints the stroke
    /// that the last undo took back again. The heightmap and its undo steps
    /// do not change.
    fn area_step(&mut self, step: MountainStep) {
        let (km, seed) = (self.world_km, self.world_seed);
        let Some(active) = self.stroke.as_mut() else {
            return;
        };
        if let Some(basin) = &mut active.basin {
            basin.step(step == MountainStep::Undo);
            return;
        }
        let Some(mountains) = &mut active.mountains else {
            return;
        };
        let Some(anchor) = mountains.paint.anchor else {
            return;
        };
        let moved = match step {
            MountainStep::Undo => (mountains.history.pop()).map(|a| mountains.redo.push(a)),
            _ => (mountains.redo.pop()).map(|a| mountains.history.push(a)),
        };
        if moved.is_none() {
            return;
        }
        let area = mountains.history.last().cloned().unwrap_or_default();
        mountains.paint.reset(area);
        (mountains.last, mountains.done) = (true, false);
        let settings = mountains.area(&self.brush, Vec::new(), anchor, km, seed);
        self.mountaineer.request(Some(settings), step);
    }

    /// Takes the last fracture zone away from a held ocean ridge, discards
    /// another held stroke, or puts back the heightmap from before the last
    /// stroke.
    pub fn undo(&mut self) -> bool {
        if self.holding() == Some(Mode::OceanRidge)
            && let Some(ridge) = self.stroke.as_mut().and_then(|a| a.ridge.as_mut())
            && let BrushLine::Ridge(line) = &mut ridge.line
            && line.pop_guide()
        {
            ridge.resend();
            return true;
        }
        // An undo of the first stroke of a held area discards it.
        if let Some((undo, _, strokes)) = self.area_steps()
            && (!undo || strokes > 1)
        {
            if undo {
                self.area_step(MountainStep::Undo);
            }
            return undo;
        }
        if self.holding().is_some() {
            self.discard_held();
            return true;
        }
        self.can_undo() && self.map.undo()
    }

    pub fn can_redo(&self) -> bool {
        if let Some((_, redo, _)) = self.area_steps() {
            return redo;
        }
        !self.busy() && self.map.can_redo()
    }

    /// Puts back the last stroke that `undo` took away, or paints the last
    /// stroke of a held area that an undo took back again.
    pub fn redo(&mut self) -> bool {
        if let Some((_, redo, _)) = self.area_steps() {
            if redo {
                self.area_step(MountainStep::Redo);
            }
            return redo;
        }
        self.can_redo() && self.map.redo()
    }
}
