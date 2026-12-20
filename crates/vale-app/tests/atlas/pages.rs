//! The pages, the page panel, and the page strip.

use crate::*;

#[test]
fn the_panel_of_the_page_sets_the_page_size() {
    let mut h = pad();
    let page = h.state().atlas.place.unwrap().rect;
    tap_with(&mut h, page.center(), Input::Finger);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Page);
    assert_eq!(readout_text(h.state()), "297 × 210 mm · 1 / 1");

    // A preset keeps the orientation.
    tap(&mut h, SIZE);
    tap(&mut h, "A3");
    let p = open_page(&h);
    assert_eq!((p.width_mm, p.height_mm), (420.0, 297.0));
    tap(&mut h, "Portrait");
    let p = open_page(&h);
    assert_eq!((p.width_mm, p.height_mm), (297.0, 420.0));

    // A free width, from the keypad.
    tap(&mut h, WIDTH);
    for key in ["3", "0", "5"] {
        tap(&mut h, &format!("{WIDTH} {key}"));
    }
    tap(&mut h, &format!("{WIDTH} Done"));
    let p = open_page(&h);
    assert_eq!((p.width_mm, p.height_mm), (305.0, 420.0));
    assert!(control(&h, SIZE).is_some());

    // The units of the page.
    tap(&mut h, "in");
    assert_eq!(open_page(&h).units, PageUnits::In);
    assert_eq!(readout_text(h.state()), "12.01 × 16.54 in · 1 / 1");
    tap(&mut h, HEIGHT);
    for key in ["1", "1"] {
        tap(&mut h, &format!("{HEIGHT} {key}"));
    }
    tap(&mut h, &format!("{HEIGHT} Done"));
    assert!((open_page(&h).height_mm - 279.4).abs() < 1e-9);
}

#[test]
fn the_page_panel_has_no_export_rows() {
    let mut h = inset_pad(BOARDS[0]);
    let at = screen(&h, Point::new(4.0, 50.0));
    tap_with(&mut h, at, Input::Finger);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Page);
    scroll_to(&mut h, ADD_PAGE);
    assert!(control(&h, ADD_PAGE).is_some());
    let names = &h.state().pad.controls;
    assert!(
        !names.iter().any(|c| c.name.starts_with("Export")),
        "{names:?}"
    );
}

fn ticked(h: &Pad) -> Vec<usize> {
    let selected = &export_form(h).selected;
    (0..selected.len()).filter(|&i| selected[i]).collect()
}

#[test]
fn a_hold_then_a_drag_selects_a_run_of_pages_and_a_quick_drag_scrolls() {
    let mut h = export_pad(8, 0);
    tap(&mut h, export_form::PAGE_CHOICES[1]);
    assert_eq!(ticked(&h), [0]);

    // A finger stays still on page 2, then moves to page 4.
    let from = control(&h, &page_name(1)).unwrap().center();
    let to = control(&h, &page_name(3)).unwrap().center();
    touch(&mut h, 1, egui::TouchPhase::Start, from, None);
    h.run_steps(8);
    for i in 1..=8 {
        let at = from.lerp(to, i as f32 / 8.0);
        touch(&mut h, 1, egui::TouchPhase::Move, at, None);
        h.step();
    }
    release(&mut h, to, Input::Finger);
    assert_eq!(ticked(&h), [0, 1, 2, 3]);
    assert_eq!(export_form(&h).pages, PagesMode::Range);
    assert_eq!(export_form(&h).range, "1–4");

    // A quick drag scrolls the strip and changes no tick.
    let before = control(&h, &page_name(3)).unwrap();
    let from = before.center();
    drag(&mut h, from, from - vec2(200.0, 0.0), Input::Finger);
    h.run_steps(10);
    let after = control(&h, &page_name(3)).unwrap();
    assert!(
        after.center().x < before.center().x - 100.0,
        "{before:?} {after:?}"
    );
    assert_eq!(ticked(&h), [0, 1, 2, 3]);
}

#[test]
fn a_tap_on_a_page_of_the_strip_ticks_or_clears_it() {
    let mut h = export_pad(3, 0);
    assert_eq!(ticked(&h), [0, 1, 2]);
    tap(&mut h, &page_name(1));
    assert_eq!(ticked(&h), [0, 2]);
    assert_eq!(export_form(&h).pages, PagesMode::Range);
    tap(&mut h, &page_name(1));
    assert_eq!(ticked(&h), [0, 1, 2]);
}

#[test]
fn the_strip_opens_centered_on_the_open_page() {
    let mut h = export_pad(9, 6);
    h.run_steps(2);
    let page = control(&h, &page_name(6)).unwrap();
    assert!(
        (page.center().x - BOARDS[0].0 / 2.0).abs() < 1.0,
        "{page:?}"
    );
    assert!(control(&h, &page_name(0)).is_none());
}

#[test]
fn the_range_field_ticks_the_pages_as_you_type_and_tidies_the_range_after() {
    let mut h = export_pad(6, 0);
    tap(&mut h, &page_name(2));
    assert_eq!(export_form(&h).range, "1–2, 4–6");
    // A page number past the last page gives the last page.
    type_text(&mut h, export_form::RANGE, "3-1, 9 ,x");
    assert_eq!(ticked(&h), [0, 1, 2, 5]);
    assert_eq!(export_form(&h).range, "3-1, 9 ,x");
    // Return takes the focus from the field.
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(export_form(&h).range, "1–3, 6");
    assert_eq!(export_form(&h).pages, PagesMode::Range);
}

#[test]
fn the_atlas_shows_the_page_with_its_true_proportions() {
    for size in BOARDS {
        let mut h = pad_with(state(), size);
        for (w, h_mm) in [(297.0, 210.0), (100.0, 400.0), (500.0, 120.0)] {
            let page = h.state().atlas.page;
            let atlas = &mut h.state_mut().doc.project.atlas;
            let record = atlas.page_mut(page).unwrap();
            (record.width_mm, record.height_mm) = (w, h_mm);
            h.run_steps(2);
            let rect = h.state().atlas.place.unwrap().rect;
            let want = w / h_mm;
            let got = f64::from(rect.width() / rect.height());
            assert!((got / want - 1.0).abs() < 0.005, "{size:?}: {got} {want}");
            let screen = Rect::from_min_size(Pos2::ZERO, size.into());
            assert!(screen.contains_rect(rect), "{size:?}");
        }
    }
}

#[test]
fn a_tap_opens_the_panel_of_a_frame_or_of_the_page() {
    let mut h = inset_pad(BOARDS[0]);
    let inset = frame(&h, 1).id;
    let main = frame(&h, 0).id;
    let page = h.state().atlas.place.unwrap().rect;
    tap_with(&mut h, page.left_center() - vec2(4.0, 0.0), Input::Finger);

    let at = middle(&h, 1);
    tap_with(&mut h, at, Input::Finger);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(inset));
    assert!(h.state().atlas.panel_rect.is_some());
    let shows = h.state().pad.shows(vale_app::ui::pad::Panel::Properties);
    assert!(shows && control(&h, SCALE).is_some());
    let at = middle(&h, 0);
    tap_with(&mut h, at, Input::Finger);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(main));

    // The margin of the page is outside the frames.
    let at = screen(&h, Point::new(4.0, 50.0));
    tap_with(&mut h, at, Input::Finger);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Page);
    assert!(h.state().atlas.panel_rect.is_some());
    scroll_to(&mut h, ADD_PAGE);
    assert!(control(&h, ADD_PAGE).is_some());
    assert!(control(&h, SCALE).is_none());
}

