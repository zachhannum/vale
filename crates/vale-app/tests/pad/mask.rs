//! The mask page of a layer.

use crate::*;

#[test]
fn the_mask_page_sets_and_clears_the_mask_of_a_layer() {
    use vale_app::ui::pad::rules::{MASK, MASK_MAX, MASK_OFFSET, NO_MASK};
    use vale_style::Mask;
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        let rivers = vector(&h, "Rivers");
        let height = vector(&h, "Height");
        let land = vector(&h, "Land");
        let mask = |h: &Pad| h.state().doc.entry(rivers).unwrap().style.style.mask;
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Rivers");
        scroll_to_control(&mut h, MASK);
        tap(&mut h, MASK);
        assert_eq!(h.state().pad.page, Some(Page::Mask), "{what}");

        // A tap on the height layer sets its land.
        tap(&mut h, "Height");
        save_frames(&mut h);
        assert_eq!(mask(&h), Some(Mask::land(height)), "{what}");
        type_scrolled_keys(&mut h, MASK_MAX, "500");
        save_frames(&mut h);
        let shore = Mask::Raster {
            layer: height,
            min: Some(0.0),
            max: Some(500.0),
            offset: 0.0,
        };
        assert_eq!(mask(&h), Some(shore), "{what}");
        set_number(&mut h, MASK_OFFSET, "-1.5");
        save_frames(&mut h);
        let shore = Mask::Raster {
            layer: height,
            min: Some(0.0),
            max: Some(500.0),
            offset: -1.5,
        };
        assert_eq!(mask(&h), Some(shore), "{what}");

        scroll_to_control(&mut h, "Land");
        tap(&mut h, "Land");
        save_frames(&mut h);
        assert_eq!(mask(&h), Some(Mask::Polygons { layer: land }), "{what}");
        scroll_to_control(&mut h, NO_MASK);
        tap(&mut h, NO_MASK);
        save_frames(&mut h);
        assert_eq!(mask(&h), None, "{what}");

        tap(&mut h, "Undo");
        assert_eq!(mask(&h), Some(Mask::Polygons { layer: land }), "{what}");
    }
}

#[test]
fn a_new_raster_mask_keeps_the_offset_of_the_raster_mask_before_it() {
    use vale_app::ui::pad::rules::keep_offset;
    use vale_store::LayerId;
    use vale_style::Mask;
    let before = Mask::Raster {
        layer: LayerId(1),
        min: Some(0.0),
        max: None,
        offset: -1.0,
    };
    let kept = keep_offset(Mask::land(LayerId(2)), Some(before));
    let want = Mask::Raster {
        layer: LayerId(2),
        min: Some(0.0),
        max: None,
        offset: -1.0,
    };
    assert_eq!(kept, want);
    let polygons = Mask::Polygons { layer: LayerId(3) };
    assert_eq!(keep_offset(polygons, Some(before)), polygons);
    assert_eq!(
        keep_offset(Mask::land(LayerId(2)), None),
        Mask::land(LayerId(2))
    );
}

#[test]
fn the_mask_page_lists_the_point_layers() {
    use vale_app::ui::pad::rules::{MARKERS_HINT, mask_choices};
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        open_mask_page(&mut h, "Rivers");
        scroll_to_control(&mut h, "Places");
        // The point layers come last, below the polygon layers.
        let places = control(&h, "Places").unwrap();
        let land = control(&h, "Land").unwrap();
        assert!(places.top() > land.bottom() + 20.0, "{what}");
        let choices = mask_choices(&h.state().doc, vector(&h, "Rivers"));
        let points: Vec<_> = choices.points.iter().map(|c| c.0.as_str()).collect();
        assert_eq!(points, ["Places"], "{what}");
        assert!(places.height() >= 44.0, "{what}: {places:?}");
        assert!(h.query_by_label(MARKERS_HINT).is_none(), "{what}");
        check_controls(&h, &format!("{what}: point layers"));
        screenshot::save(&mut h, &format!("pad-mask-points-{}", size.0));
    }
}

#[test]
fn a_tap_on_a_point_layer_sets_a_markers_mask_with_the_default_gap() {
    use vale_app::ui::pad::rules::{MARKERS_HINT, MASK_GAP};
    use vale_style::Mask;
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        let rivers = vector(&h, "Rivers");
        let places = vector(&h, "Places");
        open_mask_page(&mut h, "Rivers");
        scroll_to_control(&mut h, "Places");
        tap(&mut h, "Places");
        save_frames(&mut h);
        assert_eq!(mask_of(&h, rivers), Some(Mask::markers(places)), "{what}");
        let gap = Mask::DEFAULT_GAP;
        assert_eq!(
            mask_of(&h, rivers),
            Some(Mask::Markers { layer: places, gap })
        );
        scroll_to_control(&mut h, &format!("Increase {MASK_GAP}"));
        assert!(h.query_by_label(MARKERS_HINT).is_some(), "{what}");
        check_controls(&h, &format!("{what}: markers mask"));
        screenshot::save(&mut h, &format!("pad-mask-markers-{}", size.0));
    }
}

#[test]
fn a_point_layer_has_no_mask_row() {
    use vale_app::ui::pad::rules::{ADD_RULE, MASK};
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Places");
    scroll_to_control(&mut h, ADD_RULE);
    assert!(control(&h, MASK).is_none());
}

#[test]
fn removing_a_layer_removes_the_masks_that_name_it() {
    use vale_style::Mask;
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    let land = vector(&h, "Land");
    let doc = &mut h.state_mut().doc;
    doc.entry_mut(rivers).unwrap().style.style.mask = Some(Mask::Polygons { layer: land });
    assert!(doc.remove_layer(land));
    assert_eq!(doc.entry(rivers).unwrap().style.style.mask, None);
}
