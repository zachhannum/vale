//! The flow style of the rivers: the windows of the water on the GPU, and the
//! fade from one to the next.

use std::sync::Arc;
use std::time::{Duration, Instant};

use vale_globe::gpu::WATER_SLOTS;
use vale_terrain::{SMALLEST_RIVER, WaterWindow, Window};

/// The time of a fade.
const FADE: Duration = Duration::from_millis(200);

/// The logarithms of the discharge where a river has the full color and the
/// full width. The unit is the water of one cell.
const FULL_COLOR: f32 = 7.4;
const FULL_WIDTH: f32 = 14.0;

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

    /// The numbers of the shader: the windows of the slots, and the look.
    /// `pixels` is the number of pixels of one point.
    pub fn uniforms(&self, pixels: f32) -> ([[f32; 4]; WATER_SLOTS], [f32; 4]) {
        let slot = |window: Option<Window>| match window {
            Some(w) => [w.x0 as f32, w.y0 as f32, w.cell as f32, w.face as f32 + 1.0],
            None => [0.0; 4],
        };
        let second = if self.current == 1 {
            self.part
        } else {
            1.0 - self.part
        };
        let scale = |full: f32| 1.0 / (full - SMALLEST_RIVER);
        let look = [second, pixels, scale(FULL_COLOR), scale(FULL_WIDTH)];
        (self.slots.map(slot), look)
    }
}

#[cfg(test)]
mod tests {
    use vale_terrain::{CoarseHeights, FlowMap, WINDOW_CELLS, WindowHeights, window_water};

    use super::*;

    fn water(cell: usize) -> Picture {
        let window = Window::centered([1.0, 0.0, 0.0], 8192, cell, WINDOW_CELLS);
        let ground = |_| 40_000;
        let global = FlowMap::new(&CoarseHeights::from_fn(16, ground));
        let water = window_water(&WindowHeights::from_fn(window, ground), &global, None);
        water.map(Arc::new)
    }

    /// The part of a slot in the picture.
    fn part(view: &FlowView, slot: usize) -> f32 {
        let (_, look) = view.uniforms(1.0);
        [1.0 - look[0], look[0]][slot]
    }

    #[test]
    fn a_change_starts_with_the_old_picture_and_ends_with_the_new_one() {
        let start = Instant::now();
        let mut view = FlowView::default();
        view.show(water(1));
        let (slot, _) = view.step(start, false).unwrap();
        assert_eq!((part(&view, slot), view.fading()), (0.0, true));
        view.step(start + FADE / 2, false);
        assert!(part(&view, slot) > 0.0 && part(&view, slot) < 1.0);
        view.step(start + FADE, false);
        assert_eq!((part(&view, slot), view.fading()), (1.0, false));
        // The lines come back in the same way.
        view.show(None);
        assert!(view.step(start + FADE, false).is_none());
        assert_eq!((part(&view, slot), view.fading()), (1.0, true));
        view.step(start + 2 * FADE, false);
        assert_eq!((view.window(), view.fading()), (None, false));
    }

    #[test]
    fn a_new_picture_waits_for_the_end_of_the_fade() {
        let start = Instant::now();
        let mut view = FlowView::default();
        view.show(water(1));
        view.step(start, false);
        view.show(water(2));
        view.show(water(4));
        assert!(view.step(start + FADE / 2, false).is_none());
        assert_eq!(view.window().unwrap().cell, 1);
        // The newest one comes next.
        let (_, next) = view.step(start + FADE, false).unwrap();
        assert_eq!(next.window().cell, 4);
    }

    #[test]
    fn a_picture_at_once_has_no_fade() {
        let mut view = FlowView::default();
        view.show(water(1));
        let (slot, _) = view.step(Instant::now(), true).unwrap();
        assert_eq!((part(&view, slot), view.fading()), (1.0, false));
    }
}