#[test]
fn a_page_pan_renders_no_tile_again_and_composes_nothing() {
    let mut h = inset_pad(BOARDS[0]);
    let at = margin(&h);
    pinch(&mut h, at, 100.0, 300.0, 0.0, Vec2::ZERO);
    tap(&mut h, "Move");
    settle(&mut h);
    let composes = h.state().atlas.composes;
    let from = margin(&h);
    let to = from - vec2(300.0, 200.0);
    drag(&mut h, from, to, Input::Finger);
    settle(&mut h);
    let renders = h.state().atlas.tile_renders();
    drag(&mut h, to, from, Input::Finger);
    settle(&mut h);
    assert_eq!(h.state().atlas.tile_renders(), renders);
    assert_eq!(h.state().atlas.composes, composes);
}

#[test]
fn a_page_pan_renders_only_the_tiles_that_come_into_view() {
    let mut h = inset_pad(BOARDS[0]);
    let at = margin(&h);
    pinch(&mut h, at, 100.0, 400.0, 0.0, Vec2::ZERO);
    tap(&mut h, "Move");
    settle(&mut h);
    let id = frame(&h, 0).id;
    let rows = u64::from(834 / vale_app::ui::frame_tiles::TILE + 4);
    let (renders, tiles) = (
        h.state().atlas.tile_renders(),
        h.state().atlas.tile_count() as u64,
    );
    // A pan of less than a tile moves the ring of tiles around the canvas
    // by one column at most: the map and the decorations of each row.
    let from = margin(&h);
    let to = from - vec2(400.0, 0.0);
    drag_steps(&mut h, from, to, Input::Finger, 8);
    let during = h.state().atlas.tile_renders() - renders;
    release(&mut h, to, Input::Finger);
    settle(&mut h);
    let added = h.state().atlas.tile_renders() - renders;
    assert_eq!(during, 0, "the ring holds the tiles that come into view");
    assert!(added <= 2 * rows, "{added}");
    assert!(added < tiles, "{added} {tiles}");
    assert_eq!(h.state().atlas.frame_paint(id).unwrap().blank, 0);
}

#[test]
fn the_panel_of_the_page_sets_the_resolution_and_the_pixel_preview() {
    let mut h = pad();
    let page = h.state().atlas.place.unwrap().rect;
    tap_with(&mut h, page.center(), Input::Finger);
    assert_eq!(open_page(&h).dpi, vale_store::DEFAULT_DPI);
    tap(&mut h, RESOLUTION);
    for key in ["1", "5", "0"] {
        tap(&mut h, &format!("{RESOLUTION} {key}"));
    }
    tap(&mut h, &format!("{RESOLUTION} Done"));
    assert_eq!(open_page(&h).dpi, 150);
    assert!(!h.state().atlas.pixel_preview);
    tap(&mut h, PIXEL_PREVIEW);
    assert!(h.state().atlas.pixel_preview);
}

#[test]
fn the_pixel_preview_draws_the_frames_at_the_resolution_of_the_page() {
    let mut h = zoomed_pad(3.0);
    let id = frame(&h, 0).id;
    let screen = place(&h).pixels_per_page_point(2.0);
    // 36 dots per inch are half a pixel in each page point.
    atlas::edit_page(h.state_mut(), |p| p.dpi = 36);
    assert!(screen > 0.5, "{screen}");
    h.state_mut().atlas.pixel_preview = true;
    settle(&mut h);
    let painted = h.state().atlas.frame_paint(id).unwrap();
    assert_eq!((painted.scales.clone(), painted.blank), (vec![0.5], 0));

    // A page with more pixels than the screen shows at the scale of the screen.
    atlas::edit_page(h.state_mut(), |p| p.dpi = 1200);
    settle(&mut h);
    let painted = h.state().atlas.frame_paint(id).unwrap();
    assert_eq!(painted.scales, vec![screen]);

    atlas::edit_page(h.state_mut(), |p| p.dpi = 36);
    h.state_mut().atlas.pixel_preview = false;
    settle(&mut h);
    let painted = h.state().atlas.frame_paint(id).unwrap();
    assert_eq!(painted.scales, vec![screen]);
}

#[test]
fn the_panel_of_the_page_adds_a_page_and_deletes_the_open_page() {
    let mut h = inset_pad(BOARDS[0]);
    let at = screen(&h, Point::new(4.0, 50.0));
    tap_with(&mut h, at, Input::Finger);
    scroll_to(&mut h, ADD_PAGE);
    assert!(control(&h, DELETE_PAGE).is_none());
    tap(&mut h, ADD_PAGE);
    let atlas = &h.state().doc.project.atlas;
    assert_eq!(atlas.pages.len(), 2);
    assert_eq!(h.state().atlas.page, atlas.pages[1].id);
    assert!(atlas.pages[1].frames.is_empty());
    assert_eq!(h.state().atlas.selection, AtlasSelection::Page);
    assert_eq!(readout_text(h.state()), "297 × 210 mm · 2 / 2");
    scroll_to(&mut h, DELETE_PAGE);
    tap(&mut h, DELETE_PAGE);
    let atlas = &h.state().doc.project.atlas;
    assert_eq!(atlas.pages.len(), 1);
    assert_eq!(h.state().atlas.page, atlas.pages[0].id);
    assert_eq!(atlas.pages[0].frames.len(), 2);
}

#[test]
fn the_context_strip_deletes_the_frame_and_undo_brings_it_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    add_frame(&mut h);
    tap(&mut h, POLYGON);
    h.state_mut().save_waiting().unwrap();
    let inset = frame(&h, 1);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(inset.id));

    assert!(control(&h, SNAP_TO_LAYOUT).is_some());
    assert!(control(&h, GRID).is_some());
    assert!(control(&h, DESELECT).is_some());
    screenshot::save(&mut h, "pad-atlas-frame-strip");
    tap(&mut h, DELETE_SELECTION);
    let page = open_page(&h);
    assert_eq!(page.frames.len(), 1);
    assert!(page.frames.iter().all(|f| f.id != inset.id));
    assert_eq!(h.state().atlas.selection, AtlasSelection::None);
    assert!(h.state().atlas.vertices.is_empty());
    assert!(!h.state().atlas.has_image(inset.id));
    // The panes of the frame stay, with their hints.
    assert!(h.state().pad.is_open(vale_app::ui::pad::Panel::Properties));
    assert!(control(&h, DELETE_SELECTION).is_none());
    assert!(control(&h, DESELECT).is_none());

    h.state_mut().save_waiting().unwrap();
    tap(&mut h, "Undo");
    let page = open_page(&h);
    assert_eq!(page.frames.len(), 2);
    assert_eq!(page.frames[1], inset);
}

