//! The measure of the Time model button and the run of the open world.

use isotherm_app::app::{IsothermApp, Layout};
use isotherm_app::bench;

#[test]
fn no_run_starts_during_a_measure() {
    let mut app = IsothermApp::sample(Layout::Pad).unwrap();
    assert!(!app.has_run());
    let (send, wait) = std::sync::mpsc::channel::<()>();
    let measure = bench::spawn(move || {
        let _ = wait.recv();
    });
    assert!(bench::busy());
    app.start_run();
    assert!(!app.has_run());
    send.send(()).unwrap();
    measure.join().unwrap();
    assert!(!bench::busy());
    app.start_run();
    assert!(app.has_run());
}
