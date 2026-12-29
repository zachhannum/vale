//! The flow style of the rivers: the windows of the water on the GPU, and the
//! fade from one to the next.

use std::sync::Arc;
use std::time::{Duration, Instant};

use vale_globe::gpu::WATER_SLOTS;
use vale_terrain::{WaterWindow, Window};

/// The time of a fade.
const FADE: Duration = Duration::from_millis(200);

/// The logarithm of the discharge where a river starts to show, and the
/// logarithm where it has the full color. The unit is the water of one cell.
const SHOWS_FROM: f32 = 3.8;
const SHOWS_FULL: f32 = 7.4;

/// The water of one window, or `None` for the lines.
type Picture = Option<Arc<WaterWindow>>;

/// The picture goes from one slot to the other, so a change does not flash.
/// A slot with no window shows the lines.
#[derive(Default)]
pub struct FlowView {
    /// The rivers of the layer that the brush paints have the flow style.
    pub on: bool,
    slots: [Option<Window>; WATER_SLOTS],
    /// The slot that shows after the fade.
    current: usize,
    /// The start of the fade that runs.
    start: Option<Instant>,
    /// The part of the slot `current` in the picture.
    part: f32,
    /// The newest picture that waits for the end of the fade.
    next: Option<Picture>,
}

impl FlowView {
    /// Shows `picture` after the fade that runs.
    pub fn show(&mut self, picture: Picture) {
        self.next = Some(picture);
    }

    /// Goes on with the fade. Returns the water that the GPU needs, with its
    /// slot. With `at_once`, a change has no fade.
    pub fn step(&mut self, now: Instant, at_once: bool) -> Option<(usize, Arc<WaterWindow>)> {
        if let Some(start) = self.start {
            let time = now.saturating_duration_since(start).as_secs_f32() / FADE.as_secs_f32();
            self.part = eframe::egui::emath::easing::cubic_out(time.min(1.0));
            if time < 1.0 && !at_once {
                return None;
            }
            self.end_fade();
        }
        let next = self.next.take()?;
        if next.is_none() && self.slots[self.current].is_none() {
            return None;
        }
        self.current = 1 - self.current;
        self.slots[self.current] = next.as_ref().map(|water| water.window());
        self.start = Some(now);
        self.part = 0.0;
        if at_once {
            self.end_fade();
        }
        next.map(|water| (self.current, water))
    }

    fn end_fade(&mut self) {
        self.start = None;
        self.part = 1.0;
        self.slots[1 - self.current] = None;
    }

    /// A fade runs or waits.
    pub fn fading(&self) -> bool {
        self.start.is_some() || self.next.is_some()
    }

    /// The window that the picture has after the fade.
    pub fn window(&self) -> Option<Window> {
        self.slots[self.current]
    }

    /// The numbers of the shader: the windows of the slots, and the look for
    /// rivers that are `width` times as wide.
    pub fn uniforms(&self, width: f32) -> ([[f32; 4]; WATER_SLOTS], [f32; 4]) {
        let slot = |window: Option<Window>| match window {
            Some(w) => [w.x0 as f32, w.y0 as f32, w.cell as f32, w.face as f32 + 1.0],
            None => [0.0; 4],
        };
        let second = if self.current == 1 {
            self.part
        } else {
            1.0 - self.part
        };
        let scale = 1.0 / (SHOWS_FULL - SHOWS_FROM);
        (self.slots.map(slot), [second, SHOWS_FROM, scale, width])
    }
}