#[test]
fn the_move_tool_strip_has_deselect() {
    let mut h = inset_pad(BOARDS[0]);
    let inset = frame(&h, 1).id;
    tap(&mut h, "Move");
    assert_eq!(h.state().atlas.tool, AtlasTool::Move);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(inset));
    assert!(control(&h, DESELECT).is_some());
    for name in [SNAP_TO_LAYOUT, DELETE_SELECTION, DELETE_VERTEX] {
        assert!(control(&h, name).is_none(), "{name}");
    }
    tap(&mut h, DESELECT);
    assert_eq!(h.state().atlas.selection, AtlasSelection::None);
    assert!(control(&h, DESELECT).is_none());
    assert_eq!(open_page(&h).frames.len(), 2);
}

#[test]
fn the_page_controls_go_to_the_previous_page_and_the_next_page() {
    let mut s = state();
    let atlas = &mut s.doc.project.atlas;
    let first = atlas.pages[0].id;
    let second = atlas.add_page(Some(first), 297.0, 210.0, PageUnits::Mm);
    let third = atlas.add_page(Some(second), 279.4, 215.9, PageUnits::In);
    atlas.page_mut(third).unwrap().name = "Vesperan".to_string();
    let mut h = pad_with(s, BOARDS[0]);
    assert_eq!(h.state().atlas.page, first);
    assert!(control(&h, PREVIOUS_PAGE).is_none());
    tap(&mut h, NEXT_PAGE);
    assert_eq!(h.state().atlas.page, second);
    tap(&mut h, NEXT_PAGE);
    assert_eq!(h.state().atlas.page, third);
    assert!(control(&h, NEXT_PAGE).is_none());
    assert_eq!(page_title(2, "Vesperan"), "Page 3 · Vesperan");
    assert_eq!(readout_text(h.state()), "11 × 8.5 in · 3 / 3");
    tap(&mut h, PREVIOUS_PAGE);
    assert_eq!(h.state().atlas.page, second);
    for size in BOARDS {
        let h = pad_with(state(), size);
        for name in [vale_app::ui::pad::PANELS, "Frame tool", "Move"] {
            assert!(control(&h, name).is_some(), "{size:?}: {name}");
        }
        check_controls(&h, "top row");
    }
}

#[test]
fn pages_and_frames_survive_a_close_and_an_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut doc = Document::sample();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let mut s = state();
    s.doc = doc;
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    add_frame(&mut h);
    tap(&mut h, POLYGON);
    tap(&mut h, ADD_HOLE);
    let at = screen(&h, Point::new(4.0, 50.0));
    tap_with(&mut h, at, Input::Finger);
    scroll_to(&mut h, ADD_PAGE);
    tap(&mut h, ADD_PAGE);
    let mut project = h.state().doc.project.clone();
    session.flush(&mut project, &mut []).unwrap();
    drop(session);

    let mut doc = Document::sample();
    let _session = Session::open(&path, &mut doc).unwrap();
    assert_eq!(doc.project.atlas, project.atlas);
    assert_eq!(doc.project.atlas.pages[0].frames.len(), 2);
}

#[test]
fn the_next_start_opens_the_last_page() {
    let dir = tempfile::tempdir().unwrap();
    let path = new_project_path(dir.path(), "Borea");
    let world = World {
        name: "Borea".to_string(),
        ..World::default()
    };
    let mut project = Project::new(world);
    let first = project.atlas.pages[0].id;
    let second = project
        .atlas
        .add_page(Some(first), 297.0, 210.0, PageUnits::Mm);
    ProjectFile::create(&path, &project).unwrap();
    let app = |dir: &std::path::Path| {
        let mut s = AppState::new(Document::empty()).unwrap();
        s.headless = true;
        s.set_layout(Layout::Pad);
        s.globe.set_face_size(256);
        s.projects = Locations::single(dir);
        s.restore();
        pad_with(s, BOARDS[0])
    };

    let mut h = app(dir.path());
    h.state_mut().show_projects();
    h.run_steps(2);
    h.get_by_label("Open Borea").click();
    for _ in 0..3 {
        h.run_steps(2);
        for action in std::mem::take(&mut h.state_mut().actions) {
            h.state_mut().run_action(action);
        }
    }
    assert_eq!(h.state().screen, Screen::Editor);
    h.state_mut().workspace = Workspace::Atlas;
    h.run_steps(2);
    tap(&mut h, NEXT_PAGE);
    assert_eq!(h.state().atlas.page, second);
    h.state_mut().save_tick(false, Instant::now());
    drop(h);

    let h = app(dir.path());
    assert_eq!(h.state().workspace, Workspace::Atlas);
    assert_eq!(h.state().atlas.page, second);
}

/// The value that an open row shows at its right, "On" or "Off".
fn on_off(h: &Pad, name: &str) -> Option<String> {
    let row = control(h, name)?;
    let texts = frame_texts(h).into_iter();
    texts
        .filter(|(t, r)| (t == "On" || t == "Off") && row.contains(r.center()))
        .map(|(t, _)| t)
        .next()
}

