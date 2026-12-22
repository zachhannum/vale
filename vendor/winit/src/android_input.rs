//! The rules that turn the input of Android into winit events. They are in
//! a module of all platforms, so a test on a computer can run them.

use crate::event::Force;

/// The force of a touch. Only a stylus has one, as on iOS, so an app can
/// tell a pen from a finger. Android gives a pressure for a finger too.
pub fn touch_force(stylus: bool, pressure: f32) -> Option<Force> {
    stylus.then(|| Force::Normalized(f64::from(pressure)))
}
