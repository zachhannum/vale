//! The color ramps and the ramp editor.

use crate::*;

#[test]
fn a_tap_on_the_strip_opens_the_page_and_back_from_the_ramps_goes_to_it() {
    use vale_app::ui::pad::raster::{COLOR_RAMPS, COLOR_STOPS, RESET_STOPS};
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    scroll_to_row(&mut h, COLOR_STOPS);
    tap(&mut h, COLOR_STOPS);
    assert_eq!(h.state().pad.page, Some(Page::Stops));
    let count = h.state().globe.map.bands.colors().len();
    for index in 0..count {
        assert!(h.query_by_label(&band_row(index)).is_some(), "{index}");
    }
    check_controls(&h, "on the page of the color stops");
    // The back button of the ramps goes back to the page of the stops.
    scroll_to_row(&mut h, COLOR_RAMPS);
    assert!(control(&h, RESET_STOPS).is_some());
    tap(&mut h, COLOR_RAMPS);
    assert_eq!(h.state().pad.page, Some(Page::Ramps));
    tap(&mut h, &format!("Back to {COLOR_STOPS}"));
    assert_eq!(h.state().pad.page, Some(Page::Stops));
    // The back button of the stops closes the page and clears the
    // selection.
    show_stop(&mut h, 1);
    let row = band_rect(&h, 1).center();
    finger_tap(&mut h, row);
    assert_eq!(h.state().globe.preview.selected, Some((height, 1)));
    tap(&mut h, "Back to Height");
    assert_eq!(h.state().pad.page, None);
    assert_eq!(h.state().pad.layer, Some(LayerRef::Raster(height)));
    assert_eq!(h.state().globe.preview.selected, None);
    assert!(h.query_by_label(RESET_STOPS).is_none());
    assert!(h.query_by_label(&band_row(0)).is_none());
}

#[test]
fn an_imported_ramp_gives_one_color_per_band() {
    use vale_terrain::Part;
    let mut h = painted_pad(BOARDS[0]);
    let height = open_height(&mut h);
    let colors = [[200, 30, 30], [30, 200, 30], [30, 30, 200]];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("legend.png");
    let legend = image::RgbImage::from_fn(90, 12, |x, _| image::Rgb(colors[x as usize / 30]));
    legend.save(&path).unwrap();
    h.state_mut()
        .run_action(Action::ImportRamp(Some(height), path));
    h.run();
    let before = h.state().globe.map.bands.clone();
    let count = before.colors().len();
    assert!(count > colors.len());
    // The new ramp is the last ramp of the library.
    let at = h.state().ramps.list().len() - 1;

    // A fit keeps the stops. With more bands than colors, the end bands
    // take the end colors, and the bands between blend the colors, so no
    // two bands next to each other have the same color.
    h.state_mut()
        .apply_ramp(height, at, RampApply::Fit, Part::All, None)
        .unwrap();
    let bands = h.state().globe.map.bands.clone();
    assert_eq!(bands.stops(), before.stops());
    assert_eq!(bands.colors().len(), count);
    assert_eq!(bands.colors()[0], colors[0]);
    assert_eq!(bands.colors()[count - 1], colors[2]);
    assert!(bands.colors().windows(2).all(|w| w[0] != w[1]));
    let shown: Vec<[u8; 3]> = bands.bands().iter().map(|b| b.color).collect();
    assert_eq!(shown, bands.colors());

    // A ramp with new stops gives one band for each color.
    h.state_mut()
        .apply_ramp(height, at, RampApply::Make(3), Part::All, None)
        .unwrap();
    assert_eq!(h.state().globe.map.bands.colors(), colors);
}

#[test]
fn a_fit_of_a_sea_and_land_ramp_keeps_the_sea_blue() {
    use vale_terrain::Part;
    let mut h = painted_pad(BOARDS[0]);
    let height = open_height(&mut h);
    let ramps = h.state().ramps.list();
    let at = ramps.iter().position(|r| r.name == "Topography").unwrap();
    let topography = ramps[at].colors.clone();
    let before = h.state().globe.map.bands.clone();
    let sea = before.sea().unwrap();
    h.state_mut()
        .apply_ramp(height, at, RampApply::Fit, Part::All, None)
        .unwrap();
    let bands = h.state().globe.map.bands.clone();
    assert_eq!(bands.stops(), before.stops());
    // Topography has 8 sea colors that are mostly blue, and the land
    // colors are not.
    let blue = |c: &[u8; 3]| c[2] > c[0] && c[2] >= c[1];
    assert!(topography[..8].iter().all(blue) && !topography[8..].iter().any(blue));
    assert!(bands.colors()[..sea].iter().all(blue));
    assert!(!bands.colors()[sea..].iter().any(blue));
    assert_eq!(bands.colors()[0], topography[0]);
}