#[test]
fn each_row_of_lines_and_grids_opens_the_page_of_its_feature() {
    use vale_app::ui::atlas::FrameFeature;
    // The name of the row, the feature, and whether the feature is on.
    type Feature = (&'static str, FrameFeature, fn(&FrameRecord) -> bool);
    let features: [Feature; 5] = [
        (GRATICULE, FrameFeature::Graticule, |f| f.graticule.on),
        (NEATLINE, FrameFeature::Neatline, |f| f.neatline.on),
        (WORLD_OUTLINE, FrameFeature::WorldOutline, |f| {
            f.world_outline.on
        }),
        (BORDER, FrameFeature::Border, |f| f.border.on),
        (REFERENCE_GRID, FrameFeature::ReferenceGrid, |f| {
            f.border.grid
        }),
    ];
    let back = format!("Back to {PROPERTIES}");
    for size in [BOARDS[0], BOARDS[3]] {
        let mut h = inset_pad(size);
        let id = frame(&h, 1).id;
        for (name, feature, on) in features {
            let what = format!("{size:?}: {name}");
            let text = |on: bool| Some(if on { "On" } else { "Off" }.to_owned());
            scroll_to(&mut h, name);
            let before = on(&frame(&h, 1));
            assert_eq!(on_off(&h, name), text(before), "{what}");
            tap(&mut h, name);
            assert_eq!(h.state().atlas.feature, Some((id, feature)), "{what}");
            assert!(control(&h, &back).is_some(), "{what}");
            // The switch of the page has the name of the row.
            tap(&mut h, name);
            assert_eq!(on(&frame(&h, 1)), !before, "{what}");
            tap(&mut h, name);
            assert_eq!(on(&frame(&h, 1)), before, "{what}");
            tap(&mut h, name);
            assert_eq!(on(&frame(&h, 1)), !before, "{what}");
            tap(&mut h, &back);
            assert_eq!(h.state().atlas.feature, None, "{what}");
            scroll_to(&mut h, name);
            assert_eq!(on_off(&h, name), text(!before), "{what}");
        }
    }
}

#[test]
fn the_rotation_row_shows_the_angle_and_opens_the_page_of_the_dial() {
    use vale_app::ui::atlas::FrameFeature;
    use vale_app::ui::pad::atlas::ROTATION;
    let back = format!("Back to {PROPERTIES}");
    for size in [BOARDS[0], BOARDS[3]] {
        let mut h = inset_pad(size);
        let id = frame(&h, 1).id;
        scroll_to(&mut h, ROTATION);
        // The Properties tab has a row and no dial, so a drag that scrolls
        // the tab does not turn the frame.
        let row = control(&h, ROTATION).unwrap();
        assert!(row.height() < 80.0, "{size:?}: {row:?}");
        let angle = |h: &Pad| format!("{:.0}°", frame(h, 1).rotation);
        let shows = |h: &Pad, text: &str| {
            let row = control(h, ROTATION).unwrap();
            frame_texts(h)
                .iter()
                .any(|(t, r)| t == text && row.contains(r.center()))
        };
        assert!(shows(&h, &angle(&h)), "{size:?}");
        tap(&mut h, ROTATION);
        assert_eq!(h.state().atlas.feature, Some((id, FrameFeature::Rotation)));
        let dial = control(&h, ROTATION).unwrap();
        assert!(dial.height() >= 100.0, "{size:?}: {dial:?}");
        let before = frame(&h, 1).rotation;
        let from = pos2(dial.center().x, dial.top() + 12.0);
        drag(
            &mut h,
            from,
            pos2(dial.right() - 12.0, dial.center().y),
            Input::Finger,
        );
        assert_ne!(frame(&h, 1).rotation, before, "{size:?}");
        tap(&mut h, &back);
        assert_eq!(h.state().atlas.feature, None, "{size:?}");
        scroll_to(&mut h, ROTATION);
        assert!(shows(&h, &angle(&h)), "{size:?}");
    }
}

#[test]
fn the_panel_of_the_page_sets_the_paper_color_with_a_finger() {
    let shade = format!("{PAPER_COLOR} shade");
    for size in BOARDS {
        let mut h = pad_with(state(), size);
        let page = h.state().atlas.place.unwrap().rect;
        tap_with(&mut h, page.center(), Input::Finger);
        assert_eq!(h.state().atlas.selection, AtlasSelection::Page);
        scroll_to(&mut h, PAPER_COLOR);
        tap(&mut h, PAPER_COLOR);
        scroll_to(&mut h, &shade);
        check_controls(&h, "paper color");
        let square = control(&h, &shade).unwrap();
        tap_with(&mut h, square.right_top() + vec2(-4.0, 4.0), Input::Finger);
        assert_ne!(open_page(&h).paper, [255, 255, 255], "{size:?}");
    }
}

#[test]
fn the_page_starts_on_a_whole_pixel() {
    let mut h = inset_pad(BOARDS[0]);
    h.state_mut().atlas.view.zoom = 1.37;
    h.state_mut().atlas.view.offset = vec2(13.3, -7.9);
    h.run_steps(2);
    let min = place(&h).rect.min;
    assert_eq!(min, min.round(), "{min:?}");
}

#[test]
#[ignore = "gpu"]
fn the_cards_of_the_atlas_show_the_page_through_their_glass() {
    let _gpu = one_gpu_test();
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = vale_app::headless::ui_harness(state(), (1194.0, 834.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(3);
    // The left edge of the page goes through the middle of the card of the
    // workspace switch, and the page reaches above the card.
    let card = h.state().pad.rects.unwrap().workspace;
    let rect = h.state().atlas.place.unwrap().rect;
    let view = &mut h.state_mut().atlas.view;
    view.offset.x += card.center().x - rect.left();
    view.offset.y += card.top() - 20.0 - rect.top();
    h.run_steps(3);
    let glass = h.render().unwrap();
    std::fs::create_dir_all("../../target/app").unwrap();
    glass.save("../../target/app/test-atlas-glass.png").unwrap();
    h.state_mut().globe.glass = false;
    h.run_steps(2);
    let plain = h.render().unwrap();

    let row = card_row(&glass, card);
    let width = row.len() as i32;
    let sharp = card_row(&plain, card);
    let difference: i32 = row.iter().zip(&sharp).map(|(a, b)| (a - b).abs()).sum();
    assert!(difference > width * 2, "{difference}");
}

#[test]
fn a_tap_outside_the_frames_adds_nothing_and_a_drag_moves_the_page() {
    for input in INPUTS {
        let mut h = measure_pad(1);
        let at = margin(&h);
        tap_with(&mut h, at, input);
        assert!(h.state().measure.is_empty(), "{input:?}");
        let (before, maps_before) = (place(&h), maps(&h));
        let from = middle(&h, 0);
        drag(&mut h, from, from + vec2(60.0, 30.0), input);
        let moved = place(&h).rect.min - before.rect.min;
        assert!(
            (moved - vec2(60.0, 30.0)).length() < 1.0,
            "{input:?}: {moved:?}"
        );
        assert!(h.state().measure.is_empty(), "{input:?}");
        assert_eq!(maps(&h), maps_before, "{input:?}");
        // Two fingers move and zoom the page, and add no point.
        let (center, before) = (middle(&h, 0), place(&h));
        pinch(&mut h, center, 100.0, 150.0, 0.0, Vec2::ZERO);
        let zoom = place(&h).pts_per_mm / before.pts_per_mm;
        assert!((zoom - 1.5).abs() < 0.01, "{input:?}: {zoom}");
        assert!(h.state().measure.is_empty(), "{input:?}");
        assert_eq!(maps(&h), maps_before, "{input:?}");
    }
}

#[test]
fn the_path_is_not_saved_and_a_page_change_or_a_tool_change_clears_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = measure_pad(1);
    let state = h.state_mut();
    state.session = Some(Session::open(&dir.path().join("w.gpkg"), &mut state.doc).unwrap());
    state.save_waiting().unwrap();
    h.run_steps(2);
    let project = h.state().doc.project.clone();
    let saves = h.state().session.as_ref().unwrap().saves();
    let log = undo_log(&h);
    let taps = |h: &mut Pad| {
        for (x, y) in [(0.3, 0.3), (0.7, 0.35), (0.5, 0.7)] {
            let at = in_box(h, 0, x, y);
            tap_with(h, at, Input::Finger);
        }
    };
    taps(&mut h);
    let first = in_box(&h, 0, 0.3, 0.3);
    tap_with(&mut h, first, Input::Finger);
    assert!(h.state().measure.closed);
    let later = Instant::now() + std::time::Duration::from_secs(5);
    h.state_mut().save_tick(false, later);
    assert_eq!(h.state().doc.project, project);
    assert_eq!(h.state().session.as_ref().unwrap().saves(), saves);
    assert_eq!(undo_log(&h), log);

    // A page change clears the path.
    vale_app::ui::atlas::add_page(h.state_mut());
    h.run_steps(2);
    assert!(h.state().measuring());
    assert!(h.state().measure.is_empty());
    tap(&mut h, PREVIOUS_PAGE);
    taps(&mut h);
    assert_eq!(h.state().measure.points.len(), 3);
    tap(&mut h, NEXT_PAGE);
    assert!(h.state().measure.is_empty());
    tap(&mut h, PREVIOUS_PAGE);
    taps(&mut h);
    // A cell of the tool strip leaves the Measure tool and clears the path.
    assert_ne!(toggled(&h, "Frame tool"), Some(true));
    tap(&mut h, "Frame tool");
    assert_eq!(h.state().atlas.tool, AtlasTool::Frame);
    assert!(h.state().measure.is_empty());
    // The Measure cell chooses the tool again, and Move leaves it.
    tap(&mut h, MEASURE);
    assert_eq!(h.state().atlas.tool, AtlasTool::Measure);
    assert_eq!(toggled(&h, MEASURE), Some(true));
    taps(&mut h);
    tap(&mut h, "Move");
    assert_eq!(h.state().atlas.tool, AtlasTool::Move);
    assert!(h.state().measure.is_empty());
}

/// The state of the undo log of the project file.
fn undo_log(h: &Pad) -> (bool, bool, u64) {
    let session = h.state().session.as_ref().unwrap();
    (session.can_undo(), session.can_redo(), session.undo_bytes())
}

#[test]
fn undo_and_redo_act_on_the_path_in_the_atlas_and_not_on_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = state();
    s.session = Some(Session::open(&dir.path().join("w.gpkg"), &mut s.doc).unwrap());
    // A tap lasts less than 0.3 seconds, and a step of the harness is short.
    let mut h = Harness::builder()
        .with_size(vec2(BOARDS[0].0, BOARDS[0].1))
        .with_pixels_per_point(1.0)
        .with_step_dt(0.01)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), s);
    h.run_steps(3);
    add_frame(&mut h);
    h.state_mut().save_waiting().unwrap();
    h.state_mut().globe.snap.on = false;
    tap(&mut h, MEASURE);
    let (frames, log) = (open_page(&h).frames.clone(), undo_log(&h));
    assert!(log.0);
    let undo_able = |h: &Pad| {
        use egui_kittest::kittest::NodeT;
        let off = |name| h.get_by_label(name).accesskit_node().is_disabled();
        (!off("Undo"), !off("Redo"))
    };
    assert_eq!(undo_able(&h), (false, false));
    for (x, y) in [(0.3, 0.3), (0.7, 0.35), (0.5, 0.7), (0.3, 0.3)] {
        let at = in_box(&h, 0, x, y);
        tap_with(&mut h, at, Input::Finger);
    }
    let path = |h: &Pad| (h.state().measure.points.len(), h.state().measure.closed);
    assert_eq!(path(&h), (3, true));
    assert_eq!(undo_able(&h), (true, false));
    // A tap of two fingers reopens the path, and a tap of three closes it.
    let empty = pos2(100.0, 715.0);
    fingers_tap(&mut h, 2, empty);
    assert_eq!(path(&h), (3, false));
    assert_eq!(undo_able(&h), (true, true));
    fingers_tap(&mut h, 3, empty);
    assert_eq!(path(&h), (3, true));
    // The buttons and the keys do the same.
    tap(&mut h, "Undo");
    tap(&mut h, "Undo");
    assert_eq!(path(&h), (2, false));
    tap(&mut h, "Redo");
    assert_eq!(path(&h), (3, false));
    let key = |h: &mut Pad, modifiers| {
        h.event(egui::Event::Key {
            key: egui::Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        });
        h.run_steps(3);
    };
    key(&mut h, Modifiers::COMMAND);
    assert_eq!(path(&h), (2, false));
    key(&mut h, Modifiers::COMMAND | Modifiers::SHIFT);
    key(&mut h, Modifiers::COMMAND | Modifiers::SHIFT);
    assert_eq!(path(&h), (3, true));
    // Clear path is one step.
    tap(&mut h, CLEAR_PATH);
    assert!(h.state().measure.is_empty());
    tap(&mut h, "Undo");
    assert_eq!(path(&h), (3, true));

    assert_eq!(open_page(&h).frames, frames);
    assert_eq!(undo_log(&h), log);
    // After the Measure tool, undo takes away the frame.
    tap(&mut h, "Frame tool");
    tap(&mut h, "Undo");
    assert!(open_page(&h).frames.is_empty());
}

