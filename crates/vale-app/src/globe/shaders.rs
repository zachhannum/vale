//! The waits for the shaders that the globe and the brushes need.

use std::time::{Duration, Instant};

use vale_globe::gpu::{CompileState, Link};
use vale_terrain::Mode;

use super::Globe;

/// The default of `Globe::compile_show`.
pub(super) const COMPILE_SHOW: Duration = Duration::from_millis(500);

/// The time that the failure of a brush shows.
const FAILURE_SHOW: Duration = Duration::from_secs(4);

/// What a card on the globe tells about the shaders, or about a stroke that
/// did not start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CompileCard {
    /// The shaders of the view compile.
    Globe,
    GlobeFailed,
    /// The user tried to paint, and the shaders of the brush compile.
    Brush,
    BrushFailed,
    /// The list of the types of rock of the layer has no room for the set of
    /// the brush, so the stroke did not start.
    RockFull,
}

/// A press with a brush whose shaders were not ready.
#[derive(Clone, Copy, Debug)]
pub(super) struct Attempt {
    mode: Mode,
    /// The time of the press, or of the failure after it.
    at: Instant,
    failed: bool,
}

fn waits(state: CompileState) -> bool {
    matches!(state, CompileState::Compiling { .. } | CompileState::Failed)
}

impl Globe {
    /// True if a press cannot paint now, because the shaders of the view or
    /// of the brush are not ready, or because the layer has no room for the
    /// rock set. It asks for the shaders of the brush, and keeps the press for
    /// the card.
    pub(super) fn refuse_brush(&mut self) -> bool {
        let mode = self.brush.mode;
        let brush = self.link.brush_state(mode);
        if matches!(brush, CompileState::Compiling { .. }) {
            self.link.request_brush(mode);
        }
        self.attempt = waits(brush).then(|| Attempt {
            mode,
            at: Instant::now(),
            failed: brush == CompileState::Failed,
        });
        if waits(brush) || waits(self.link.view_state()) {
            return true;
        }
        let full = self.rock_is_full();
        self.rock_full = full.then(|| (mode, Instant::now()));
        full
    }

    /// Whether the brush lays rock layers that have no room in the list of the
    /// types of the layer.
    fn rock_is_full(&self) -> bool {
        let Some(rock) = self.map.rock().filter(|_| self.brushing()) else {
            return false;
        };
        let mut rock = rock.clone();
        let room = match self.brush.strata_shape() {
            Some(shape) => (self.strata_rock).make_room(&mut rock, shape, self.world_seed),
            None if self.brush.mode == Mode::Folds => rock.make_room(&self.folds_rock),
            None => Ok(()),
        };
        room.is_err()
    }

    /// The card that the canvas shows now, and the time after which it can
    /// change with no other event.
    pub fn compile_card(&mut self) -> (Option<CompileCard>, Option<Duration>) {
        // The card of a wait, or the rest of the time before it.
        let show = self.compile_show;
        let after_wait = |since: Instant, card| match show.checked_sub(since.elapsed()) {
            Some(rest) if !rest.is_zero() => (None, Some(rest)),
            _ => (Some(card), None),
        };
        if let Some(attempt) = self.attempt
            && (!self.brushing() || self.brush.mode != attempt.mode)
        {
            self.attempt = None;
        }
        match self.link.view_state() {
            CompileState::Failed => return (Some(CompileCard::GlobeFailed), None),
            CompileState::Compiling { since } => {
                return after_wait(since, CompileCard::Globe);
            }
            CompileState::Ready | CompileState::Off => {}
        }
        if let Some((mode, at)) = self.rock_full {
            let rest = FAILURE_SHOW.saturating_sub(at.elapsed());
            if self.brushing() && self.brush.mode == mode && !rest.is_zero() {
                return (Some(CompileCard::RockFull), Some(rest));
            }
            self.rock_full = None;
        }
        let Some(attempt) = &mut self.attempt else {
            return (None, None);
        };
        match self.link.brush_state(attempt.mode) {
            CompileState::Compiling { since } => {
                return after_wait(since, CompileCard::Brush);
            }
            CompileState::Failed => {
                if !attempt.failed {
                    (attempt.at, attempt.failed) = (Instant::now(), true);
                }
                let rest = FAILURE_SHOW.saturating_sub(attempt.at.elapsed());
                if !rest.is_zero() {
                    return (Some(CompileCard::BrushFailed), Some(rest));
                }
            }
            CompileState::Ready | CompileState::Off => {}
        }
        self.attempt = None;
        (None, None)
    }

