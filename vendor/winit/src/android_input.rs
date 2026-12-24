//! The rules that turn the input of Android into winit events. They are in
//! a module of all platforms, so a test on a computer can run them.

use crate::event::{Event, Force};

/// The force of a touch. Only a stylus has one, as on iOS, so an app can
/// tell a pen from a finger. Android gives a pressure for a finger too.
pub fn touch_force(stylus: bool, pressure: f32) -> Option<Force> {
    stylus.then(|| Force::Normalized(f64::from(pressure)))
}

/// Holds back the events of the window until the app can have a window.
/// Android can change the configuration or the focus before it gives the
/// first surface. An app makes its window at the first `Resumed`, and eframe
/// quits when it gets an event for a window that it does not have.
#[derive(Clone, Copy, Debug, Default)]
pub struct WindowGate {
    open: bool,
}

impl WindowGate {
    /// Tells if the app gets `event`.
    pub fn lets_through<T>(&mut self, event: &Event<T>) -> bool {
        self.open |= matches!(event, Event::Resumed);
        self.open || !matches!(event, Event::WindowEvent { .. })
    }
}