#[test]
fn the_bar_inserts_page_number_and_page_count_and_the_date_chip_switches_to_iso() {
    use vale_app::ui::expr_help::{DATE, PAGE_COUNT, PAGE_NUMBER};
    use vale_app::ui::pad::chip_popover::{DATE_FORMATS, REMOVE_VALUE};
    use vale_app::ui::pad::label_text::insert_name;
    let mut h = text_item_pad();
    type_text(&mut h, ITEM_TEXT, "Page ");
    tap_bar(&mut h, &insert_name(PAGE_NUMBER));
    h.event(egui::Event::Text(" of ".into()));
    h.run_steps(2);
    tap_bar(&mut h, &insert_name(PAGE_COUNT));
    assert_eq!(
        template(&h, 0),
        "concat('Page ', page_number(), ' of ', page_count())"
    );
    // Page values are not frame values.
    hide_keyboard(&mut h);
    assert!(control(&h, ITEM_TEXT).is_some());
    assert!(control(&h, ITEM_MAP_FRAME).is_none());
    tap(&mut h, ITEM_TEXT);
    tap_bar(&mut h, &insert_name(DATE));
    screenshot::save(&mut h, "pad-atlas-page-values");
    let long = "concat('Page ', page_number(), ' of ', page_count(), date('long'))";
    assert_eq!(template(&h, 0), long);
    tap_item_chip(&mut h, long, &[11]);
    check_controls(&h, "date popover");
    tap(&mut h, DATE_FORMATS[1]);
    let iso = "concat('Page ', page_number(), ' of ', page_count(), date('iso'))";
    assert_eq!(template(&h, 0), iso);
    // Remove value takes the chip away. The popover has the room above or
    // below the chip, and its rows scroll to the row.
    scroll_popover_to(&mut h, DATE_FORMATS[1], REMOVE_VALUE);
    tap(&mut h, REMOVE_VALUE);
    assert_eq!(
        template(&h, 0),
        "concat('Page ', page_number(), ' of ', page_count())"
    );
}