#[test]
fn a_custom_ramp_gets_labels_and_a_built_in_ramp_shows_them() {
    use vale_app::ramps::KOPPEN;
    use vale_app::ui::pad::ramp_editor::{EDIT_RAMP_TITLE, SAVE_RAMP};
    use vale_app::ui::pad::raster::{COLOR_RAMPS, EDIT_RAMP, VIEW_LABELS};
    let mut h = painted_pad(BOARDS[0]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    scroll_to_row(&mut h, COLOR_RAMPS);
    tap(&mut h, COLOR_RAMPS);
    let colors = [[33, 113, 181], [116, 196, 118], [140, 81, 10]];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("zones.png");
    let legend = image::RgbImage::from_fn(90, 12, |x, _| image::Rgb(colors[x as usize / 30]));
    legend.save(&path).unwrap();
    h.state_mut()
        .run_action(Action::ImportRamp(Some(height), path));
    h.run();
    let at = h.state().ramps.list().len() - 1;

    // The editor of a custom ramp has its labels.
    scroll_to_control(&mut h, "zones");
    tap(&mut h, "zones");
    tap(&mut h, EDIT_RAMP);
    assert_eq!(h.state().pad.page, Some(Page::RampEditor));
    assert_eq!(h.state().ramp_draft.as_ref().unwrap().editing, Some(at));
    assert_eq!(
        vale_app::ui::pad::ramp_editor::title(h.state()),
        EDIT_RAMP_TITLE
    );
    type_text(&mut h, "Label 2", "Cfb");
    scroll_to_control(&mut h, SAVE_RAMP);
    tap(&mut h, SAVE_RAMP);
    assert_eq!(h.state().pad.page, Some(Page::Ramps));
    assert_eq!(h.state().ramps.custom().len(), 1);
    assert_eq!(h.state().ramps.custom()[0].name, "zones");
    assert_eq!(h.state().ramps.custom()[0].labels, ["", "Cfb", ""]);

    // The labels of a built-in ramp show, and they do not change.
    scroll_to_control(&mut h, KOPPEN);
    tap(&mut h, KOPPEN);
    assert!(control(&h, EDIT_RAMP).is_none());
    tap(&mut h, VIEW_LABELS);
    assert!(matches!(h.state().pad.page, Some(Page::RampLabels(_))));
    assert!(control(&h, "Label 1").is_none());
    screenshot::save(&mut h, "pad-koppen-labels");
}

/// The Height layer on the page of the color ramps, with the custom ramps
/// `names`.
fn ramps_page(names: &[&str]) -> Pad {
    let mut h = painted_pad(BOARDS[0]);
    open_height(&mut h);
    for name in names {
        let colors = vec![[33, 113, 181], [140, 81, 10]];
        h.state_mut().ramps.add(name, colors).unwrap();
    }
    h.state_mut().pad.page = Some(Page::Ramps);
    h.run_steps(3);
    h
}

fn custom_ramps(h: &Pad) -> Vec<String> {
    (h.state().ramps.custom().iter())
        .map(|r| r.name.clone())
        .collect()
}

#[test]
fn the_editor_of_a_custom_ramp_sets_its_sea_level() {
    use vale_app::ui::pad::ramp_editor::{SAVE_RAMP, SEA_LEVEL, SEA_LEVEL_DOWN, SEA_LEVEL_UP};
    use vale_app::ui::pad::raster::EDIT_RAMP;
    let mut h = ramps_page(&[]);
    // Teal sea colors are not mostly blue.
    let teal = [[23, 70, 66], [42, 107, 106], [90, 163, 154]];
    let land = [[111, 155, 85], [216, 201, 138]];
    let colors = [&teal[..], &land[..]].concat();
    h.state_mut().ramps.add("Coast", colors.clone()).unwrap();
    h.run_steps(3);
    let at = h.state().ramps.list().len() - 1;
    scroll_to_control(&mut h, "Coast");
    tap(&mut h, "Coast");
    tap(&mut h, EDIT_RAMP);
    assert_eq!(h.state().pad.page, Some(Page::RampEditor));
    assert!(control(&h, SEA_LEVEL_UP).is_none());

    // The switch shows the line of sea level, and its buttons move it.
    tap(&mut h, SEA_LEVEL);
    assert_eq!(h.state().ramp_draft.as_ref().unwrap().sea, Some(2));
    check_controls(&h, "the editor with a sea level");
    tap(&mut h, SEA_LEVEL_DOWN);
    assert_eq!(h.state().ramp_draft.as_ref().unwrap().sea, Some(3));
    let up = control(&h, SEA_LEVEL_UP).unwrap();
    let below = control(&h, &vale_app::ui::pad::ramp_editor::color_name(2)).unwrap();
    let above = control(&h, &vale_app::ui::pad::ramp_editor::color_name(3)).unwrap();
    assert!(below.bottom() <= up.top() && up.bottom() <= above.top());
    screenshot::save(&mut h, "pad-ramp-editor-sea");
    scroll_to_control(&mut h, SAVE_RAMP);
    tap(&mut h, SAVE_RAMP);
    assert_eq!(h.state().pad.page, Some(Page::Ramps));
    assert_eq!(h.state().ramps.list()[at].sea, Some(3));
    assert_eq!(h.state().ramps.list()[at].colors, colors);

    // The ramp colors all bands, with its sea colors below sea level.
    let before = h.state().globe.map.bands.clone();
    let sea = before.sea().unwrap();
    let bands = before.colors().len();
    scroll_to_control(&mut h, "Coast");
    tap(&mut h, "Coast");
    tap(&mut h, &format!("Fit to {bands} bands"));
    let after = h.state().globe.map.bands.clone();
    assert_eq!(after.colors()[0], teal[0]);
    assert_eq!(after.colors()[sea - 1], teal[2]);
    assert!(after.colors()[sea..].iter().all(|c| !teal.contains(c)));
}

#[test]
fn a_swipe_to_the_left_deletes_a_custom_ramp() {
    use vale_app::ui::pad::raster::DELETE_RAMP;
    let mut h = ramps_page(&["Sand", "Moss"]);
    swipe_left_from_top(&mut h, "Moss");
    tap(&mut h, "Delete Moss");
    assert_eq!(custom_ramps(&h), ["Sand"]);
    // The card of a custom ramp has no Delete button.
    scroll_to_control(&mut h, "Sand");
    tap(&mut h, "Sand");
    assert!(h.state().pad.style.ramp_card.is_some());
    assert!(control(&h, DELETE_RAMP).is_none());
    assert_eq!(custom_ramps(&h), ["Sand"]);
}

#[test]
fn a_swipe_to_the_left_renames_a_custom_ramp() {
    use vale_app::ui::pad::widgets::RENAME;
    let mut h = ramps_page(&["Sand", "Moss"]);
    let rename = |h: &mut Pad, row: &str, text: &str| {
        swipe_left_from_top(h, row);
        tap(h, &format!("{RENAME} {row}"));
        assert!(control(h, "Name").is_some());
        check_controls(h, "rename a ramp");
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(1);
        h.event(egui::Event::Text(text.to_owned()));
        h.run_steps(1);
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
    };
    rename(&mut h, "Sand", "Dunes");
    assert_eq!(custom_ramps(&h), ["Dunes", "Moss"]);
    assert!(control(&h, "Dunes").is_some());
    // The name of another ramp, custom or built-in, changes nothing.
    rename(&mut h, "Dunes", "Moss");
    rename(&mut h, "Dunes", "Viridis");
    assert_eq!(custom_ramps(&h), ["Dunes", "Moss"]);
    // A built-in ramp has no Rename.
    swipe_left_from_top(&mut h, "Viridis");
    assert!(control(&h, &format!("{RENAME} Viridis")).is_none());
}

#[test]
fn a_built_in_ramp_swipes_to_duplicate_only() {
    use vale_app::ui::pad::raster::{DELETE_RAMPS, DUPLICATE, DUPLICATE_RAMP};
    use vale_app::ui::pad::widgets::RENAME;
    let mut h = ramps_page(&["Sand"]);
    let before = control(&h, "Viridis").unwrap();
    swipe_left_from_top(&mut h, "Viridis");
    assert!(control(&h, &format!("{DUPLICATE} Viridis")).is_some());
    assert!(control(&h, &format!("{RENAME} Viridis")).is_none());
    assert!(control(&h, "Delete Viridis").is_none());
    check_controls(&h, "the swipe of a built-in ramp");
    swipe_right(&mut h, "Viridis");
    assert!(h.state().pad.style.ramp_list.picked.is_empty());
    assert!(control(&h, DELETE_RAMPS).is_none());
    assert_eq!(control(&h, "Viridis"), Some(before));

    // A custom ramp swipes to Duplicate, Rename, and Delete.
    swipe_left_from_top(&mut h, "Sand");
    for name in [DUPLICATE, RENAME, "Delete"] {
        assert!(control(&h, &format!("{name} Sand")).is_some(), "{name}");
    }
    check_controls(&h, "the swipe of a custom ramp");
    screenshot::save(&mut h, "pad-ramp-swipe");
    // The card of a ramp has no Duplicate. The first tap closes the open
    // row, and the next one opens the card.
    while h.state().pad.style.ramp_card.is_none() {
        tap(&mut h, "Sand");
    }
    assert!(control(&h, DUPLICATE_RAMP).is_none());
}

#[test]
fn delete_ramps_deletes_the_selected_custom_ramps() {
    use vale_app::ui::pad::list::{DESELECT_ALL, SELECT_ALL};
    use vale_app::ui::pad::raster::DELETE_RAMPS;
    let mut h = ramps_page(&["Sand", "Moss", "Ash"]);
    swipe_right(&mut h, "Sand");
    swipe_right(&mut h, "Ash");
    for name in [SELECT_ALL, DELETE_RAMPS, DESELECT_ALL] {
        assert!(control(&h, name).is_some(), "{name}");
    }
    tap(&mut h, DELETE_RAMPS);
    assert_eq!(custom_ramps(&h), ["Moss"]);
    assert!(control(&h, DELETE_RAMPS).is_none());
}

/// Opens the page of the color ramps of the height layer.
fn open_ramps_page(h: &mut Pad) -> RasterId {
    use vale_app::ui::pad::raster::COLOR_RAMPS;
    let height = open_height(h);
    open_stops(h);
    scroll_to_row(h, COLOR_RAMPS);
    tap(h, COLOR_RAMPS);
    assert_eq!(h.state().pad.page, Some(Page::Ramps));
    height
}

/// Opens the editor of a new ramp from the page of the color ramps.
fn open_new_ramp(h: &mut Pad) -> RasterId {
    use vale_app::ui::pad::raster::NEW_RAMP;
    let height = open_ramps_page(h);
    scroll_to_control(h, NEW_RAMP);
    tap(h, NEW_RAMP);
    assert_eq!(h.state().pad.page, Some(Page::RampEditor));
    height
}

#[test]
fn the_card_of_a_ramp_on_the_globe_has_no_choice_of_the_frame_bands() {
    use vale_app::ui::pad::raster::SCOPE_NAMES;
    let mut h = painted_pad(BOARDS[0]);
    open_ramps_page(&mut h);
    scroll_to_control(&mut h, "Viridis");
    tap(&mut h, "Viridis");
    assert!(h.state().pad.style.ramp_card.is_some());
    assert!(control(&h, "Sea").is_some());
    for name in SCOPE_NAMES {
        assert!(control(&h, name).is_none(), "{name}");
    }
}

#[test]
fn save_as_ramp_opens_the_editor_with_the_band_colors_and_names() {
    use vale_app::ui::pad::ramp_editor::SAVE_RAMP;
    use vale_app::ui::pad::raster::SAVE_AS_RAMP;
    let mut h = painted_pad(BOARDS[0]);
    open_height(&mut h);
    open_stops(&mut h);
    h.state_mut().globe.map.bands.set_name(0, "Deep sea");
    let bands = h.state().globe.map.bands.clone();
    scroll_to_row(&mut h, SAVE_AS_RAMP);
    tap(&mut h, SAVE_AS_RAMP);
    assert_eq!(h.state().pad.page, Some(Page::RampEditor));
    let draft = h.state().ramp_draft.clone().unwrap();
    assert_eq!(draft.name, "Height");
    assert_eq!(draft.colors, bands.colors());
    assert_eq!(draft.labels[0], "Deep sea");
    assert!(!draft.qualitative);
    assert!(control(&h, "Back to Color stops").is_some());
    scroll_to_control(&mut h, SAVE_RAMP);
    tap(&mut h, SAVE_RAMP);
    assert_eq!(h.state().pad.page, Some(Page::Ramps));
    let ramp = h.state().ramps.list().last().unwrap().clone();
    assert_eq!(ramp.name, "Height");
    assert_eq!(ramp.colors, bands.colors());
    assert_eq!(ramp.labels[0], "Deep sea");
    assert!(!ramp.built_in);
}

#[test]
fn a_new_ramp_is_built_color_by_color() {
    use vale_app::ui::pad::ramp_editor::{
        ADD_COLOR, MOVE_UP, QUALITATIVE, RAMP_NAME, REMOVE_COLOR, SAVE_RAMP, color_name, label_name,
    };
    let mut h = painted_pad(BOARDS[0]);
    open_new_ramp(&mut h);
    let draft = h.state().ramp_draft.clone().unwrap();
    assert_eq!(draft.colors, [[255; 3], [0; 3]]);
    check_controls(&h, "the editor of a new ramp");
    type_text(&mut h, RAMP_NAME, "Zones");
    tap(&mut h, QUALITATIVE);

    // A tap on a swatch selects its row and opens the picker beside the
    // dock.
    tap(&mut h, &color_name(1));
    assert_eq!(h.state().ramp_draft.as_ref().unwrap().selected, Some(1));
    assert!(control(&h, &color_name(1)).is_some());
    assert!(h.state().pad.color_page.open.as_ref().unwrap().beside);
    type_keys(&mut h, &format!("{} hex", color_name(1)), "336699");
    assert_eq!(
        h.state().ramp_draft.as_ref().unwrap().colors[1],
        [0x33, 0x66, 0x99]
    );
    close_picker(&mut h);
    assert_eq!(h.state().ramp_draft.as_ref().unwrap().selected, Some(1));
    // At two colors, a color cannot go.
    scroll_to_control(&mut h, REMOVE_COLOR);
    assert!(disabled(&h, REMOVE_COLOR));

    // "Add color" copies the selected color after it, and selects the copy.
    scroll_to_control(&mut h, ADD_COLOR);
    tap(&mut h, ADD_COLOR);
    let draft = h.state().ramp_draft.clone().unwrap();
    assert_eq!(
        draft.colors,
        [[255; 3], [0x33, 0x66, 0x99], [0x33, 0x66, 0x99]]
    );
    assert_eq!(draft.selected, Some(2));
    scroll_to_control(&mut h, &color_name(2));
    tap(&mut h, &color_name(2));
    type_keys(&mut h, &format!("{} hex", color_name(2)), "AA0000");
    close_picker(&mut h);
    scroll_to_control(&mut h, MOVE_UP);
    tap(&mut h, MOVE_UP);
    let draft = h.state().ramp_draft.clone().unwrap();
    assert_eq!(draft.colors[1], [0xaa, 0, 0]);
    assert_eq!(draft.selected, Some(1));
    scroll_to_control(&mut h, &label_name(1));
    type_text(&mut h, &label_name(1), "Red");
    check_controls(&h, "the editor of a new ramp with a selected color");
    screenshot::save(&mut h, "pad-ramp-editor");

    scroll_to_control(&mut h, SAVE_RAMP);
    tap(&mut h, SAVE_RAMP);
    assert_eq!(h.state().pad.page, Some(Page::Ramps));
    assert_eq!(h.state().ramp_draft, None);
    let ramp = h.state().ramps.custom().last().unwrap().clone();
    assert_eq!(ramp.name, "Zones");
    assert!(ramp.qualitative);
    assert_eq!(ramp.colors, [[255; 3], [0xaa, 0, 0], [0x33, 0x66, 0x99]]);
    assert_eq!(ramp.labels, ["", "Red", ""]);
    assert!(h.query_by_label("Added Zones (3 colors)").is_some());
}

#[test]
fn duplicate_copies_a_built_in_ramp_and_its_labels() {
    use vale_app::ramps::KOPPEN;
    use vale_app::ui::pad::ramp_editor::SAVE_RAMP;
    use vale_app::ui::pad::raster::DUPLICATE;
    let mut h = painted_pad(BOARDS[0]);
    open_ramps_page(&mut h);
    let koppen = h
        .state()
        .ramps
        .list()
        .iter()
        .find(|r| r.name == KOPPEN)
        .cloned()
        .unwrap();
    swipe_left_from_top(&mut h, KOPPEN);
    tap(&mut h, &format!("{DUPLICATE} {KOPPEN}"));
    assert_eq!(h.state().pad.page, Some(Page::RampEditor));
    assert!(control(&h, "Back to Color ramps").is_some());
    let draft = h.state().ramp_draft.clone().unwrap();
    assert_eq!(draft.name, format!("{KOPPEN} copy"));
    scroll_to_control(&mut h, SAVE_RAMP);
    tap(&mut h, SAVE_RAMP);
    let ramp = h.state().ramps.custom().last().unwrap().clone();
    assert_eq!(ramp.name, format!("{KOPPEN} copy"));
    assert_eq!(ramp.colors, koppen.colors);
    assert_eq!(ramp.labels, koppen.labels);
    assert_eq!(ramp.qualitative, koppen.qualitative);
    assert!(!ramp.built_in);
}

#[test]
fn back_from_the_ramp_editor_adds_no_ramp() {
    use vale_app::ui::pad::ramp_editor::RAMP_NAME;
    let mut h = painted_pad(BOARDS[0]);
    open_new_ramp(&mut h);
    let count = h.state().ramps.list().len();
    type_text(&mut h, RAMP_NAME, "Zones");
    tap(&mut h, "Back to Color ramps");
    assert_eq!(h.state().pad.page, Some(Page::Ramps));
    assert_eq!(h.state().ramp_draft, None);
    assert_eq!(h.state().ramps.list().len(), count);
}

#[test]
fn save_ramp_is_off_for_a_blank_or_taken_name() {
    use vale_app::ui::pad::ramp_editor::{RAMP_NAME, SAVE_RAMP};
    let mut h = painted_pad(BOARDS[0]);
    open_new_ramp(&mut h);
    scroll_to_control(&mut h, SAVE_RAMP);
    assert!(disabled(&h, SAVE_RAMP));
    scroll_to_control(&mut h, RAMP_NAME);
    type_text(&mut h, RAMP_NAME, "Viridis");
    scroll_to_control(&mut h, SAVE_RAMP);
    assert!(disabled(&h, SAVE_RAMP));
    scroll_to_control(&mut h, RAMP_NAME);
    type_text(&mut h, RAMP_NAME, "Mine");
    scroll_to_control(&mut h, SAVE_RAMP);
    assert!(!disabled(&h, SAVE_RAMP));
}

#[test]
fn duplicate_from_classify_returns_to_its_ramps() {
    use vale_app::ui::pad::ramp_editor::SAVE_RAMP;
    use vale_app::ui::pad::raster::DUPLICATE;
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    open_classify(&mut h, "Rivers");
    scroll_to_control(&mut h, "featurecla");
    tap(&mut h, "featurecla");
    scroll_to_control(&mut h, "Bold");
    tap(&mut h, "Bold");
    assert_eq!(h.state().pad.page, Some(Page::Ramps));
    swipe_left_from_top(&mut h, "Viridis");
    tap(&mut h, &format!("{DUPLICATE} Viridis"));
    assert_eq!(h.state().pad.page, Some(Page::RampEditor));
    tap(&mut h, "Back to Color ramps");
    assert_eq!(h.state().pad.page, Some(Page::Ramps));

    swipe_left_from_top(&mut h, "Viridis");
    tap(&mut h, &format!("{DUPLICATE} Viridis"));
    scroll_to_control(&mut h, SAVE_RAMP);
    tap(&mut h, SAVE_RAMP);
    assert_eq!(h.state().pad.page, Some(Page::Ramps));
    assert_eq!(h.state().pad.layer, Some(LayerRef::Vector(rivers)));
    assert_eq!(
        h.state().ramps.custom().last().unwrap().name,
        "Viridis copy"
    );
    assert!(h.state().ramp_note.as_ref().is_some_and(|n| !n.warning));
    tap(&mut h, "Back to Classify");
    assert_eq!(h.state().pad.page, Some(Page::Classify));
}

#[test]
fn the_ramp_card_offers_spacing_by_area_under_new() {
    use vale_app::ui::pad::raster::{BALANCE, COLOR_RAMPS, INTERVAL, ROUND_TO, SPACING};
    let mut h = painted_pad(BOARDS[0]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    scroll_to_row(&mut h, COLOR_RAMPS);
    tap(&mut h, COLOR_RAMPS);
    scroll_to_control(&mut h, "Viridis");
    tap(&mut h, "Viridis");
    assert!(h.state().pad.style.ramp_card.is_some());
    // Keep has no spacing.
    assert!(control(&h, "Area").is_none());

    // New shows the spacing, on Even.
    tap(&mut h, "New");
    assert!(control(&h, "Even").is_some() && control(&h, "Area").is_some());
    assert!(control(&h, "Series").is_none());
    assert!(control(&h, &format!("{INTERVAL} value")).is_none());
    assert!(control(&h, BALANCE).is_none());
    check_controls(&h, &format!("with {SPACING} on the card of a ramp"));

    // Area shows the rounding and the interval.
    tap(&mut h, "Area");
    for name in ["Series", "Interval"] {
        assert!(control(&h, name).is_some(), "{ROUND_TO}: {name}");
    }
    for name in ["Increase", "Decrease"] {
        assert!(control(&h, &format!("{name} {INTERVAL}")).is_some());
    }
    assert!(control(&h, &format!("{INTERVAL} value")).is_some());
    assert!(control(&h, BALANCE).is_some());
    check_controls(&h, "with Area on the card of a ramp");
    // The interval starts on the value of 1, 2, 5, 10, and so on that is
    // nearest to 1/200 of the range.
    let bands = h.state().globe.map.bands.clone();
    let start = vale_terrain::default_interval(bands.min(), bands.max());
    assert_eq!(start, 50.0);
    let card = h.state().pad.style.ramp_card.unwrap();
    let texts = painted_texts(&h);
    assert!(
        texts
            .iter()
            .any(|(t, r)| t == "50 m" && card.contains_rect(*r)),
        "{texts:?}"
    );
    screenshot::save(&mut h, "pad-ramp-card-area");

    // Make places round stops, with the balance in the middle.
    tap(&mut h, "Interval");
    let make = (h.state().pad.controls.iter())
        .map(|c| c.name.clone())
        .find(|n| n.starts_with("Make "))
        .unwrap();
    let count: usize = make.split_whitespace().nth(1).unwrap().parse().unwrap();
    tap(&mut h, &make);
    assert_eq!(h.state().pad.style.ramp_card, None);
    let made = h.state().globe.map.bands.clone();
    let stops = made.stops();
    let inner = &stops[1..stops.len() - 1];
    assert!(!inner.is_empty());
    assert!(inner.iter().all(|s| s.value % 50.0 == 0.0), "{inner:?}");
    let ramps = h.state().ramps.list();
    let at = ramps.iter().position(|r| r.name == "Viridis").unwrap();
    let part = bands.ramp_part(&ramps[at].colors());
    let how = RampApply::Area {
        count,
        round: vale_terrain::Round::Interval,
        interval: 50.0,
        balance: 0.5,
    };
    *h.state_mut().globe.bands_mut(height).unwrap() = bands;
    h.state_mut()
        .apply_ramp(height, at, how, part, None)
        .unwrap();
    assert_eq!(h.state().globe.map.bands.stops(), made.stops());
}

#[test]
fn the_ramp_card_is_as_tall_as_its_contents() {
    use vale_app::ui::pad::raster::COLOR_RAMPS;
    let mut h = painted_pad(BOARDS[0]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    scroll_to_row(&mut h, COLOR_RAMPS);
    tap(&mut h, COLOR_RAMPS);
    // A custom ramp has the button that opens the editor below the button
    // that applies it.
    let colors = [[33, 113, 181], [116, 196, 118], [140, 81, 10]];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("legend.png");
    let legend = image::RgbImage::from_fn(90, 12, |x, _| image::Rgb(colors[x as usize / 30]));
    legend.save(&path).unwrap();
    h.state_mut()
        .run_action(Action::ImportRamp(Some(height), path));
    h.run();
    scroll_to_control(&mut h, "legend");
    tap(&mut h, "legend");
    for choice in [None, Some("New"), Some("Area"), Some("Keep")] {
        if let Some(choice) = choice {
            tap(&mut h, choice);
        }
        let card = h.state().pad.style.ramp_card.unwrap();
        let last = (h.state().pad.controls.iter())
            .filter(|c| card.contains(c.rect.center_top() + vec2(0.0, 1.0)))
            .max_by(|a, b| a.rect.bottom().total_cmp(&b.rect.bottom()))
            .unwrap();
        assert!(card.contains_rect(last.rect), "{choice:?}: {}", last.name);
    }
}

#[test]
fn the_ramp_card_scrolls_on_a_short_screen() {
    use vale_app::ui::pad::raster::COLOR_RAMPS;
    let mut h = painted_pad((1194.0, 480.0));
    open_height(&mut h);
    open_stops(&mut h);
    scroll_to_row(&mut h, COLOR_RAMPS);
    tap(&mut h, COLOR_RAMPS);
    scroll_to_control(&mut h, "Viridis");
    tap(&mut h, "Viridis");
    tap(&mut h, "New");
    tap(&mut h, "Area");
    let make = |h: &Pad| {
        let card = h.state().pad.style.ramp_card.unwrap();
        (h.state().pad.controls.iter())
            .find(|c| c.name.starts_with("Make ") && card.contains_rect(c.rect))
            .map(|c| c.name.clone())
    };
    assert_eq!(make(&h), None);
    for _ in 0..8 {
        if make(&h).is_some() {
            break;
        }
        let card = h.state().pad.style.ramp_card.unwrap();
        let from = card.left_top() + vec2(30.0, 30.0);
        drag(&mut h, from, from - vec2(0.0, 80.0), None);
    }
    let name = make(&h).expect("the card scrolls to its button");
    let before = h.state().globe.map.bands.clone();
    tap(&mut h, &name);
    assert_eq!(h.state().pad.style.ramp_card, None);
    assert_ne!(h.state().globe.map.bands.stops(), before.stops());
}

#[test]
fn an_imported_ramp_stays_in_the_list_and_applies_from_its_card() {
    use vale_app::ui::pad::raster::{
        BAND_COUNT, COLOR_RAMPS, DELETE_RAMP, EDIT_RAMP, IMPORT_RAMP, REVERSE_RAMP,
    };
    let mut h = painted_pad(BOARDS[0]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    scroll_to_row(&mut h, COLOR_RAMPS);
    // The ramps have their own page in the Layers panel.
    tap(&mut h, COLOR_RAMPS);
    assert_eq!(h.state().pad.page, Some(Page::Ramps));
    tap(&mut h, IMPORT_RAMP);
    assert!(
        h.state()
            .actions
            .contains(&Action::ImportRampDialog(Some(height)))
    );
    h.state_mut().actions.clear();

    let colors = [[33, 113, 181], [116, 196, 118], [140, 81, 10]];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("legend.png");
    let legend = image::RgbImage::from_fn(90, 12, |x, _| image::Rgb(colors[x as usize / 30]));
    legend.save(&path).unwrap();
    let before = h.state().globe.map.bands.clone();
    h.state_mut()
        .run_action(Action::ImportRamp(Some(height), path));
    h.run();
    // The import changes no layer.
    assert_eq!(h.state().globe.map.bands, before);
    assert_eq!(h.state().ramps.custom().len(), 1);
    assert!(h.query_by_label("Added legend (3 colors)").is_some());

    // The card starts on Keep, with one button that keeps the stops, and
    // the button that opens the editor.
    let bands = before.stops().len() - 1;
    scroll_to_control(&mut h, "legend");
    tap(&mut h, "legend");
    assert!(h.state().pad.style.ramp_card.is_some());
    check_controls(&h, "with the card of a ramp");
    assert!(control(&h, &format!("Fit to {bands} bands")).is_some());
    assert!(control(&h, &format!("Increase {BAND_COUNT}")).is_none());
    assert!(control(&h, EDIT_RAMP).is_some());
    assert!(control(&h, REVERSE_RAMP).is_none() && control(&h, DELETE_RAMP).is_none());
    // New shows the stepper and makes new stops.
    tap(&mut h, "New");
    check_controls(&h, "with the card of a ramp on New");
    assert!(control(&h, &format!("Fit to {bands} bands")).is_none());
    tap(&mut h, "Make 3 bands");
    let found: Vec<_> = h
        .state()
        .globe
        .map
        .bands
        .bands()
        .iter()
        .map(|b| b.color)
        .collect();
    assert_eq!(found, colors);
    assert_eq!(h.state().pad.style.ramp_card, None);

    // The stepper sets the number of new bands.
    scroll_to_control(&mut h, "legend");
    tap(&mut h, "legend");
    tap(&mut h, "New");
    assert!(control(&h, &format!("Increase {BAND_COUNT}")).is_some());
    // The value field of the stepper has a keypad.
    tap(&mut h, &format!("{BAND_COUNT} value"));
    tap(&mut h, &format!("{BAND_COUNT} value 5"));
    tap(&mut h, &format!("{BAND_COUNT} value Done"));
    tap(&mut h, "Make 5 bands");
    let made = h.state().globe.map.bands.clone();
    assert_eq!(made.colors().len(), 5);
    assert_eq!(made.colors()[0], colors[0]);
    assert_eq!(made.colors()[4], colors[2]);

    swipe_left_from_top(&mut h, "legend");
    tap(&mut h, "Delete legend");
    assert!(h.state().ramps.custom().is_empty());
    assert_eq!(h.state().globe.map.bands.bands().len(), 5);

    // A built-in ramp applies, but it does not change.
    scroll_to_control(&mut h, "Viridis");
    tap(&mut h, "Viridis");
    assert!(h.state().pad.style.ramp_card.is_some());
    assert!(control(&h, EDIT_RAMP).is_none());
    tap(&mut h, "Viridis");

    // A ramp with no blue colors changes only the land.
    let land = [[116, 196, 118], [140, 81, 10], [246, 244, 240]];
    let path = dir.path().join("land.png");
    let legend = image::RgbImage::from_fn(90, 12, |x, _| image::Rgb(land[x as usize / 30]));
    legend.save(&path).unwrap();
    h.state_mut()
        .run_action(Action::ImportRamp(Some(height), path));
    h.run();
    scroll_to_control(&mut h, "land");
    tap(&mut h, "land");
    check_controls(&h, "with the card of a land ramp");
    tap(&mut h, "New");
    screenshot::save(&mut h, "pad-ramp-card");
    // The user can choose another part.
    tap(&mut h, "Sea");
    assert!(control(&h, "Make 3 sea bands").is_some());
    tap(&mut h, "Land");
    tap(&mut h, "Make 3 land bands");
    let found: Vec<_> = h
        .state()
        .globe
        .map
        .bands
        .bands()
        .iter()
        .map(|b| b.color)
        .collect();
    // The two sea bands of the five bands keep the one sea color.
    assert_eq!(found, [colors[0], colors[0], land[0], land[1], land[2]]);

    let path = dir.path().join("none.png");
    h.state_mut()
        .run_action(Action::ImportRamp(Some(height), path));
    h.run();
    assert!(h.state().ramp_note.as_ref().is_some_and(|n| n.warning));

    // The back arrow goes back to the page of the color stops.
    tap(&mut h, "Back to Color stops");
    assert_eq!(h.state().pad.page, Some(Page::Stops));
    assert_eq!(h.state().pad.layer, Some(LayerRef::Raster(height)));
}
