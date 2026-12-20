//! The measure tool in the atlas.

use crate::*;

#[test]
fn the_measure_card_acts_on_the_path_in_the_atlas() {
    let mut h = measure_pad(1);
    // With no points, the readout is the readout of the page.
    assert_eq!(h.state().measure_readout(), None);
    for (x, y) in [(0.3, 0.3), (0.7, 0.35), (0.5, 0.7)] {
        let at = in_box(&h, 0, x, y);
        tap_with(&mut h, at, Input::Finger);
    }
    let rects = h.state().pad.rects.unwrap();
    let card = rects.brush.unwrap_or(rects.tools);
    for name in [SNAP, CLEAR_PATH, "Brush settings"] {
        let rect = control(&h, name).unwrap_or_else(|| panic!("{name}"));
        assert!(card.contains_rect(rect), "{name}");
    }
    for name in ["Close path", "Remove point"] {
        assert!(control(&h, name).is_none(), "{name}");
    }
    tap(&mut h, CLEAR_PATH);
    assert!(h.state().measure.is_empty());
    quick_tap(&mut h, SNAP);
    assert!(h.state().globe.snap.on);
    tap(&mut h, "Brush settings");
    assert!(h.state().pad.is_open(Panel::Brush));
    assert!(h.query_by_label(SNAP_HINT).is_some());
    for name in [SNAPPING, SNAP_DISTANCE] {
        assert!(control(&h, name).is_none(), "{name}");
    }
    check_controls(&h, "Atlas with the Brush panel");
    // A long press on Snap opens the Snap panel and keeps Snapping on.
    long_press(&mut h, SNAP);
    assert!(h.state().pad.is_open(Panel::Snap));
    assert!(h.state().globe.snap.on);
    check_atlas_snap_panel(&h, "Atlas with the Snap panel");
}