#[test]
fn the_fill_page_sets_a_hatch_with_a_finger() {
    use vale_store::{FillKind, FillPattern};
    for (size, prefix) in [(BOARDS[0], "pad"), ((393.0, 852.0), "phone")] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("project.gpkg");
        let mut s = state();
        s.session = Some(Session::open(&path, &mut s.doc).unwrap());
        let mut h = pad_with(s, size);
        add_frame(&mut h);
        add_item(&mut h, ItemKind::ScaleBar);
        h.state_mut().save_waiting().unwrap();
        tap_row(&mut h, BarPage::Bar.name());
        tap_row(&mut h, item::FILL_2);
        assert_eq!(h.state().atlas.item_page, Some(ItemPage::Fill(true)));
        check_page(&mut h, &what, "");
        // A solid fill has no hatch rows.
        for name in [item::BACKGROUND, &field(item::ANGLE), &field(item::SPACING)] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        // The solid color becomes the background, and the lines take the
        // color of the outline.
        tap_row(&mut h, FillKind::CrossHatch.label());
        let b = bar(&h, 0);
        assert_eq!(b.fill2.kind, FillKind::CrossHatch);
        assert_eq!(b.fill2.background, Some([0xff, 0xff, 0xff, 0xff]));
        assert_eq!(b.fill2.color, b.outline);
        tap_row(&mut h, item::BACKGROUND);
        assert_eq!(bar(&h, 0).fill2.background, None);
        assert_eq!(bar(&h, 0).fill1, vale_store::ScaleBarItem::default().fill1);
        assert!(control(&h, item::LINE_COLOR).is_some(), "{what}");
        scroll_to(&mut h, &field(item::LINE_WIDTH));
        check_page(&mut h, &what, &format!("{prefix}-atlas-bar-fill"));
        type_value(&mut h, item::ANGLE, "180");
        type_value(&mut h, item::SPACING, "5");
        type_value(&mut h, item::LINE_WIDTH, "0.1");
        let fill = bar(&h, 0).fill2;
        assert_eq!(fill.angle, *FillPattern::ANGLES.end());
        assert_eq!(fill.spacing, *FillPattern::SPACINGS.end());
        assert_eq!(fill.line_width, *FillPattern::LINE_WIDTHS.start());
        h.state_mut().save_waiting().unwrap();

        // Each tap is one undo step.
        tap_row(&mut h, FillKind::None.label());
        assert_eq!(bar(&h, 0).fill2.kind, FillKind::None);
        assert!(control(&h, item::LINE_COLOR).is_none(), "{what}");
        tap(&mut h, "Undo");
        assert_eq!(bar(&h, 0).fill2.kind, FillKind::CrossHatch);
        assert_eq!(bar(&h, 0).fill2.angle, *FillPattern::ANGLES.end());
        tap(&mut h, "Undo");
        assert_eq!(bar(&h, 0).fill2.spacing, FillPattern::default().spacing);
        tap(&mut h, "Undo");
        assert_eq!(bar(&h, 0).fill2.background, Some([0xff, 0xff, 0xff, 0xff]));
        tap(&mut h, "Undo");
        assert_eq!(bar(&h, 0).fill2.kind, FillKind::Solid);
        if prefix == "pad" {
            // A large hatched bar, for a person to look at.
            let id = item(&h, 0).id;
            let atlas = &mut h.state_mut().doc.project.atlas;
            let rec = atlas.furniture_mut(id).unwrap();
            rec.rect = [20.0, 150.0, 200.0, 190.0];
            if let Furniture::ScaleBar(b) = &mut rec.item {
                b.bar_height = 8.0;
                b.fill1.kind = FillKind::Hatch;
                item::set_kind(&mut b.fill2, FillKind::CrossHatch, b.outline);
            }
            h.run_steps(3);
            screenshot::save(&mut h, "pad-atlas-hatched-bar");
        }
    }
}

#[test]
fn the_divisions_page_sets_doubling_divisions_with_a_finger() {
    use vale_store::DivisionSpacing;
    for (size, prefix) in [(BOARDS[0], "pad"), ((393.0, 852.0), "phone")] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("project.gpkg");
        let mut s = state();
        s.session = Some(Session::open(&path, &mut s.doc).unwrap());
        let mut h = pad_with(s, size);
        add_frame(&mut h);
        add_item(&mut h, ItemKind::ScaleBar);
        h.state_mut().save_waiting().unwrap();
        tap_row(&mut h, BarPage::Divisions.name());
        tap_row(&mut h, DivisionSpacing::Doubling.label());
        assert_eq!(bar(&h, 0).spacing, DivisionSpacing::Doubling, "{what}");
        check_page(&mut h, &what, &format!("{prefix}-atlas-bar-doubling"));
        // The last of 4 divisions ends at 8 division values.
        let id = item(&h, 0).id;
        let row = atlas::bar_rows(h.state_mut(), id).remove(0);
        let (text, x) = row.numbers.last().unwrap().clone();
        let last: f64 = text.replace(',', "").parse().unwrap();
        assert_eq!(last, 8.0 * row.value, "{what}");
        assert!((x - row.end).abs() < 1e-6, "{what}: {row:?}");
        assert_eq!(row.divisions, 4);
        tap(&mut h, "Undo");
        assert_eq!(bar(&h, 0).spacing, DivisionSpacing::Equal, "{what}");
    }
}

#[test]
fn a_finger_drag_away_from_a_handle_pans_the_page() {
    let mut h = vertex_pad();
    let before = frame(&h, 1).shape;
    let main = shape_bbox(&frame(&h, 0).shape);
    let empty = screen(&h, Point::new(main.x0 / 2.0, main.y0 / 2.0));
    for from in [middle(&h, 1), empty] {
        let view = h.state().atlas.view.offset;
        drag(&mut h, from, from + vec2(40.0, 25.0), Input::Finger);
        let moved = h.state().atlas.view.offset - view;
        assert!((moved - vec2(40.0, 25.0)).length() < 0.01, "{moved:?}");
        assert_eq!(frame(&h, 1).shape, before);
        assert!(selected_vertices(&h).is_empty());
    }
}

/// A sideways drag of a finger on a row, from near the right end of it.
/// Drags the rows of an open popover up from its row `from` until the
/// control `name` shows.
fn scroll_popover_to(h: &mut Pad, from: &str, name: &str) {
    for _ in 0..6 {
        if control(h, name).is_some() {
            return;
        }
        let row = control(h, from).unwrap_or_else(|| panic!("no row {from}"));
        drag(
            h,
            row.center(),
            row.center() - vec2(0.0, 120.0),
            Input::Finger,
        );
        h.run_steps(5);
    }
}

#[test]
fn a_tap_on_the_paper_opens_the_pages_panel() {
    use vale_app::ui::pad::Panel;
    let mut h = inset_pad(BOARDS[0]);
    let at = screen(&h, Point::new(4.0, 50.0));
    tap_with(&mut h, at, Input::Finger);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Page);
    let dock = h.state().pad.dock();
    assert_eq!(dock.panes.len(), 2);
    assert_eq!(dock.panes[1].tabs, [Panel::Pages]);
    // A tap on a frame opens no pane, and closes none.
    let inset = middle(&h, 1);
    tap_with(&mut h, inset, Input::Finger);
    assert!(h.state().pad.is_open(Panel::Pages));
    assert!(h.state().pad.is_open(Panel::Properties));
    assert_eq!(h.state().pad.dock().panes.len(), 2);
    // After the user closes Pages, a tap on the paper opens nothing.
    open_panel(&mut h, vale_app::ui::pad::panels_menu::PAGES);
    assert!(!h.state().pad.is_open(Panel::Pages));
    tap_with(&mut h, at, Input::Finger);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Page);
    assert!(!h.state().pad.is_open(Panel::Pages));
    assert_eq!(h.state().pad.dock().panes.len(), 1);
}

#[test]
fn in_split_view_the_page_and_its_card_are_at_the_left_of_the_rail() {
    // Split View on the inner screen of iPhone Duo in landscape.
    let mut h = pad_with(state(), (475.0, 669.0));
    let insets = egui::epaint::MarginF32 {
        left: 0.0,
        right: 0.0,
        top: 0.0,
        bottom: 34.0,
    };
    h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(insets));
    h.state_mut().atlas.selection = AtlasSelection::None;
    h.run_steps(3);
    let rects = h.state().pad.rects.unwrap();
    assert!(rects.rail && !rects.row);
    let rail = rects.tools;
    // The rail is 22 points from the edges, and its controls stay above
    // the bottom band.
    assert_eq!((rail.right(), rail.bottom()), (475.0 - 22.0, 669.0 - 22.0));
    // The cells end on the line of the bottom band.
    assert_eq!(rects.tools_content().bottom(), 669.0 - 34.0 + 6.0);
    // The page ends at the left of the rail, and the page card is at the
    // middle of the page, below the top row.
    let page = place(&h).rect;
    assert!(page.right() <= rail.left(), "{page:?} {rail:?}");
    let previous = control(&h, PREVIOUS_PAGE);
    let name = control(&h, vale_app::ui::pad::atlas::OPEN_PAGES).unwrap();
    assert!(previous.is_none());
    assert!(name.bottom() < page.top(), "{name:?}");
    assert!(name.right() < rail.left(), "{name:?}");
    check_controls(&h, "split view atlas");
}