    /// Compiles the shaders of these modes next. True while one of them
    /// compiles.
    pub(super) fn wait_for_brushes(&self, modes: impl IntoIterator<Item = Mode>) -> bool {
        let compiles = |&mode: &Mode| {
            let state = self.link.brush_state(mode);
            matches!(state, CompileState::Compiling { .. })
        };
        let waits: Vec<Mode> = modes.into_iter().filter(compiles).collect();
        for &mode in &waits {
            self.link.request_brush(mode);
        }
        !waits.is_empty()
    }

    pub fn brush_shaders(&self, mode: Mode) -> CompileState {
        self.link.brush_state(mode)
    }

    /// Compiles the shaders of a brush next.
    pub fn request_brush(&self, mode: Mode) {
        self.link.request_brush(mode);
    }

    /// True when a capture of a frame does not wait for its shaders.
    pub fn captures_ready(&self) -> bool {
        self.link.captures_ready()
    }

    /// Sets a function that asks for a new frame after a compile.
    pub fn set_wake(&self, wake: Box<dyn Fn() + Send + Sync>) {
        self.link.set_wake(wake);
    }

    #[doc(hidden)]
    pub fn link_for_test(&self) -> &Link {
        &self.link
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::globe::Tool;

    fn compiling(since: Instant) -> Option<CompileState> {
        Some(CompileState::Compiling { since })
    }

    fn globe() -> Globe {
        let mut globe = Globe::with_face_size(16);
        globe.tool = Tool::Brush;
        globe
    }

    #[test]
    fn with_no_renderer_a_press_starts_a_stroke_and_no_card_shows() {
        let mut globe = globe();
        globe.pen_down();
        assert_eq!((globe.refused, globe.inputs.len()), (false, 1));
        assert_eq!(globe.compile_card(), (None, None));
    }

    #[test]
    fn a_failure_of_a_brush_shows_for_a_time_after_the_press_or_the_failure() {
        let mut globe = globe();
        let long_ago = Instant::now() - FAILURE_SHOW - Duration::from_secs(1);
        globe.link.set_brush_state_for_test(compiling(long_ago));
        globe.pen_down();
        assert_eq!(globe.compile_card(), (Some(CompileCard::Brush), None));
        // The failure comes a long time after the press.
        globe.attempt.as_mut().unwrap().at = long_ago;
        globe
            .link
            .set_brush_state_for_test(Some(CompileState::Failed));
        let (card, rest) = globe.compile_card();
        assert_eq!(card, Some(CompileCard::BrushFailed));
        assert!(rest.unwrap() > FAILURE_SHOW - Duration::from_secs(1));
        globe.attempt.as_mut().unwrap().at = long_ago;
        assert_eq!(globe.compile_card(), (None, None));

        globe.pen_up();
        globe.pen_down();
        assert_eq!(globe.compile_card().0, Some(CompileCard::BrushFailed));
        assert!(globe.inputs.is_empty());
    }

    #[test]
    fn a_card_shows_after_compile_show() {
        let mut globe = globe();
        let since = Instant::now();
        globe.link.set_view_state_for_test(compiling(since));
        let (card, rest) = globe.compile_card();
        assert_eq!(card, None);
        assert!(rest.unwrap() <= COMPILE_SHOW);
        globe.compile_show = Duration::ZERO;
        assert_eq!(globe.compile_card(), (Some(CompileCard::Globe), None));
    }

    #[test]
    fn a_stroke_test_waits_for_its_brushes() {
        let mut globe = globe();
        globe.format = Some(eframe::egui_wgpu::wgpu::TextureFormat::Rgba8Unorm);
        globe
            .link
            .set_brush_state_for_test(compiling(Instant::now()));
        globe.start_stroke_test(crate::globe::stroke_test::Kind::Ridge);
        for _ in 0..3 {
            globe.advance(Instant::now());
        }
        assert!(globe.busy() && globe.strokes == 0);
        globe
            .link
            .set_brush_state_for_test(Some(CompileState::Ready));
        for _ in 0..3 {
            globe.advance(Instant::now());
        }
        assert_eq!(globe.strokes, 1);
    }
}
