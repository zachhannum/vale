//! The input of the Android build on a tablet.

use crate::*;

/// An Android tablet: the device can have a pen, and no pen queue tells a
/// pen from a finger.
fn tablet() -> Pad {
    let h = pad((1280.0, 800.0));
    assert!(!h.state().globe.nav.no_pen);
    h
}

#[test]
fn a_pinch_zooms_the_globe_and_the_flat_view_on_an_android_tablet() {
    let mut h = tablet();
    let zoom = h.state().globe.view.zoom;
    pinch(&mut h, 1);
    let after = h.state().globe.view.zoom;
    assert!((after / zoom - 2.0).abs() < 0.05, "globe: {after}");

    h.state_mut().globe.world_view = vale_app::globe::WorldView::Flat;
    h.run_steps(2);
    let zoom = h.state().globe.flat.zoom;
    pinch(&mut h, 1);
    let after = h.state().globe.flat.zoom;
    assert!((after / zoom - 2.0).abs() < 0.05, "flat: {after}");
}

#[test]
fn a_stylus_has_its_pressure_and_a_finger_has_no_force() {
    use winit::android_input::touch_force;
    use winit::event::Force;
    assert_eq!(touch_force(true, 0.5), Some(Force::Normalized(0.5)));
    assert_eq!(touch_force(false, 0.5), None);
}

/// Android can change the configuration before it gives the first surface.
#[test]
fn an_event_of_the_window_does_not_reach_the_app_before_the_window() {
    use winit::android_input::WindowGate;
    use winit::event::{Event, StartCause, WindowEvent};
    let focused = Event::<()>::WindowEvent {
        window_id: winit::window::WindowId::dummy(),
        event: WindowEvent::Focused(true),
    };
    let mut gate = WindowGate::default();
    assert!(gate.lets_through(&Event::<()>::NewEvents(StartCause::Init)));
    assert!(!gate.lets_through(&focused));
    assert!(gate.lets_through(&Event::<()>::Resumed));
    assert!(gate.lets_through(&focused));
    // The window stays open for the app while it has no surface.
    assert!(gate.lets_through(&Event::<()>::Suspended));
    assert!(gate.lets_through(&focused));
}