#[test]
fn on_an_iphone_the_page_card_is_below_the_top_row_and_the_tools_are_one_card_at_the_bottom() {
    let mut h = iphone_pad();
    let ((width, height), [_, _, bottom, _]) = IPHONE;
    // The middle page of three, so both page buttons are on.
    atlas::add_page(h.state_mut());
    atlas::add_page(h.state_mut());
    atlas::go_to_page(h.state_mut(), -1);
    h.state_mut().atlas.selection = AtlasSelection::None;
    h.run_steps(3);
    assert_eq!(atlas::page_index(h.state()), (1, 3));
    assert!(h.state().pad.rects.unwrap().row);
    let top_row = control(&h, "Workspace").unwrap();
    let previous = control(&h, PREVIOUS_PAGE).unwrap();
    let next = control(&h, NEXT_PAGE).unwrap();
    // The page card is below the top row, at the middle of the screen.
    assert!(previous.top() > top_row.bottom(), "{previous:?}");
    assert_eq!(previous.top(), next.top());
    let pill_middle = (previous.left() + next.right()) / 2.0;
    assert!((pill_middle - width / 2.0).abs() < 1.0, "{pill_middle}");
    // The tools are one row in the card at the bottom, on the seven
    // columns of the card.
    let rects = h.state().pad.rects.unwrap();
    let bar = rects.bar.unwrap();
    let grid = rects.grid.unwrap();
    assert_eq!(grid.columns, 7);
    let names = [FRAME_TOOL, SELECT_TOOL, VERTEX, "Pan", "Move"];
    let tools = names.map(|name| control(&h, name).unwrap());
    for (tool, column) in tools.iter().zip([0, 2, 3, 4, 5]) {
        assert_eq!(tool.top(), tools[0].top());
        assert!(
            (tool.center().x - grid.center(column)).abs() < 0.5,
            "{tool:?}"
        );
    }
    // The card reaches into the bottom band, and the tools end on its
    // line.
    assert_eq!(bar.bottom(), height - 16.0);
    assert_eq!(tools[0].bottom(), height - bottom, "{:?}", tools[0]);
    assert!(bar.contains_rect(tools[0]), "{bar:?}");
    assert_eq!((bar.left(), bar.right()), (16.0, width - 16.0));
    // The page is between the page pill and the card of the tools.
    let page = place(&h).rect;
    assert!(page.top() > next.bottom() && page.bottom() < bar.top());
    check_controls(&h, "iphone");

    // A selected frame shows its Frame panel as a sheet, above the tools.
    // The sheet shows the panels of the frame as tabs.
    add_frame(&mut h);
    assert!(matches!(
        h.state().atlas.selection,
        AtlasSelection::Frame(_)
    ));
    assert!(h.state().pad.shows(vale_app::ui::pad::Panel::Properties));
    merge_frame_tabs(&mut h);
    let rects = h.state().pad.rects.unwrap();
    let sheet = rects.sheet.unwrap();
    assert_eq!((sheet.left(), sheet.right()), (16.0, width - 16.0));
    // The panel ends at the footer of the sheet: the rows of the tools,
    // at the place of the card.
    let footer = rects.footer.unwrap();
    assert_eq!(rects.bar, Some(bar));
    assert_eq!(footer, bar);
    assert_eq!(sheet.bottom(), bar.bottom());
    let panel = h.state().atlas.panel_rect.unwrap();
    assert_eq!(
        (panel.top(), panel.bottom()),
        (sheet.top(), footer.top() - 1.0)
    );
    assert_eq!(h.state().pad.dock().panes.len(), 1);
    assert_eq!(h.state().pad.dock().panes[0].tabs.len(), 4);
    assert_eq!(control(&h, FRAME_TOOL), Some(tools[0]));
    assert!(control(&h, &tab_name(FRAME_TABS[1])).is_some());
    // A tile shows another panel of the pane in the sheet.
    open_panel(&mut h, FRAME_TABS[2]);
    let dock = h.state().pad.dock();
    assert_eq!(dock.panes.len(), 1);
    assert!(dock.shows(vale_app::ui::pad::panes::FRAME_PANELS[2]));
    check_controls(&h, "iphone sheet");
}

#[test]
fn the_panels_menu_of_the_atlas_opens_the_frame_panels_and_the_pages() {
    use vale_app::ui::pad::PANELS;
    use vale_app::ui::pad::panels_menu::{self, CLOSE_ALL};
    let mut h = pad();
    tap(&mut h, PANELS);
    let groups = panels_menu::atlas(h.state());
    let headings: Vec<_> = groups.iter().map(|g| g.heading).collect();
    assert_eq!(headings, [panels_menu::SELECTION, panels_menu::ATLAS]);
    let groups = panels_menu::atlas(h.state());
    let names: Vec<&str> = groups
        .iter()
        .flat_map(|g| g.tiles.iter().map(|t| t.name))
        .collect();
    let mut want = vec![PROPERTIES];
    want.extend(&FRAME_TABS[1..]);
    want.extend([
        panels_menu::PAGES,
        vale_app::ui::select::ATTRIBUTES,
        panels_menu::BRUSH,
        SNAP,
    ]);
    assert_eq!(names, want);
    check_controls(&h, "the Panels menu");

    tap_tile(&mut h, panels_menu::PAGES);
    assert!(h.state().pad.is_open(Panel::Pages));
    assert!(!h.state().pad.panels_menu);
    tap(&mut h, PANELS);
    tap_tile(&mut h, vale_app::ui::select::ATTRIBUTES);
    assert!(h.state().pad.is_open(Panel::Attributes));
    assert!(h.state().pad.is_open(Panel::Pages));
    // The tile of an open panel closes it.
    tap(&mut h, PANELS);
    tap_tile(&mut h, panels_menu::PAGES);
    assert_eq!(h.state().pad.dock().panes.len(), 1);

    // A tile opens the panel of a frame, and shows its tab.
    add_frame(&mut h);
    tap(&mut h, PANELS);
    tap_tile(&mut h, FRAME_TABS[1]);
    assert_eq!(h.state().atlas.tab, FrameTab::Projection);
    assert!(h.state().pad.is_open(Panel::Attributes));
    assert!(h.state().atlas.frame().is_some());
    tap(&mut h, PANELS);
    tap_tile(&mut h, FRAME_TABS[3]);
    assert_eq!(h.state().atlas.tab, FrameTab::Labels);

    // The Brush tile is on with each tool.
    tap(&mut h, PANELS);
    tap_tile(&mut h, panels_menu::BRUSH);
    assert!(h.state().pad.is_open(Panel::Brush));
    tap(&mut h, PANELS);
    tap_tile(&mut h, CLOSE_ALL);
    assert!(h.state().pad.dock().panes.is_empty());
}

#[test]
fn a_long_press_on_a_tool_of_the_atlas_shows_its_name() {
    let mut h = pad();
    assert_eq!(h.state().atlas.tool, AtlasTool::Frame);
    let pos = control(&h, MEASURE).unwrap().center();
    touch(&mut h, 1, egui::TouchPhase::Start, pos, None);
    h.run_steps(12);
    let tip = h.state().pad.flyouts.tip.clone().expect("a tooltip");
    assert_eq!((tip.name.as_str(), tip.modes), (MEASURE, false));
    touch(&mut h, 1, egui::TouchPhase::End, pos, None);
    h.run_steps(3);
    // The end of the hold does not choose the tool.
    assert_eq!(h.state().atlas.tool, AtlasTool::Frame);
    assert_eq!(h.state().pad.flyouts.tip, None);
}

#[test]
fn the_page_stays_in_place_when_the_dock_shows_and_hides() {
    use vale_app::ui::pad::DOCK;
    use vale_app::ui::pad::atlas::OPEN_PAGES;
    // A compact screen has a sheet in place of the dock.
    for size in BOARDS.into_iter().filter(|s| s.0 >= 600.0) {
        let what = format!("{size:?}");
        let mut h = inset_pad(size);
        h.state_mut().atlas.selection = AtlasSelection::None;
        h.state_mut().pad.dock_mut().close_all();
        h.run_steps(3);
        let page = place(&h).rect;
        h.state_mut().pad.dock_mut().open(Panel::Pages);
        h.run_steps(3);
        assert!(h.state().pad.dock_ui.rect.is_some(), "{what}");
        assert_eq!(place(&h).rect, page, "{what}");
        // The page is at the left of a dock of the default width.
        let dock = h.state().pad.dock_ui.rect.unwrap();
        assert_eq!(dock.width(), vale_app::ui::pad::panes::WIDTH, "{what}");
        assert!(page.right() < dock.left(), "{what}");
        // A wider dock does not move the page.
        h.state_mut().pad.dock_mut().set_width(460.0);
        h.run_steps(3);
        assert_eq!(place(&h).rect, page, "{what}");
        // The page pill is not below the dock.
        let dock = h.state().pad.dock_ui.rect.unwrap();
        if let Some(pill) = control(&h, OPEN_PAGES) {
            assert!(!dock.intersects(pill), "{what}");
        }
        tap(&mut h, DOCK);
        assert!(h.state().pad.dock().collapsed, "{what}");
        assert_eq!(place(&h).rect, page, "{what}");
        tap(&mut h, DOCK);
        assert!(!h.state().pad.dock().collapsed, "{what}");
        assert_eq!(place(&h).rect, page, "{what}");
    }
}

#[test]
fn the_page_pill_turns_the_pages_and_its_name_opens_the_pages_panel() {
    use vale_app::ui::pad::atlas::{OPEN_PAGES, page_pill_text};
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = inset_pad(size);
        atlas::add_page(h.state_mut());
        atlas::add_page(h.state_mut());
        atlas::go_to_page(h.state_mut(), -1);
        atlas::go_to_page(h.state_mut(), -1);
        h.state_mut().atlas.selection = AtlasSelection::None;
        // The panes of the frame stay until they close.
        h.state_mut().pad.dock_mut().close_all();
        h.run_steps(3);
        assert_eq!(page_pill_text(h.state()), "Page 1 of 3", "{what}");
        // The first page has no previous page.
        assert!(control(&h, PREVIOUS_PAGE).is_none(), "{what}");
        let next = control(&h, NEXT_PAGE).unwrap();
        let name = control(&h, OPEN_PAGES).unwrap();
        // The card is at the lower left, below the page. On a compact
        // screen, it is at the middle below the top row, above the page.
        let page = place(&h).rect;
        assert_eq!(name.top(), next.top(), "{what}");
        let r = h.state().pad.rects.unwrap();
        if r.top_overlay() {
            assert!(name.bottom() < page.top(), "{what}");
            assert_eq!(name.top(), r.column_top + 4.0, "{what}");
            assert_eq!(r.readout, None, "{what}");
        } else {
            assert!(name.top() > page.bottom(), "{what}");
            let band = r.readout.unwrap();
            assert!(band.contains_rect(name), "{what}");
            assert!(name.left() - 44.0 - band.left() < 20.0, "{what}: {name:?}");
        }
        check_controls(&h, &what);

        tap(&mut h, NEXT_PAGE);
        assert_eq!(page_pill_text(h.state()), "Page 2 of 3", "{what}");
        tap(&mut h, NEXT_PAGE);
        assert_eq!(atlas::page_index(h.state()), (2, 3), "{what}");
        assert!(control(&h, NEXT_PAGE).is_none(), "{what}");
        tap(&mut h, PREVIOUS_PAGE);
        assert_eq!(atlas::page_index(h.state()), (1, 3), "{what}");

        // A tap on the name opens the Pages panel.
        tap(&mut h, OPEN_PAGES);
        assert!(h.state().pad.shows(Panel::Pages), "{what}");
        // On a compact screen, the sheet of the panel covers the pill.
        if control(&h, OPEN_PAGES).is_some() {
            assert_eq!(toggled(&h, OPEN_PAGES), Some(true), "{what}");
        }
    }
}

#[test]
fn with_the_select_tool_a_drag_on_the_empty_paper_pans_the_page_and_draws_nothing() {
    for input in [Input::Pen, Input::Mouse, Input::Finger] {
        let mut h = inset_pad(BOARDS[0]);
        tap(&mut h, SELECT_TOOL);
        let offset = h.state().atlas.view.offset;
        let from = margin(&h);
        drag(&mut h, from, from + vec2(40.0, 40.0), input);
        assert_eq!(open_page(&h).frames.len(), 2, "{input:?}");
        assert_ne!(h.state().atlas.view.offset, offset, "{input:?}");
    }
}

#[test]
fn a_change_of_tool_page_or_workspace_exits_the_frame() {
    let (mut h, _, _) = towns_pad(BOARDS[0]);
    let inset = frame(&h, 1).id;
    tap(&mut h, FRAME_TOOL);
    assert_eq!(h.state().atlas.entered, None);
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(inset));
    tap(&mut h, SELECT_TOOL);
    assert_eq!(h.state().atlas.entered, None);
    atlas::enter_frame(h.state_mut(), inset);
    h.run_steps(2);
    tap(&mut h, "World");
    tap(&mut h, "Atlas");
    assert_eq!(h.state().atlas.entered, None);
    let s = h.state_mut();
    let first = s.atlas.page;
    s.doc
        .project
        .atlas
        .add_page(Some(first), 297.0, 210.0, PageUnits::Mm);
    atlas::enter_frame(s, inset);
    h.run_steps(2);
    tap(&mut h, NEXT_PAGE);
    assert_ne!(h.state().atlas.page, first);
    assert_eq!(h.state().atlas.entered, None);
}

#[test]
fn a_paste_on_a_page_with_the_same_frame_at_the_same_place_moves_it() {
    let mut h = pad();
    add_frame(&mut h);
    let first = frame(&h, 0);
    tap(&mut h, "Copy");
    tap(&mut h, "Paste");
    tap(&mut h, "Paste");
    let at = shape_bbox(&first.shape);
    for (i, step) in [(1, 5.0), (2, 10.0)] {
        let moved = shape_bbox(&frame(&h, i).shape);
        assert!((moved.x0 - at.x0 - step).abs() < 1e-9);
        assert!((moved.y0 - at.y0 - step).abs() < 1e-9);
    }
}
