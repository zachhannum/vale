//! The label classes of a map and their options.

use crate::*;

/// A finger holds the row `name` until it lifts, drags it to `to`, and
/// lets it go.
fn hold_drag(h: &mut Pad, name: &str, to: Pos2) {
    let from = control(h, name)
        .unwrap_or_else(|| panic!("no row `{name}`"))
        .center();
    touch(h, 1, egui::TouchPhase::Start, from, None);
    // The hold lasts 0.4 seconds, and a frame lasts 0.05 seconds.
    h.run_steps(10);
    for i in 1..=12 {
        let pos = from.lerp(to, i as f32 / 12.0);
        touch(h, 1, egui::TouchPhase::Move, pos, None);
        h.step();
    }
    touch(h, 1, egui::TouchPhase::End, to, None);
    h.run_steps(3);
}

/// A page with a main frame and an inset frame, with their labels.
fn labeled_inset_pad(size: (f32, f32)) -> Pad {
    inset_pad_with(labeled_state(), size)
}

#[test]
fn a_conic_projection_has_two_parallels_and_an_oblique_aspect_a_tilt() {
    let mut h = inset_pad(BOARDS[0]);
    let map = frame(&h, 1).map;
    show_tab(&mut h, "Projection");
    assert!(control(&h, FIRST_PARALLEL).is_none());
    tap(&mut h, PROJECTION);
    tap(&mut h, ProjectionKind::LambertConformal.name());
    h.run_steps(2);
    assert!(control(&h, FIRST_PARALLEL).is_some());
    let spec = h.state().doc.projection(map);
    assert_eq!((spec.lat1, spec.lat2), (30.0, 60.0));

    tap(&mut h, PROJECTION);
    tap(&mut h, ProjectionKind::EqualEarth.name());
    h.run_steps(2);
    assert!(control(&h, FIRST_PARALLEL).is_none());
    assert_eq!(h.state().doc.projection(map).azimuth, None);
    tap(&mut h, OBLIQUE);
    h.run_steps(2);
    assert!(h.state().doc.projection(map).azimuth.is_some());
    let state = h.state_mut();
    let text = state.doc.project.atlas.map(map).unwrap().projection.clone();
    assert!(text.starts_with("+proj=ob_tran +o_proj=eqearth"), "{text}");
    assert!(state.pipeline.projection(&state.doc, map).is_ok());
    tap(&mut h, OBLIQUE);
    h.run_steps(2);
    assert_eq!(h.state().doc.projection(map).azimuth, None);
}

/// Types an expression in place of the text of a label class, in the
/// Code view of the text.
fn type_code(h: &mut Pad, text: &str) {
    use vale_app::ui::pad::label_text::CODE;
    let field = format!("{TEXT} code");
    if control(h, &field).is_none() {
        nudge_up_to(h, CODE);
        scroll_to(h, CODE);
        tap(h, CODE);
    }
    type_text(h, &field, text);
}

/// The label runs of a frame of the open page.
fn label_runs(h: &mut Pad, index: usize) -> Vec<vale_render::GlyphRun> {
    (frame_items(h, index).into_iter())
        .filter_map(|i| match i {
            Item::Glyphs(g) => Some(g),
            _ => None,
        })
        .collect()
}

/// The color of the labels of the places in the sample.
const PLACES_COLOR: vale_render::Color = vale_render::Color::rgb(30, 30, 30);

/// The texts of the labels of a frame in the color of the places.
fn place_texts(h: &mut Pad, index: usize) -> Vec<String> {
    (label_runs(h, index).into_iter())
        .filter(|g| g.color == PLACES_COLOR)
        .map(|g| g.text)
        .collect()
}

fn uppercase(text: &str) -> bool {
    text.chars().any(char::is_alphabetic) && text == text.to_uppercase()
}

/// A pad with one frame and its Labels tab.
fn labels_pad(size: (f32, f32)) -> Pad {
    labels_pad_with(state(), size)
}

#[test]
fn the_labels_tab_makes_a_label_class() {
    use vale_app::ui::FontTarget;
    use vale_app::ui::pad::fonts::FONT;
    let mut h = labeled_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    let places = layer_id(&h, "Places");
    assert_eq!(classes(&h, map, "Places").len(), 1);
    tap(&mut h, ADD_CLASS);
    assert_eq!(h.state().atlas.open_class(), Some((places, 1)));
    // The default class stays.
    let list = classes(&h, map, "Places");
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].name, "Places");
    assert_eq!(list[1].name, "Class 1");

    type_code(&mut h, "upper(name)");
    scroll_to(&mut h, FONT);
    tap(&mut h, FONT);
    let target = FontTarget::Class(map, places, 1);
    assert!(h.state().actions.contains(&Action::PickFont(target)));
    h.state_mut()
        .run_action(Action::SetFont(target, "Noto Serif".into()));
    h.run_steps(2);
    // 14 pt, a size that fits the frame.
    set_number(&mut h, LABEL_SIZE, "14");
    scroll_to(&mut h, COLOR);
    tap(&mut h, COLOR);
    let shade = format!("{COLOR} shade");
    scroll_to(&mut h, &shade);
    let square = control(&h, &shade).unwrap();
    tap_with(&mut h, square.right_top() + vec2(-4.0, 4.0), Input::Finger);
    close_picker(&mut h);
    scroll_to(&mut h, HALO);
    tap(&mut h, HALO);
    assert!(!classes(&h, map, "Places")[1].halo);
    tap(&mut h, HALO);

    let class = classes(&h, map, "Places")[1].clone();
    assert_eq!(class.text, "upper(name)");
    assert_eq!(class.font.as_deref(), Some("Noto Serif"));
    assert!(
        class.size > 11.0 && class.size == class.size.round(),
        "{}",
        class.size
    );
    assert_ne!(class.color, PLACES_COLOR);
    assert!(class.halo);
    let runs = label_runs(&mut h, 0);
    let ours: Vec<_> = (runs.iter()).filter(|g| g.color == class.color).collect();
    assert!(!ours.is_empty());
    // A label that does not fit can take a smaller font.
    assert!(ours.iter().any(|g| f64::from(g.font_size) == class.size));
    for g in ours {
        assert!(uppercase(&g.text), "{}", g.text);
        assert!(f64::from(g.font_size) <= class.size, "{}", g.text);
    }
}

#[test]
fn the_placement_choices_match_the_feature_type() {
    use vale_style::LabelPlacement;
    let mut h = labels_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    let names = |kind| LabelPlacement::choices(kind).iter().map(|p| p.name());
    tap(&mut h, "Places");
    tap(&mut h, SEGMENTS[1].0);
    tap(&mut h, PLACEMENT);
    for name in names(GeometryKind::Point) {
        assert!(control(&h, name).is_some(), "{name}");
    }
    for name in names(GeometryKind::Line) {
        assert!(control(&h, name).is_none(), "{name}");
    }
    tap(&mut h, LabelPlacement::Around.name());
    assert_eq!(
        classes(&h, map, "Places")[0].placement,
        LabelPlacement::Around
    );
    tap(&mut h, "Back to Labels");
    tap(&mut h, "Rivers");
    assert!(control(&h, PLACEMENT).is_none());
    tap(&mut h, SEGMENTS[1].0);
    tap(&mut h, PLACEMENT);
    for name in names(GeometryKind::Line) {
        assert!(control(&h, name).is_some(), "{name}");
    }
    for name in names(GeometryKind::Point) {
        assert!(control(&h, name).is_none(), "{name}");
    }
    tap(&mut h, "Back to Rivers");
    tap(&mut h, "Back to Labels");

    // A class that moves to a line layer gets a line placement.
    tap(&mut h, "Places");
    tap(&mut h, LAYER);
    assert!(control(&h, "Places").is_some());
    assert!(control(&h, "Land").is_some());
    tap(&mut h, "Rivers");
    assert!(classes(&h, map, "Places").is_empty());
    let rivers = classes(&h, map, "Rivers");
    assert_eq!(rivers.len(), 2);
    assert_eq!(rivers[1].name, "Places");
    assert_eq!(rivers[1].placement, LabelPlacement::AboveOrBelow);
    assert_eq!(
        h.state().atlas.open_class(),
        Some((layer_id(&h, "Rivers"), 1))
    );
}

#[test]
fn the_size_stepper_of_a_class_moves_one_step_and_a_typed_size_stays_in_the_range() {
    use vale_app::ui::pad::labels::SIZES;
    let mut h = labels_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    let size = |h: &Pad| classes(h, map, "Places")[0].size;
    tap(&mut h, "Places");
    let before = size(&h);
    scroll_to(&mut h, &format!("Increase {LABEL_SIZE}"));
    step(&mut h, LABEL_SIZE, true);
    assert_eq!(size(&h), before + 1.0);
    step(&mut h, LABEL_SIZE, false);
    assert_eq!(size(&h), before);
    set_number(&mut h, LABEL_SIZE, "200");
    assert_eq!(size(&h), SIZES.1);
    set_number(&mut h, LABEL_SIZE, "1");
    assert_eq!(size(&h), SIZES.0);
}

#[test]
fn a_change_of_a_class_places_the_labels_again_while_you_edit() {
    let mut h = labeled_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    tap(&mut h, "Places");
    scroll_to(&mut h, &format!("Increase {LABEL_SIZE}"));
    let composes = h.state().atlas.composes;
    // A hold on the plus button of the size repeats.
    let plus = control(&h, &format!("Increase {LABEL_SIZE}"))
        .unwrap()
        .center();
    drag_steps(&mut h, plus, plus, Input::Finger, 12);
    // The finger is still down.
    let size = classes(&h, map, "Places")[0].size;
    assert_ne!(size, 11.0);
    assert!(h.state().atlas.composes > composes);
    let runs = label_runs(&mut h, 0);
    let places: Vec<_> = runs.iter().filter(|g| g.color == PLACES_COLOR).collect();
    assert!(!places.is_empty());
    // A label that does not fit can take a smaller font.
    assert!(places.iter().any(|g| f64::from(g.font_size) == size));
    assert!(places.iter().all(|g| f64::from(g.font_size) <= size));
    release(&mut h, plus, Input::Finger);

    // One edit of the text, and the field keeps the focus.
    let composes = h.state().atlas.composes;
    type_code(&mut h, "upper(name)");
    assert_eq!(classes(&h, map, "Places")[0].text, "upper(name)");
    assert!(h.state().atlas.composes > composes);
    let texts = place_texts(&mut h, 0);
    assert!(
        !texts.is_empty() && texts.iter().all(|t| uppercase(t)),
        "{texts:?}"
    );
    // A text that is not an expression waits and keeps the labels.
    type_code(&mut h, "upper(");
    assert!(control(&h, &format!("{TEXT} code")).is_some());
    assert_eq!(classes(&h, map, "Places")[0].text, "upper(name)");
}

#[test]
fn two_maps_label_one_layer_with_their_own_classes() {
    let mut h = labeled_inset_pad(BOARDS[0]);
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
    show_tab(&mut h, FRAME_TABS[3]);
    tap(&mut h, "Places");
    type_code(&mut h, "upper(name)");
    assert_eq!(classes(&h, inset, "Places")[0].text, "upper(name)");
    assert_eq!(classes(&h, main, "Places")[0].text, "name");
    assert!(
        h.state()
            .doc
            .project
            .atlas
            .map(main)
            .unwrap()
            .labels
            .is_empty()
    );
    let main_texts = place_texts(&mut h, 0);
    let inset_texts = place_texts(&mut h, 1);
    assert!(main_texts.iter().any(|t| !uppercase(t)), "{main_texts:?}");
    assert!(!inset_texts.is_empty());
    assert!(inset_texts.iter().all(|t| uppercase(t)), "{inset_texts:?}");
}

#[test]
fn each_frame_of_a_map_places_labels_with_its_classes() {
    let mut h = labeled_inset_pad(BOARDS[0]);
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).id);
    let atlas = &mut h.state_mut().doc.project.atlas;
    atlas.frame_mut(inset).unwrap().map = main;
    h.run_steps(2);
    show_tab(&mut h, FRAME_TABS[3]);
    tap(&mut h, "Places");
    type_code(&mut h, "upper(name)");
    for index in 0..2 {
        let texts = place_texts(&mut h, index);
        assert!(!texts.is_empty(), "frame {index}");
        assert!(texts.iter().all(|t| uppercase(t)), "{index}: {texts:?}");
    }
}

#[test]
fn the_controls_of_the_labels_tab_work_with_a_finger() {
    use vale_app::ui::atlas::ClassSegment;
    use vale_app::ui::pad::filter::ADD_CONDITION;
    use vale_style::LabelPlacement;
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = labels_pad(size);
        let map = frame(&h, 0).map;
        check_controls(&h, &format!("{what}: labels tab"));
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-atlas-label-list");
        }
        tap(&mut h, ADD_CLASS);
        assert_eq!(classes(&h, map, "Places").len(), 2, "{what}");
        check_controls(&h, &format!("{what}: class"));
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-atlas-label-class");
        }
        tap(&mut h, LAYER);
        check_controls(&h, &format!("{what}: layer page"));
        tap(&mut h, "Back to Class 1");

        scroll_to(&mut h, ADD_CONDITION);
        tap(&mut h, ADD_CONDITION);
        check_controls(&h, &format!("{what}: condition"));
        scroll_to(&mut h, "Field 1");
        tap(&mut h, "Field 1");
        check_controls(&h, &format!("{what}: field menu"));
        pick_in_menu(&mut h, "scalerank");
        scroll_to(&mut h, "Value 1");
        tap(&mut h, "Value 1");
        scroll_to(&mut h, "Value 1 Done");
        check_controls(&h, &format!("{what}: condition keypad"));
        nudge_up_to(&mut h, "Value 1 2");
        tap(&mut h, "Value 1 2");
        tap(&mut h, "Value 1 Done");
        assert_eq!(classes(&h, map, "Places")[1].filter, "scalerank = 2");

        scroll_to(&mut h, STYLE);
        tap(&mut h, STYLE);
        check_controls(&h, &format!("{what}: style page"));
        tap(&mut h, "Regular");
        scroll_to(&mut h, CASE);
        tap(&mut h, CASE);
        check_controls(&h, &format!("{what}: case page"));
        tap(&mut h, "Title case");
        scroll_up_to(&mut h, COLOR);
        scroll_to(&mut h, COLOR);
        tap(&mut h, COLOR);
        scroll_to(&mut h, &format!("{COLOR} hue"));
        check_controls(&h, &format!("{what}: color"));
        close_picker(&mut h);
        scroll_to(&mut h, HALO_COLOR);
        tap(&mut h, HALO_COLOR);
        scroll_to(&mut h, &format!("{HALO_COLOR} hue"));
        check_controls(&h, &format!("{what}: halo color"));
        close_picker(&mut h);
        scroll_to(&mut h, DELETE_CLASS);
        check_controls(&h, &format!("{what}: bottom of the class"));

        tap(&mut h, SEGMENTS[1].0);
        scroll_up_to(&mut h, PLACEMENT);
        check_controls(&h, &format!("{what}: placement segment"));
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-atlas-label-placement");
        }
        tap(&mut h, PLACEMENT);
        check_controls(&h, &format!("{what}: placement page"));
        tap(&mut h, LabelPlacement::Around.name());
        tap(&mut h, POSITIONS);
        check_controls(&h, &format!("{what}: positions page"));
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-atlas-label-positions");
        }
        tap(&mut h, "Top right");
        assert!(!classes(&h, map, "Places")[1].positions[0].on, "{what}");
        tap(&mut h, "Back to Class 1");
        for name in [&value_of(OFFSET), DELETE_CLASS] {
            scroll_to(&mut h, name);
            assert!(control(&h, name).is_some(), "{what}: {name}");
        }
        tap(&mut h, SEGMENTS[2].0);
        scroll_up_to(&mut h, &value_of(BUFFER));
        check_controls(&h, &format!("{what}: conflicts segment"));
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-atlas-label-conflicts");
        }
        for name in [&value_of(BUFFER), REMOVE_DUPLICATES] {
            scroll_to(&mut h, name);
            assert!(control(&h, name).is_some(), "{what}: {name}");
        }
        let distance = value_of(DUPLICATE_DISTANCE);
        assert!(control(&h, &distance).is_none(), "{what}");
        tap(&mut h, REMOVE_DUPLICATES);
        assert!(classes(&h, map, "Places")[1].remove_duplicates, "{what}");
        scroll_to(&mut h, &distance);
        assert!(control(&h, &distance).is_some(), "{what}");
        check_controls(&h, &format!("{what}: duplicate distance"));
        tap(&mut h, "Back to Labels");

        // The placement options of a line class.
        tap(&mut h, "Rivers");
        assert_eq!(h.state().atlas.label_segment, ClassSegment::Text, "{what}");
        tap(&mut h, SEGMENTS[1].0);
        let numbers = [
            OFFSET,
            REPEAT_INTERVAL,
            OVERRUN,
            SPREAD,
            MIN_LENGTH,
            CURVE_LIMIT,
        ];
        let numbers = numbers.map(value_of);
        let rows = [
            ORIENTATION,
            LINE_POSITION,
            BY_DIRECTION,
            FOLLOW_DIRECTION,
            REPEAT,
            SPREAD_FILL,
            MERGE_LINES,
            SMOOTHING,
        ];
        for name in numbers.iter().map(String::as_str).chain(rows) {
            scroll_up_to(&mut h, ORIENTATION);
            scroll_to(&mut h, name);
            assert!(control(&h, name).is_some(), "{what}: {name}");
            check_controls(&h, &format!("{what}: line placement segment at {name}"));
        }
        assert!(control(&h, POSITIONS).is_none(), "{what}");
        scroll_up_to(&mut h, ORIENTATION);
        tap(&mut h, ORIENTATION);
        check_controls(&h, &format!("{what}: orientation page"));
        tap(&mut h, vale_style::LineOrientation::Straight.name());
        tap(&mut h, LINE_POSITION);
        check_controls(&h, &format!("{what}: position page"));
        tap(&mut h, vale_style::LineAnchor::FromEnd.name());
        for name in [ANCHOR_DISTANCE, ANCHOR_TOLERANCE].map(value_of) {
            scroll_to(&mut h, &name);
            assert!(control(&h, &name).is_some(), "{what}: {name}");
        }
        scroll_to(&mut h, ANCHOR_PERCENT);
        check_controls(&h, &format!("{what}: anchor options"));
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-atlas-label-line-placement");
        }
        tap(&mut h, "Back to Labels");
        tap(&mut h, "Class 1");
        scroll_to(&mut h, DELETE_CLASS);
        tap(&mut h, DELETE_CLASS);
        assert_eq!(classes(&h, map, "Places").len(), 1, "{what}");
        assert!(control(&h, ADD_CLASS).is_some(), "{what}");
    }
}

/// The halo strokes of a frame with this color and width.
fn halo_strokes(h: &mut Pad, index: usize, of: vale_render::Color, line: f64) -> usize {
    (frame_items(h, index).iter())
        .filter(
            |i| matches!(i, Item::Stroke { color, width, .. } if *color == of && *width == line),
        )
        .count()
}

#[test]
fn the_style_row_lists_the_faces_of_the_family() {
    let mut h = labeled_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    tap(&mut h, "Places");
    scroll_to(&mut h, STYLE);
    tap(&mut h, STYLE);
    let faces = h.state_mut().fonts.faces("Noto Sans");
    assert!(faces.len() >= 2, "{faces:?}");
    for face in &faces {
        assert!(control(&h, &face.name()).is_some(), "{}", face.name());
    }
    assert!(control(&h, "Bold").is_none());
    tap(&mut h, "Italic");
    let class = classes(&h, map, "Places")[0].clone();
    assert!(class.italic);
    assert_eq!(class.weight, 400.0);
    assert_eq!(h.state().atlas.label_page, None);
    const ITALIC_LEN: usize = include_bytes!("../../../../assets/fonts/NotoSans-Italic.ttf").len();
    let runs = label_runs(&mut h, 0);
    let places: Vec<_> = runs.iter().filter(|g| g.color == PLACES_COLOR).collect();
    assert!(!places.is_empty());
    for g in places {
        assert_eq!(g.font.data.as_ref().len(), ITALIC_LEN, "{}", g.text);
    }
}

#[test]
fn the_case_row_changes_the_text() {
    use vale_style::TextCase;
    let mut h = labeled_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    let texts = place_texts(&mut h, 0);
    assert!(texts.iter().any(|t| !uppercase(t)), "{texts:?}");
    tap(&mut h, "Places");
    scroll_to(&mut h, CASE);
    tap(&mut h, CASE);
    for case in TextCase::ALL {
        assert!(control(&h, case.name()).is_some(), "{}", case.name());
    }
    tap(&mut h, TextCase::Upper.name());
    assert_eq!(classes(&h, map, "Places")[0].case, TextCase::Upper);
    let texts = place_texts(&mut h, 0);
    assert!(
        !texts.is_empty() && texts.iter().all(|t| uppercase(t)),
        "{texts:?}"
    );
}

#[test]
fn the_halo_has_a_color_and_a_width() {
    let mut h = labeled_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    let before = classes(&h, map, "Places")[0].clone();
    tap(&mut h, "Places");
    scroll_to(&mut h, HALO_COLOR);
    tap(&mut h, HALO_COLOR);
    let shade = format!("{HALO_COLOR} shade");
    scroll_to(&mut h, &shade);
    let square = control(&h, &shade).unwrap();
    tap_with(&mut h, square.right_top() + vec2(-4.0, 4.0), Input::Finger);
    close_picker(&mut h);
    scroll_to(&mut h, &value_of(HALO_WIDTH));
    step(&mut h, HALO_WIDTH, true);
    let class = classes(&h, map, "Places")[0].clone();
    let (old, new) = (before.halo_color, class.halo_color);
    assert_ne!((new.r, new.g, new.b), (old.r, old.g, old.b));
    assert_eq!(new.a, old.a);
    assert!(class.halo_width > before.halo_width, "{}", class.halo_width);
    let places = place_texts(&mut h, 0).len();
    assert!(places > 0);
    assert_eq!(
        halo_strokes(&mut h, 0, class.halo_color, class.halo_width),
        places
    );

    scroll_to(&mut h, HALO);
    tap(&mut h, HALO);
    assert!(control(&h, HALO_COLOR).is_none());
    assert!(control(&h, &value_of(HALO_WIDTH)).is_none());
    assert_eq!(
        halo_strokes(&mut h, 0, class.halo_color, class.halo_width),
        0
    );
}

#[test]
fn the_alpha_of_the_text_color_reaches_the_label() {
    let mut h = labeled_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    tap(&mut h, "Places");
    // The Text section has no opacity slider. The color holds the opacity.
    assert!(control(&h, &value_of("Opacity")).is_none());
    pick_opacity(&mut h, COLOR, 0.5);
    let class = classes(&h, map, "Places")[0].clone();
    let alpha = class.color.a;
    assert!((alpha as i32 - 128).abs() <= 2, "{alpha}");
    let runs = label_runs(&mut h, 0);
    let rgb = |c: vale_render::Color| (c.r, c.g, c.b);
    let places: Vec<_> = (runs.iter())
        .filter(|g| rgb(g.color) == rgb(PLACES_COLOR))
        .collect();
    assert!(!places.is_empty());
    assert!(places.iter().all(|g| g.color.a == alpha));
    // The halo keeps its own alpha.
    let halo = class.halo_color;
    assert!(halo_strokes(&mut h, 0, halo, 2.2) >= places.len());
}

/// Taps the row `choice` of the open menu of a filter, after a search for
/// it if the menu has a search field.
fn pick_in_menu(h: &mut Pad, choice: &str) {
    use vale_app::ui::pad::filter::{SEARCH_FIELDS, SEARCH_VALUES};
    for search in [SEARCH_FIELDS, SEARCH_VALUES] {
        if control(h, choice).is_none() && control(h, search).is_some() {
            type_text(h, search, choice);
        }
    }
    tap(h, choice);
}

#[test]
fn the_filter_of_a_class_has_the_condition_builder() {
    use vale_app::ui::pad::filter::{ADD_CONDITION, NO_CLASS_CONDITION, REMOVE_CONDITION, VIEWS};
    use vale_app::ui::pad::rules::EXPRESSION;
    use vale_store::Value;
    let mut h = labeled_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    tap(&mut h, "Places");
    assert!(h.query_by_label(NO_CLASS_CONDITION).is_some());
    scroll_to(&mut h, ADD_CONDITION);
    tap(&mut h, ADD_CONDITION);
    scroll_to(&mut h, "Field 1");
    tap(&mut h, "Field 1");
    pick_in_menu(&mut h, "featurecla");
    scroll_to(&mut h, "Value 1");
    tap(&mut h, "Value 1");
    pick_in_menu(&mut h, "Admin-1 capital");
    let text = "featurecla = 'Admin-1 capital'";
    assert_eq!(classes(&h, map, "Places")[0].filter, text);
    assert!(control(&h, "Condition 1").is_some());
    assert!(control(&h, &format!("{REMOVE_CONDITION} 1")).is_none());

    let layer = h.state().doc.layer(layer_id(&h, "Places")).unwrap();
    let wanted = Value::Text("Admin-1 capital".into());
    let names: Vec<String> = (layer.features.iter())
        .filter(|f| f.attributes.get("featurecla") == Some(&wanted))
        .filter_map(|f| f.attributes.get("name")?.label())
        .collect();
    let texts = place_texts(&mut h, 0);
    assert!(!texts.is_empty());
    for t in &texts {
        assert!(names.contains(t), "{t}");
    }

    // Code holds the whole filter.
    // A tap on the header of the pane, right of the tabs and left of the
    // chevron, closes the menu of the values.
    let chevron = vale_app::ui::pad::dock_ui::fold_name("Labels", false);
    let chevron = control(&h, &chevron).unwrap();
    quick_tap_at(&mut h, chevron.left_center() - vec2(30.0, 0.0));
    assert!(h.state().pad.shows(vale_app::ui::pad::Panel::Labels));
    scroll_to(&mut h, VIEWS[1]);
    tap(&mut h, VIEWS[1]);
    type_text(&mut h, EXPRESSION, "scalerank < 1");
    assert_eq!(classes(&h, map, "Places")[0].filter, "scalerank < 1");
    tap(&mut h, VIEWS[0]);
    scroll_to(&mut h, "Condition 1");
    swipe_row(&mut h, "Condition 1", -120.0);
    tap(&mut h, "Delete condition 1");
    assert_eq!(classes(&h, map, "Places")[0].filter, "");
}

#[test]
fn the_text_of_a_class_has_the_token_field() {
    use vale_app::ui::new_feature::keyboard_top;
    use vale_app::ui::pad::label_text::{BAR, insert_name};
    let mut h = labels_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    let places = layer_id(&h, "Places");
    let text = |h: &Pad| classes(h, map, "Places")[0].text.clone();
    tap(&mut h, "Places");
    assert_eq!(text(&h), "name");
    check_controls(&h, "the Text segment with the token field");

    // The bar inserts a field at the caret, after the field "name".
    scroll_to(&mut h, TEXT);
    tap(&mut h, TEXT);
    let chip = insert_name("pop_max");
    for _ in 0..8 {
        if control(&h, &chip).is_some_and(|r| r.width() >= 40.0) {
            break;
        }
        let screen = h.state().pad.rects.unwrap().screen;
        let from = pos2(screen.right() - 30.0, keyboard_top(screen) - BAR / 2.0);
        let to = from - vec2(screen.width() / 2.0, 0.0);
        drag_steps(&mut h, from, to, Input::Finger, 6);
        release(&mut h, to, Input::Finger);
    }
    tap(&mut h, &chip);
    assert_eq!(text(&h), "concat(name, pop_max)");

    // Text that the field cannot read as fields stays as it is until the
    // user edits it.
    let raw = "if(pop_max > 1000000, upper(name), name)";
    h.state_mut()
        .edit_label_class(map, places, 0, |c| c.text = raw.into());
    h.run_steps(3);
    assert_eq!(text(&h), raw);
    h.event(egui::Event::Text(" x".into()));
    h.run_steps(2);
    assert_eq!(text(&h), format!("concat({raw}, ' x')"));
}

#[test]
fn the_class_list_is_in_priority_order_and_a_hold_and_drag_reorders_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    h.state_mut().save_waiting().unwrap();
    let map = frame(&h, 0).map;
    show_tab(&mut h, FRAME_TABS[3]);
    let order = |h: &Pad| -> Vec<String> {
        (h.state().label_class_list(map).into_iter())
            .map(|(_, _, c)| c.name)
            .collect()
    };
    let above =
        |h: &Pad, a: &str, b: &str| control(h, a).unwrap().top() < control(h, b).unwrap().top();
    assert_eq!(order(&h), ["Places", "Rivers"]);
    assert!(above(&h, "Places", "Rivers"));

    let to = below(&h, "Places", 60.0);
    hold_drag(&mut h, "Places", to);
    assert_eq!(h.state().atlas.label_list.lift, None);
    assert_eq!(order(&h), ["Rivers", "Places"]);
    let priority = |h: &Pad, layer: &str| classes(h, map, layer)[0].priority;
    assert!(priority(&h, "Rivers") > priority(&h, "Places"));
    assert!(above(&h, "Rivers", "Places"));

    tap(&mut h, "Undo");
    assert_eq!(order(&h), ["Places", "Rivers"]);
    assert!(
        h.state()
            .doc
            .project
            .atlas
            .map(map)
            .unwrap()
            .labels
            .is_empty()
    );

    // The page of a class has no Move up and no Move down.
    tap(&mut h, "Rivers");
    for segment in SEGMENTS {
        tap(&mut h, segment.0);
        scroll_to(&mut h, DELETE_CLASS);
        for name in [MOVE_UP, MOVE_DOWN] {
            assert!(control(&h, name).is_none(), "{}: {name}", segment.1);
        }
    }
}

/// The Labels tab of a frame of a world with a project file, so that each
/// change is an undo step.
fn saved_labels_pad(dir: &std::path::Path) -> Pad {
    let mut s = state();
    s.session = Some(Session::open(&dir.join("project.gpkg"), &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    h.state_mut().save_waiting().unwrap();
    show_tab(&mut h, FRAME_TABS[3]);
    h
}

#[test]
fn a_swipe_to_the_right_selects_classes_and_the_header_deletes_them_in_one_step() {
    use vale_app::ui::pad::labels::DELETE_CLASSES;
    use vale_app::ui::pad::list::{DESELECT_ALL, SELECT_ALL};
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_labels_pad(dir.path());
    let map = frame(&h, 0).map;
    let picked = |h: &Pad| h.state().atlas.label_list.picked.len();
    assert!(control(&h, DELETE_CLASSES).is_none());
    swipe_right(&mut h, "Places");
    assert_eq!(picked(&h), 1);
    for name in [SELECT_ALL, DELETE_CLASSES, DESELECT_ALL] {
        assert!(control(&h, name).is_some(), "{name}");
    }
    // The pane has more than one tab, so the buttons have a row of their
    // own, and the tabs keep their size.
    check_controls(&h, "selected class");
    // A second swipe deselects the class.
    swipe_right(&mut h, "Places");
    assert_eq!(picked(&h), 0);
    assert!(control(&h, DELETE_CLASSES).is_none());

    swipe_right(&mut h, "Places");
    swipe_right(&mut h, "Rivers");
    assert_eq!(picked(&h), 2);
    assert!(control(&h, SELECT_ALL).is_none());
    tap(&mut h, DELETE_CLASSES);
    assert!(classes(&h, map, "Places").is_empty());
    assert!(classes(&h, map, "Rivers").is_empty());
    assert_eq!(picked(&h), 0);
    tap(&mut h, "Undo");
    assert_eq!(classes(&h, map, "Places").len(), 1);
    assert_eq!(classes(&h, map, "Rivers").len(), 1);
}

#[test]
fn a_swipe_to_the_left_renames_and_deletes_a_class() {
    use vale_app::ui::pad::labels::CLASS_NAME;
    use vale_app::ui::pad::widgets::RENAME;
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_labels_pad(dir.path());
    let map = frame(&h, 0).map;
    swipe_row(&mut h, "Places", -120.0);
    assert!(control(&h, "Delete Places").is_some());
    tap(&mut h, &format!("{RENAME} Places"));
    assert!(control(&h, CLASS_NAME).is_some());
    h.key_press_modifiers(Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.event(egui::Event::Text("Towns".to_owned()));
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(classes(&h, map, "Places")[0].name, "Towns");
    assert!(control(&h, "Towns").is_some());

    // An empty name keeps the old name.
    swipe_row(&mut h, "Towns", -120.0);
    tap(&mut h, &format!("{RENAME} Towns"));
    h.key_press_modifiers(Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.key_press(egui::Key::Backspace);
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(classes(&h, map, "Places")[0].name, "Towns");

    swipe_row(&mut h, "Towns", -120.0);
    tap(&mut h, "Delete Towns");
    assert!(classes(&h, map, "Places").is_empty());
    assert!(control(&h, "Towns").is_none());
    tap(&mut h, "Undo");
    assert_eq!(classes(&h, map, "Places")[0].name, "Towns");
}

#[test]
fn the_label_lists_have_no_grip() {
    let mut h = labels_pad(BOARDS[0]);
    let grips = |h: &Pad| {
        let controls = &h.state().pad.controls;
        (controls.iter())
            .filter(|c| c.name.starts_with("Reorder"))
            .count()
    };
    let row_width = |h: &Pad, name: &str| control(h, name).unwrap().width();
    assert_eq!(grips(&h), 0);
    // The body of a row reaches the right edge of the list.
    let wide = row_width(&h, "Places");
    tap(&mut h, "Places");
    tap(&mut h, SEGMENTS[1].0);
    tap(&mut h, POSITIONS);
    assert_eq!(grips(&h), 0, "positions");
    assert_eq!(row_width(&h, "Top right"), wide, "positions");
    tap(&mut h, "Back to Places");
    tap(&mut h, SEGMENTS[2].0);
    scroll_to(&mut h, FALLBACKS);
    tap(&mut h, FALLBACKS);
    assert_eq!(grips(&h), 0, "fallbacks");
    assert_eq!(row_width(&h, "Smaller font"), wide, "fallbacks");
}

#[test]
fn a_swipe_to_the_left_deletes_an_abbreviation_and_a_drag_on_a_field_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_labels_pad(dir.path());
    let map = frame(&h, 0).map;
    open_fallbacks(&mut h, "Places");
    scroll_to(&mut h, ABBREVIATIONS);
    tap(&mut h, ABBREVIATIONS);
    let pairs = |h: &Pad| classes(h, map, "Places")[0].abbreviations.clone();
    let count = pairs(&h).len();
    assert!(control(&h, &format!("{DELETE_ABBREVIATION} 1")).is_none());

    // A sideways drag on a field opens no row, and the field still takes
    // the text.
    let field = control(&h, &format!("{WORD} 1")).unwrap().center();
    drag(&mut h, field, field - vec2(120.0, 0.0), Input::Finger);
    h.run_steps(5);
    assert!(control(&h, &format!("{DELETE_ABBREVIATION} 1")).is_none());
    assert_eq!(pairs(&h).len(), count);
    type_text(&mut h, &format!("{WORD} 1"), "Mountain");
    assert_eq!(pairs(&h)[0].0, "Mountain");

    swipe_row(&mut h, &format!("{ABBREVIATION} 1"), -120.0);
    assert!(control(&h, &format!("{WORD} 1")).is_none());
    tap(&mut h, &format!("{DELETE_ABBREVIATION} 1"));
    assert_eq!(pairs(&h).len(), count - 1);
    assert_ne!(pairs(&h)[0].0, "Mountain");
    tap(&mut h, "Undo");
    assert_eq!(pairs(&h)[0].0, "Mountain");
}

#[test]
fn deleting_the_last_class_of_a_layer_takes_its_labels_away() {
    let mut h = labeled_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    assert!(!place_texts(&mut h, 0).is_empty());
    tap(&mut h, "Places");
    scroll_to(&mut h, DELETE_CLASS);
    tap(&mut h, DELETE_CLASS);
    assert!(classes(&h, map, "Places").is_empty());
    assert!(place_texts(&mut h, 0).is_empty());
    assert!(control(&h, "Places").is_none());
    assert!(control(&h, "Rivers").is_some());
}

#[test]
fn the_label_classes_of_each_map_survive_a_close_and_an_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut doc = Document::sample();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let mut s = state();
    s.doc = doc;
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    add_frame(&mut h);
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
    show_tab(&mut h, FRAME_TABS[3]);
    tap(&mut h, ADD_CLASS);
    type_code(&mut h, "upper(name)");
    scroll_to(&mut h, HALO);
    tap(&mut h, HALO);
    let saved = classes(&h, inset, "Places");
    assert_eq!(saved.len(), 2);
    let mut project = h.state().doc.project.clone();
    session.flush(&mut project, &mut []).unwrap();
    drop(session);

    let mut doc = Document::sample();
    let _session = Session::open(&path, &mut doc).unwrap();
    assert_eq!(doc.project.atlas, project.atlas);
    let places = layer_id(&h, "Places");
    assert_eq!(doc.label_classes(Some(inset), places), saved);
    assert_eq!(doc.label_classes(Some(main), places).len(), 1);
}

#[test]
fn each_change_of_a_class_is_one_undo_step() {
    use vale_style::TextCase;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    h.state_mut().save_waiting().unwrap();
    let map = frame(&h, 0).map;
    show_tab(&mut h, FRAME_TABS[3]);
    tap(&mut h, ADD_CLASS);
    scroll_to(&mut h, HALO);
    tap(&mut h, HALO);
    scroll_up_to(&mut h, CASE);
    tap(&mut h, CASE);
    tap(&mut h, TextCase::Upper.name());
    let class = |h: &Pad| classes(h, map, "Places").get(1).cloned();
    let c = class(&h).unwrap();
    assert!(!c.halo);
    assert_eq!(c.case, TextCase::Upper);

    tap(&mut h, "Undo");
    let c = class(&h).unwrap();
    assert!(!c.halo);
    assert_eq!(c.case, TextCase::Normal);
    tap(&mut h, "Undo");
    assert!(class(&h).unwrap().halo);
    tap(&mut h, "Undo");
    assert!(class(&h).is_none());
    assert!(
        h.state()
            .doc
            .project
            .atlas
            .map(map)
            .unwrap()
            .labels
            .is_empty()
    );
    assert_eq!(classes(&h, map, "Places").len(), 1);
}

#[test]
fn the_class_page_has_text_placement_and_conflict_segments() {
    use vale_app::ui::atlas::ClassSegment;
    use vale_app::ui::pad::fonts::FONT;
    let mut h = labels_pad(BOARDS[0]);
    tap(&mut h, "Places");
    let shows = |h: &mut Pad, name: &str| {
        scroll_to(h, name);
        control(h, name).is_some()
    };
    assert_eq!(h.state().atlas.label_segment, ClassSegment::Text);
    let size = value_of(LABEL_SIZE);
    for name in [TEXT, FONT, STYLE, &size, CASE, COLOR, HALO] {
        assert!(shows(&mut h, name), "{name}");
    }
    let (offset, buffer) = (value_of(OFFSET), value_of(BUFFER));
    for name in [PLACEMENT, &offset, &buffer] {
        assert!(control(&h, name).is_none(), "{name}");
    }
    assert!(shows(&mut h, DELETE_CLASS));

    tap(&mut h, SEGMENTS[1].0);
    assert_eq!(h.state().atlas.label_segment, ClassSegment::Placement);
    scroll_up_to(&mut h, PLACEMENT);
    for name in [PLACEMENT, POSITIONS, &offset, DELETE_CLASS] {
        assert!(shows(&mut h, name), "{name}");
    }
    for name in [TEXT, &buffer, REPEAT] {
        assert!(control(&h, name).is_none(), "{name}");
    }

    tap(&mut h, SEGMENTS[2].0);
    scroll_up_to(&mut h, &buffer);
    let distance = value_of(DUPLICATE_DISTANCE);
    for name in [&buffer, REMOVE_DUPLICATES, &distance, DELETE_CLASS] {
        assert!(shows(&mut h, name), "{name}");
    }
    for name in [TEXT, &offset] {
        assert!(control(&h, name).is_none(), "{name}");
    }

    // Another class opens on the Text segment.
    tap(&mut h, "Back to Labels");
    tap(&mut h, "Rivers");
    assert_eq!(h.state().atlas.label_segment, ClassSegment::Text);
    assert!(control(&h, TEXT).is_some());
}

/// The place on the sphere of the feature of a point layer with this name.
fn place_of(h: &Pad, layer: &str, name: &str) -> [f64; 2] {
    use vale_store::Value;
    let l = h.state().doc.layer(layer_id(h, layer)).unwrap();
    let f = (l.features.iter())
        .find(|f| f.attributes.get("name") == Some(&Value::Text(name.into())))
        .unwrap();
    match &f.geometry {
        Geometry::Points(p) => p[0],
        _ => panic!("not a point"),
    }
}

/// A place on the sphere in the composed frame of `frame_items`.
fn frame_point(h: &mut Pad, index: usize, lonlat: [f64; 2]) -> Point {
    use vale_app::atlas::{FrameTarget, PT_PER_MM};
    let f = frame(h, index);
    let target = FrameTarget {
        origin: Point::ZERO,
        pts_per_mm: PT_PER_MM,
    };
    let s = h.state_mut();
    let projection = s.pipeline.projection(&s.doc, f.map).unwrap();
    let vt = frame_transform(projection, &f, target);
    vt.to_page(projection.forward(lonlat).unwrap())
}

/// The labels of the places in frame 0: the text, the point of the place,
/// and the origins of the glyphs.
fn place_labels(h: &mut Pad) -> Vec<(String, Point, Vec<Point>)> {
    let runs: Vec<_> = (label_runs(h, 0).into_iter())
        .filter(|g| g.color == PLACES_COLOR)
        .collect();
    runs.into_iter()
        .map(|g| {
            let at = place_of(h, "Places", &g.text);
            let point = frame_point(h, 0, at);
            let origins = g.glyphs.iter().map(|(_, t)| *t * Point::ZERO).collect();
            (g.text, point, origins)
        })
        .collect()
}

#[test]
fn the_positions_page_ranks_and_blocks_the_point_positions() {
    use vale_style::LabelPosition;
    let mut h = labeled_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    tap(&mut h, "Places");
    tap(&mut h, SEGMENTS[1].0);
    tap(&mut h, POSITIONS);
    let order = |h: &Pad| -> Vec<LabelPosition> {
        (classes(h, map, "Places")[0].positions.iter())
            .map(|r| r.position)
            .collect()
    };
    assert_eq!(order(&h), LabelPosition::DEFAULT_ORDER);

    // A finger drags Right from the fifth place to the top.
    let right = LabelPosition::Right.name();
    let to = below(&h, "Top right", -10.0);
    hold_drag(&mut h, right, to);
    let mut wanted = LabelPosition::DEFAULT_ORDER.to_vec();
    wanted.retain(|p| *p != LabelPosition::Right);
    wanted.insert(0, LabelPosition::Right);
    assert_eq!(order(&h), wanted);
    let above =
        |h: &Pad, a: &str, b: &str| control(h, a).unwrap().top() < control(h, b).unwrap().top();
    assert!(above(&h, right, "Top right"));

    // A tap blocks each position but Right.
    for p in LabelPosition::DEFAULT_ORDER {
        if p != LabelPosition::Right {
            tap(&mut h, p.name());
        }
    }
    let ranks = classes(&h, map, "Places")[0].positions.clone();
    assert_eq!(ranks[0].position, LabelPosition::Right);
    assert!(ranks[0].on);
    assert!(ranks[1..].iter().all(|r| !r.on));
    tap(&mut h, "Back to Places");

    let labels = place_labels(&mut h);
    assert!(!labels.is_empty());
    let size = classes(&h, map, "Places")[0].size;
    for (text, point, origins) in labels {
        for o in &origins {
            assert!(o.x > point.x, "{text}: {o:?} {point:?}");
        }
        let y = origins.iter().map(|o| o.y).sum::<f64>() / origins.len() as f64;
        // The baseline is a little under the middle of the text.
        assert!((y - point.y).abs() < size, "{text}: {y} {point:?}");
    }
}

#[test]
fn the_offset_moves_the_labels_away_from_the_feature() {
    use vale_style::LabelPosition;
    let mut h = labeled_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    let places = layer_id(&h, "Places");
    // Only Right, so that the offset is a distance along x.
    let mut list = classes(&h, map, "Places");
    for r in &mut list[0].positions {
        r.on = r.position == LabelPosition::Right;
    }
    h.state_mut().doc.set_label_classes(map, places, &list);
    h.state_mut().touch();
    tap(&mut h, "Places");
    tap(&mut h, SEGMENTS[1].0);
    let gaps = |h: &mut Pad| -> std::collections::HashMap<String, f64> {
        (place_labels(h).into_iter())
            .map(|(text, point, origins)| {
                let left = origins.iter().map(|o| o.x).fold(f64::MAX, f64::min);
                (text, left - point.x)
            })
            .collect()
    };
    set_number(&mut h, OFFSET, "0");
    assert_eq!(classes(&h, map, "Places")[0].offset, 0.0);
    let near = gaps(&mut h);
    set_number(&mut h, OFFSET, "20");
    assert_eq!(classes(&h, map, "Places")[0].offset, 20.0);
    let far = gaps(&mut h);
    let both: Vec<_> = near.keys().filter(|t| far.contains_key(*t)).collect();
    assert!(!both.is_empty());
    for t in both {
        let gain = far[t] - near[t];
        assert!(gain > 15.0 && gain < 25.0, "{t}: {gain}");
    }
}

/// The count of the labels of the rivers in frame 0.
fn river_labels(h: &mut Pad) -> usize {
    let color = classes(h, frame(h, 0).map, "Rivers")[0].color;
    let color = vale_render::Color::rgba(color.r, color.g, color.b, color.a);
    (label_runs(h, 0).iter())
        .filter(|g| g.color == color)
        .count()
}

#[test]
fn the_repeat_options_change_the_line_labels() {
    let mut h = labeled_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    // Only the rivers have labels, at a scale that shows the long rivers
    // long, and a repeat may come near the label before it.
    let id = frame(&h, 0).id;
    let (places, river_layer) = (layer_id(&h, "Places"), layer_id(&h, "Rivers"));
    h.state_mut().doc.set_label_classes(map, places, &[]);
    let mut rivers = classes(&h, map, "Rivers");
    rivers[0].remove_duplicates = false;
    h.state_mut()
        .doc
        .set_label_classes(map, river_layer, &rivers);
    let f = h.state_mut().doc.project.atlas.frame_mut(id).unwrap();
    f.scale /= 4.0;
    f.center = [-60.0, -5.0];
    h.state_mut().touch();
    h.run_steps(2);
    tap(&mut h, "Rivers");
    tap(&mut h, SEGMENTS[1].0);
    assert!(classes(&h, map, "Rivers")[0].repeat);
    set_number(&mut h, REPEAT_INTERVAL, "0");
    assert_eq!(classes(&h, map, "Rivers")[0].repeat_distance, 50.0);
    let repeated = river_labels(&mut h);
    scroll_to(&mut h, REPEAT);
    tap(&mut h, REPEAT);
    assert!(!classes(&h, map, "Rivers")[0].repeat);
    assert!(control(&h, &value_of(REPEAT_INTERVAL)).is_none());
    let once = river_labels(&mut h);
    assert!(once > 0 && once < repeated, "{once} {repeated}");

    // The curve limit is in degrees per letter.
    set_number(&mut h, CURVE_LIMIT, "90");
    let limit = classes(&h, map, "Rivers")[0].curve_limit;
    assert!((limit - 60f64.to_radians()).abs() < 1e-9, "{limit}");
    set_number(&mut h, SMOOTHING, "0");
    assert_eq!(classes(&h, map, "Rivers")[0].smoothing, 0.0);
}

#[test]
fn the_labels_tab_edits_a_polygon_class() {
    use vale_style::LabelPlacement;
    let mut h = labeled_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    let land = layer_id(&h, "Land");
    let mut class = vale_style::LabelClass::new("Land", GeometryKind::Polygon, 9).unwrap();
    class.text = "'Land'".into();
    h.state_mut().doc.set_label_classes(map, land, &[class]);
    h.state_mut().touch();
    h.run_steps(2);
    assert!(label_runs(&mut h, 0).iter().any(|g| g.text == "LAND"));
    tap(&mut h, "Land");
    tap(&mut h, SEGMENTS[1].0);
    for name in [SPREAD, CURVE_LIMIT] {
        assert!(control(&h, &value_of(name)).is_some(), "{name}");
    }
    for name in [OFFSET, REPEAT_INTERVAL, SMOOTHING] {
        assert!(control(&h, &value_of(name)).is_none(), "{name}");
    }
    assert!(control(&h, REPEAT).is_none());
    assert!(control(&h, POSITIONS).is_none());
    set_number(&mut h, SPREAD, "2");
    assert_eq!(classes(&h, map, "Land")[0].spread, 2.0);
    set_number(&mut h, CURVE_LIMIT, "20");
    let limit = classes(&h, map, "Land")[0].curve_limit;
    assert!((limit - 20f64.to_radians()).abs() < 1e-9, "{limit}");

    scroll_up_to(&mut h, PLACEMENT);
    tap(&mut h, PLACEMENT);
    for p in LabelPlacement::choices(GeometryKind::Polygon) {
        assert!(control(&h, p.name()).is_some(), "{}", p.name());
    }
    for p in LabelPlacement::choices(GeometryKind::Line) {
        assert!(control(&h, p.name()).is_none(), "{}", p.name());
    }
    tap(&mut h, LabelPlacement::Horizontal.name());
    assert_eq!(
        classes(&h, map, "Land")[0].placement,
        LabelPlacement::Horizontal
    );
    assert!(control(&h, &value_of(SPREAD)).is_some());
    assert!(control(&h, &value_of(CURVE_LIMIT)).is_none());
    assert!(label_runs(&mut h, 0).iter().any(|g| g.text == "LAND"));

    tap(&mut h, PLACEMENT);
    tap(&mut h, LabelPlacement::Curved.name());
    assert_eq!(
        classes(&h, map, "Land")[0].placement,
        LabelPlacement::Curved
    );
    for name in [SPREAD, CURVE_LIMIT] {
        assert!(control(&h, &value_of(name)).is_some(), "{name}");
    }
    assert!(label_runs(&mut h, 0).iter().any(|g| g.text == "LAND"));
}

/// The labeler placement of the first class of a layer.
fn labeler_placement(h: &Pad, map: MapId, layer: &str, kind: GeometryKind) -> Placement {
    let weights = h.state().doc.weights(map, layer_id(h, layer));
    vale_app::labels::placement(&classes(h, map, layer)[0], kind, &weights)
}

/// A pad with the Placement segment of the class of the rivers.
fn rivers_placement(size: (f32, f32)) -> (Pad, MapId) {
    let mut h = labels_pad(size);
    let map = frame(&h, 0).map;
    tap(&mut h, "Rivers");
    tap(&mut h, SEGMENTS[1].0);
    (h, map)
}

/// The labeler placement of the class of the rivers.
fn river_placement(h: &Pad, map: MapId) -> vale_labeler::LinePlacement {
    match labeler_placement(h, map, "Rivers", GeometryKind::Line) {
        Placement::Line(line) => line,
        other => panic!("not a line placement: {other:?}"),
    }
}

/// True if the Placement segment of a line class shows the control `name`,
/// after a scroll from the top to the control or to the bottom.
fn line_row(h: &mut Pad, name: &str) -> bool {
    scroll_up_to(h, ORIENTATION);
    scroll_to(h, name);
    control(h, name).is_some()
}

#[test]
fn the_orientation_page_sets_the_orientation_of_a_line_class() {
    use vale_labeler::LineOrientation as Labeler;
    use vale_style::LineOrientation;
    let (mut h, map) = rivers_placement(BOARDS[0]);
    let labeler = [
        Labeler::Curved,
        Labeler::Straight,
        Labeler::Horizontal,
        Labeler::Perpendicular,
    ];
    for (orientation, want) in LineOrientation::ALL.into_iter().zip(labeler) {
        scroll_up_to(&mut h, ORIENTATION);
        tap(&mut h, ORIENTATION);
        for o in LineOrientation::ALL {
            assert!(control(&h, o.name()).is_some(), "{}", o.name());
        }
        tap(&mut h, orientation.name());
        assert_eq!(h.state().atlas.label_page, None);
        assert_eq!(classes(&h, map, "Rivers")[0].orientation, orientation);
        assert_eq!(river_placement(&h, map).orientation, want);

        // The curve limit is for curved text, and the smoothing and the
        // spread are for text along the line.
        let curved = orientation == LineOrientation::Curved;
        let along = curved || orientation == LineOrientation::Straight;
        let what = orientation.name();
        assert_eq!(line_row(&mut h, &value_of(CURVE_LIMIT)), curved, "{what}");
        assert_eq!(line_row(&mut h, SMOOTHING), along, "{what}");
        assert_eq!(line_row(&mut h, &value_of(SPREAD)), along, "{what}");
        assert_eq!(line_row(&mut h, SPREAD_FILL), along, "{what}");
    }
}

#[test]
fn the_position_page_sets_the_anchor_of_a_line_class() {
    use vale_labeler::LineAnchor as Labeler;
    use vale_style::LineAnchor;
    let (mut h, map) = rivers_placement(BOARDS[0]);
    assert!(!line_row(&mut h, &value_of(ANCHOR_DISTANCE)));
    let labeler = [
        Labeler::Best,
        Labeler::FromStart,
        Labeler::FromEnd,
        Labeler::BeforeStart,
        Labeler::AfterEnd,
    ];
    for (anchor, want) in LineAnchor::ALL.into_iter().zip(labeler).rev() {
        scroll_up_to(&mut h, LINE_POSITION);
        tap(&mut h, LINE_POSITION);
        for a in LineAnchor::ALL {
            assert!(control(&h, a.name()).is_some(), "{}", a.name());
        }
        tap(&mut h, anchor.name());
        assert_eq!(h.state().atlas.label_page, None);
        assert_eq!(classes(&h, map, "Rivers")[0].line_anchor, anchor);
        assert_eq!(river_placement(&h, map).anchor, want);
        // The labeler does not repeat a label with an anchor.
        let best = anchor == LineAnchor::Best;
        let what = anchor.name();
        assert_eq!(control(&h, REPEAT).is_some(), best, "{what}");
        assert_eq!(
            control(&h, &value_of(REPEAT_INTERVAL)).is_some(),
            best,
            "{what}"
        );
        for name in [ANCHOR_DISTANCE, ANCHOR_TOLERANCE] {
            assert_eq!(control(&h, &value_of(name)).is_some(), !best, "{what}");
        }
        assert_eq!(control(&h, ANCHOR_PERCENT).is_some(), !best, "{what}");
    }

    // The distance and the tolerance are in points, or in percent of the
    // length.
    scroll_up_to(&mut h, LINE_POSITION);
    tap(&mut h, LINE_POSITION);
    tap(&mut h, LineAnchor::FromStart.name());
    set_number(&mut h, ANCHOR_DISTANCE, "300");
    set_number(&mut h, ANCHOR_TOLERANCE, "40");
    let line = river_placement(&h, map);
    assert_eq!((line.anchor_distance, line.anchor_tolerance), (300.0, 40.0));
    assert!(!line.anchor_percent);
    scroll_to(&mut h, ANCHOR_PERCENT);
    tap(&mut h, ANCHOR_PERCENT);
    assert!(classes(&h, map, "Rivers")[0].anchor_percent);
    assert!(river_placement(&h, map).anchor_percent);
    set_number(&mut h, ANCHOR_DISTANCE, "250");
    set_number(&mut h, ANCHOR_TOLERANCE, "10");
    let class = classes(&h, map, "Rivers")[0].clone();
    assert_eq!(
        (class.anchor_distance, class.anchor_tolerance),
        (100.0, 10.0)
    );
    let line = river_placement(&h, map);
    assert_eq!((line.anchor_distance, line.anchor_tolerance), (100.0, 10.0));
}

#[test]
fn the_line_options_change_the_class_and_the_labeler_placement() {
    let (mut h, map) = rivers_placement(BOARDS[0]);
    let start = classes(&h, map, "Rivers")[0].clone();
    type Get = fn(&vale_labeler::LinePlacement) -> bool;
    let switches: [(&str, Get); 4] = [
        (BY_DIRECTION, |l| l.by_direction),
        (FOLLOW_DIRECTION, |l| l.follow_direction),
        (MERGE_LINES, |l| l.merge_connected),
        (SPREAD_FILL, |l| l.spread_fill),
    ];
    for (name, get) in switches {
        let before = get(&river_placement(&h, map));
        scroll_to(&mut h, name);
        tap(&mut h, name);
        assert_eq!(get(&river_placement(&h, map)), !before, "{name}");
    }
    let class = classes(&h, map, "Rivers")[0].clone();
    assert_eq!(class.by_direction, !start.by_direction);
    assert_eq!(class.follow_direction, !start.follow_direction);
    assert_eq!(class.merge_lines, !start.merge_lines);
    assert!(class.spread_fill);
    // The spread has no limit while it fills the line.
    assert!(!line_row(&mut h, &value_of(SPREAD)));
    scroll_to(&mut h, SPREAD_FILL);
    tap(&mut h, SPREAD_FILL);
    assert!(!classes(&h, map, "Rivers")[0].spread_fill);

    set_number(&mut h, OVERRUN, "12");
    set_number(&mut h, SPREAD, "5");
    set_number(&mut h, MIN_LENGTH, "80");
    let class = classes(&h, map, "Rivers")[0].clone();
    assert_eq!(
        (class.overrun, class.line_spread, class.min_length),
        (12.0, 2.0, 80.0)
    );
    let line = river_placement(&h, map);
    assert_eq!(
        (line.overrun, line.max_spread, line.min_length),
        (12.0, 2.0, 80.0)
    );
}

/// The labeler placement of the class of the places.
fn places_placement(h: &Pad, map: MapId) -> vale_labeler::PointPlacement {
    match labeler_placement(h, map, "Places", GeometryKind::Point) {
        Placement::Point(point) => point,
        other => panic!("not a point placement: {other:?}"),
    }
}

#[test]
fn the_point_options_reach_the_labeler() {
    use vale_labeler::{AmbiguousLabels, PointPosition};
    use vale_style::LabelPlacement;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    h.state_mut().save_waiting().unwrap();
    let map = frame(&h, 0).map;
    let class = |h: &Pad| classes(h, map, "Places")[0].clone();
    show_tab(&mut h, FRAME_TABS[3]);
    tap(&mut h, "Places");
    tap(&mut h, SEGMENTS[1].0);
    let start = class(&h);
    assert_eq!(start.max_offset, start.offset);
    assert_eq!(places_placement(&h, map).max_offset, None);
    assert!(control(&h, UPSIDE_DOWN).is_none());
    assert!(control(&h, &value_of(CENTER_SHIFT)).is_none());

    // The largest offset follows the offset up.
    step(&mut h, OFFSET, true);
    let offset = start.offset + 0.5;
    assert_eq!((class(&h).offset, class(&h).max_offset), (offset, offset));
    assert_eq!(places_placement(&h, map).max_offset, None);

    tap(&mut h, OUTLINE_OFFSET);
    assert!(class(&h).offset_from_outline);

    step(&mut h, MAX_OFFSET, true);
    assert_eq!(class(&h).max_offset, offset + 0.5);
    assert_eq!(places_placement(&h, map).max_offset, Some(offset + 0.5));

    // A point class with an angle field can allow upside-down text.
    scroll_to(&mut h, ANGLE_FIELD);
    tap(&mut h, ANGLE_FIELD);
    assert!(control(&h, NO_ANGLE_FIELD).is_some());
    scroll_to(&mut h, "scalerank");
    tap(&mut h, "scalerank");
    assert_eq!(h.state().atlas.label_page, None);
    assert_eq!(class(&h).angle_field.as_deref(), Some("scalerank"));
    scroll_to(&mut h, UPSIDE_DOWN);
    assert!(control(&h, UPSIDE_DOWN).is_some());

    // A centered label has a shift and no positions or offsets.
    place_points(&mut h, LabelPlacement::Center);
    assert_eq!(class(&h).placement, LabelPlacement::Center);
    assert_eq!(places_placement(&h, map).positions, [PointPosition::Center]);
    for name in [
        POSITIONS,
        OUTLINE_OFFSET,
        &value_of(OFFSET),
        &value_of(MAX_OFFSET),
    ] {
        assert!(control(&h, name).is_none(), "{name}");
    }
    step(&mut h, CENTER_SHIFT, true);
    assert_eq!(class(&h).center_shift, 0.5);
    assert_eq!(places_placement(&h, map).center_shift, 0.5);

    tap(&mut h, SEGMENTS[2].0);
    scroll_to(&mut h, AMBIGUOUS);
    tap(&mut h, AMBIGUOUS);
    for a in vale_style::AmbiguousLabels::ALL {
        assert!(control(&h, a.name()).is_some(), "{}", a.name());
    }
    tap(&mut h, vale_style::AmbiguousLabels::OwnClass.name());
    assert_eq!(h.state().atlas.label_page, None);
    assert_eq!(class(&h).ambiguous, vale_style::AmbiguousLabels::OwnClass);
    assert_eq!(
        places_placement(&h, map).ambiguous,
        AmbiguousLabels::OwnClass
    );

    // Each change is one undo step.
    tap(&mut h, "Undo");
    assert_eq!(class(&h).ambiguous, vale_style::AmbiguousLabels::Keep);
    assert_eq!(class(&h).center_shift, 0.5);
    tap(&mut h, "Undo");
    assert_eq!(class(&h).center_shift, 0.0);
    assert_eq!(class(&h).placement, LabelPlacement::Center);
    tap(&mut h, "Undo");
    assert_eq!(class(&h).placement, LabelPlacement::Around);
    assert!(class(&h).angle_field.is_some());
    tap(&mut h, "Undo");
    assert_eq!(class(&h).angle_field, None);
    assert_eq!(class(&h).max_offset, offset + 0.5);
    tap(&mut h, "Undo");
    assert_eq!(class(&h).max_offset, offset);
    assert!(class(&h).offset_from_outline);
    tap(&mut h, "Undo");
    assert!(!class(&h).offset_from_outline);
    assert_eq!(class(&h).offset, offset);
    tap(&mut h, "Undo");
    assert_eq!(class(&h), start);
}

/// Picks the placement of the open point class on its Placement page.
fn place_points(h: &mut Pad, placement: vale_style::LabelPlacement) {
    scroll_up_to(h, PLACEMENT);
    tap(h, PLACEMENT);
    tap(h, placement.name());
}

#[test]
fn the_point_controls_of_the_labels_tab_work_with_a_finger() {
    use vale_style::LabelPlacement;
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = labels_pad(size);
        tap(&mut h, "Places");
        tap(&mut h, SEGMENTS[1].0);
        let rows = [
            PLACEMENT,
            POSITIONS,
            &value_of(OFFSET),
            &value_of(MAX_OFFSET),
            OUTLINE_OFFSET,
            ANGLE_FIELD,
        ];
        for name in rows {
            scroll_up_to(&mut h, PLACEMENT);
            scroll_to(&mut h, name);
            assert!(control(&h, name).is_some(), "{what}: {name}");
            check_controls(&h, &format!("{what}: point placement segment at {name}"));
        }
        tap(&mut h, ANGLE_FIELD);
        check_controls(&h, &format!("{what}: angle field page"));
        scroll_to(&mut h, "scalerank");
        tap(&mut h, "scalerank");
        scroll_up_to(&mut h, PLACEMENT);
        tap(&mut h, PLACEMENT);
        check_controls(&h, &format!("{what}: point placement page"));
        tap(&mut h, LabelPlacement::Center.name());
        for name in [value_of(CENTER_SHIFT).as_str(), ANGLE_FIELD, UPSIDE_DOWN] {
            scroll_to(&mut h, name);
            assert!(control(&h, name).is_some(), "{what}: {name}");
            check_controls(&h, &format!("{what}: centered at {name}"));
        }
        if size == BOARDS[0] {
            place_points(&mut h, LabelPlacement::Around);
            screenshot::save(&mut h, "pad-atlas-label-point-placement");
        }
        tap(&mut h, SEGMENTS[2].0);
        scroll_to(&mut h, AMBIGUOUS);
        check_controls(&h, &format!("{what}: point conflicts segment"));
        tap(&mut h, AMBIGUOUS);
        check_controls(&h, &format!("{what}: ambiguous page"));
    }
}

#[test]
fn the_labels_tab_places_a_polygon_class_along_a_parallel() {
    use vale_style::LabelPlacement;
    let (mut h, map) = land_pad(BOARDS[0]);
    tap(&mut h, "Land");
    tap(&mut h, SEGMENTS[1].0);
    tap(&mut h, PLACEMENT);
    tap(&mut h, LabelPlacement::Parallel.name());
    assert_eq!(LabelPlacement::Parallel.name(), "Along parallel");
    assert_eq!(
        classes(&h, map, "Land")[0].placement,
        LabelPlacement::Parallel
    );
    let Placement::Polygon(p) = labeler_placement(&h, map, "Land", GeometryKind::Polygon) else {
        panic!("not a polygon placement");
    };
    assert_eq!(p.mode, PolygonMode::Parallel);
    for name in [SPREAD, CURVE_LIMIT] {
        assert!(control(&h, &value_of(name)).is_some(), "{name}");
    }
    set_number(&mut h, SPREAD, "2");
    let Placement::Polygon(p) = labeler_placement(&h, map, "Land", GeometryKind::Polygon) else {
        panic!("not a polygon placement");
    };
    assert_eq!(p.max_spread, 2.0);
    // The text of this placement always follows the parallels.
    assert!(control(&h, FOLLOW_PARALLELS).is_none());
    assert!(control(&h, UPSIDE_DOWN).is_some());
    assert!(label_runs(&mut h, 0).iter().any(|g| g.text == "LAND"));
}

#[test]
fn the_parallel_switches_reach_the_labeler() {
    use vale_style::LabelPlacement;
    let (mut h, map) = land_pad(BOARDS[0]);

    tap(&mut h, "Places");
    tap(&mut h, SEGMENTS[1].0);
    assert!(control(&h, UPSIDE_DOWN).is_none());
    scroll_to(&mut h, FOLLOW_PARALLELS);
    tap(&mut h, FOLLOW_PARALLELS);
    assert!(classes(&h, map, "Places")[0].graticule);
    scroll_to(&mut h, UPSIDE_DOWN);
    tap(&mut h, UPSIDE_DOWN);
    assert!(classes(&h, map, "Places")[0].no_flip);
    let Placement::Point(p) = labeler_placement(&h, map, "Places", GeometryKind::Point) else {
        panic!("not a point placement");
    };
    assert!(p.graticule && p.no_flip);
    tap(&mut h, "Back to Labels");

    tap(&mut h, "Land");
    tap(&mut h, SEGMENTS[1].0);
    assert!(control(&h, UPSIDE_DOWN).is_none());
    scroll_to(&mut h, FOLLOW_PARALLELS);
    tap(&mut h, FOLLOW_PARALLELS);
    scroll_to(&mut h, UPSIDE_DOWN);
    tap(&mut h, UPSIDE_DOWN);
    let c = &classes(&h, map, "Land")[0];
    assert!(c.graticule && c.no_flip);
    let Placement::Polygon(p) = labeler_placement(&h, map, "Land", GeometryKind::Polygon) else {
        panic!("not a polygon placement");
    };
    assert!(p.graticule && p.no_flip);
    assert!(label_runs(&mut h, 0).iter().any(|g| g.text == "LAND"));

    // Curved text does not follow the parallels.
    scroll_up_to(&mut h, PLACEMENT);
    tap(&mut h, PLACEMENT);
    tap(&mut h, LabelPlacement::Curved.name());
    assert!(control(&h, FOLLOW_PARALLELS).is_none());
    assert!(control(&h, UPSIDE_DOWN).is_none());
    tap(&mut h, PLACEMENT);
    tap(&mut h, LabelPlacement::Horizontal.name());
    for name in [FOLLOW_PARALLELS, UPSIDE_DOWN] {
        scroll_to(&mut h, name);
        assert!(control(&h, name).is_some(), "{name}");
    }
}

#[test]
fn the_parallel_switches_work_with_a_finger() {
    use vale_style::LabelPlacement;
    for size in BOARDS {
        let what = format!("{size:?}");
        let (mut h, map) = land_pad(size);
        tap(&mut h, "Places");
        tap(&mut h, SEGMENTS[1].0);
        scroll_to(&mut h, FOLLOW_PARALLELS);
        tap(&mut h, FOLLOW_PARALLELS);
        scroll_to(&mut h, UPSIDE_DOWN);
        check_controls(&h, &format!("{what}: point class"));
        assert!(control(&h, UPSIDE_DOWN).is_some(), "{what}");
        tap(&mut h, "Back to Labels");
        tap(&mut h, "Land");
        tap(&mut h, SEGMENTS[1].0);
        tap(&mut h, PLACEMENT);
        check_controls(&h, &format!("{what}: placement page"));
        tap(&mut h, LabelPlacement::Parallel.name());
        assert_eq!(
            classes(&h, map, "Land")[0].placement,
            LabelPlacement::Parallel,
            "{what}"
        );
        scroll_to(&mut h, UPSIDE_DOWN);
        check_controls(&h, &format!("{what}: polygon class"));
        assert!(control(&h, UPSIDE_DOWN).is_some(), "{what}");
    }
}

#[test]
fn each_change_of_a_parallel_switch_is_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    h.state_mut().save_waiting().unwrap();
    let map = frame(&h, 0).map;
    let class = |h: &Pad| classes(h, map, "Places")[0].clone();
    show_tab(&mut h, FRAME_TABS[3]);
    tap(&mut h, "Places");
    tap(&mut h, SEGMENTS[1].0);
    let start = class(&h);
    scroll_to(&mut h, FOLLOW_PARALLELS);
    tap(&mut h, FOLLOW_PARALLELS);
    scroll_to(&mut h, UPSIDE_DOWN);
    tap(&mut h, UPSIDE_DOWN);
    let c = class(&h);
    assert!(c.graticule && c.no_flip);

    tap(&mut h, "Undo");
    let c = class(&h);
    assert!(c.graticule && !c.no_flip);
    tap(&mut h, "Undo");
    assert_eq!(class(&h), start);
}

#[test]
fn the_parallel_options_survive_a_close_and_an_open() {
    use vale_style::LabelPlacement;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut doc = Document::sample();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let mut s = state();
    s.doc = doc;
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    let map = frame(&h, 0).map;
    show_tab(&mut h, FRAME_TABS[3]);
    tap(&mut h, "Places");
    tap(&mut h, SEGMENTS[1].0);
    scroll_to(&mut h, FOLLOW_PARALLELS);
    tap(&mut h, FOLLOW_PARALLELS);
    scroll_to(&mut h, UPSIDE_DOWN);
    tap(&mut h, UPSIDE_DOWN);
    let land = layer_id(&h, "Land");
    let mut area = vale_style::LabelClass::new("Land", GeometryKind::Polygon, 9).unwrap();
    area.placement = LabelPlacement::Parallel;
    area.no_flip = true;
    h.state_mut().doc.set_label_classes(map, land, &[area]);
    let places = classes(&h, map, "Places");
    assert!(places[0].graticule && places[0].no_flip);
    let lands = classes(&h, map, "Land");
    let mut project = h.state().doc.project.clone();
    session.flush(&mut project, &mut []).unwrap();
    drop(session);

    let mut doc = Document::sample();
    let _session = Session::open(&path, &mut doc).unwrap();
    assert_eq!(doc.label_classes(Some(map), layer_id(&h, "Places")), places);
    assert_eq!(doc.label_classes(Some(map), land), lands);
}

/// The polygon placement of the class "Land".
fn land_placement(h: &Pad, map: MapId) -> vale_labeler::PolygonPlacement {
    match labeler_placement(h, map, "Land", GeometryKind::Polygon) {
        Placement::Polygon(p) => p,
        _ => panic!("not a polygon placement"),
    }
}

#[test]
fn a_tap_on_a_zone_changes_its_rank() {
    let (mut h, map) = land_pad(BOARDS[0]);
    open_land_placement(&mut h);
    scroll_to(&mut h, ZONES);
    tap(&mut h, ZONES);
    let top_left = zone_name(true, 0);
    assert_eq!(top_left, "Inside top left");
    assert_eq!(land_placement(&h, map).zones.inside[0], 1);
    tap(&mut h, &top_left);
    assert_eq!(classes(&h, map, "Land")[0].zones_inside[0], 2);
    assert_eq!(land_placement(&h, map).zones.inside[0], 2);
    tap(&mut h, &top_left);
    assert_eq!(land_placement(&h, map).zones.inside[0], 3);
    tap(&mut h, &top_left);
    assert_eq!(land_placement(&h, map).zones.inside[0], 0);
    tap(&mut h, &top_left);
    assert_eq!(land_placement(&h, map).zones.inside[0], 1);
    // The outside grid has no center.
    assert_eq!(zone_name(false, 4), "Outside right");
    assert!(control(&h, "Outside center").is_none());
    tap(&mut h, &zone_name(false, 4));
    assert_eq!(land_placement(&h, map).zones.outside[4], 1);
}

#[test]
fn an_outside_zone_shows_the_leader_line() {
    use vale_labeler::LeaderAnchor;
    let (mut h, map) = land_pad(BOARDS[0]);
    open_land_placement(&mut h);
    scroll_to(&mut h, ZONES);
    assert!(control(&h, LEADER_LINE).is_none());
    tap(&mut h, ZONES);
    tap(&mut h, "Outside right");
    tap(&mut h, "Back to Land");
    scroll_to(&mut h, LEADER_LINE);
    tap(&mut h, LEADER_LINE);
    tap(&mut h, vale_style::LeaderAnchor::Outline.name());
    assert_eq!(vale_style::LeaderAnchor::Outline.name(), "Nearest edge");
    assert_eq!(land_placement(&h, map).anchor, LeaderAnchor::Outline);
}

#[test]
fn the_polygon_switches_reach_the_labeler() {
    let (mut h, map) = land_pad(BOARDS[0]);
    open_land_placement(&mut h);
    let p = land_placement(&h, map);
    assert!(!p.over_holes && !p.avoid_other_polygons && p.largest_part_only);
    assert_eq!(p.repeat_distance, None);
    for name in [OVER_HOLES, AVOID_POLYGONS, LARGEST_PART, REPEAT_LABEL] {
        scroll_to(&mut h, name);
        tap(&mut h, name);
    }
    let p = land_placement(&h, map);
    assert!(p.over_holes && p.avoid_other_polygons && !p.largest_part_only);
    assert_eq!(p.repeat_distance, Some(vale_style::POLYGON_REPEAT_DISTANCE));
    scroll_to(&mut h, REPEAT_LABEL);
    tap(&mut h, REPEAT_LABEL);
    assert_eq!(land_placement(&h, map).repeat_distance, None);
    assert!(control(&h, &value_of(REPEAT_DISTANCE)).is_none());
}

#[test]
fn the_polygon_numbers_reach_the_labeler_in_points() {
    let (mut h, map) = land_pad(BOARDS[0]);
    open_land_placement(&mut h);
    scroll_to(&mut h, REPEAT_LABEL);
    tap(&mut h, REPEAT_LABEL);
    set_number(&mut h, REPEAT_DISTANCE, "800");
    set_number(&mut h, OVERRUN, "3");
    set_number(&mut h, MIN_AREA, "500");
    let c = &classes(&h, map, "Land")[0];
    assert_eq!(
        (c.polygon_repeat_distance, c.overrun, c.min_area),
        (800.0, 3.0, 500.0)
    );
    // A page unit is one point.
    let p = land_placement(&h, map);
    assert_eq!(p.repeat_distance, Some(800.0));
    assert_eq!(p.overrun, 3.0);
    assert_eq!(p.min_area, 500.0);
}

#[test]
fn the_polygon_options_work_with_a_finger() {
    for size in BOARDS {
        let what = format!("{size:?}");
        let (mut h, map) = land_pad(size);
        open_land_placement(&mut h);
        scroll_to(&mut h, ZONES);
        tap(&mut h, ZONES);
        check_controls(&h, &format!("{what}: zones page"));
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-atlas-label-zones");
        }
        for k in 0..9 {
            assert!(control(&h, &zone_name(true, k)).is_some(), "{what}: {k}");
        }
        // A small sheet shows the outside grid after a scroll.
        for k in 0..8 {
            scroll_to(&mut h, &zone_name(false, k));
            assert!(control(&h, &zone_name(false, k)).is_some(), "{what}: {k}");
        }
        check_controls(&h, &format!("{what}: outside zones"));
        tap(&mut h, &zone_name(false, 0));
        assert_eq!(classes(&h, map, "Land")[0].zones_outside[0], 1, "{what}");
        tap(&mut h, "Back to Land");
        scroll_to(&mut h, LEADER_LINE);
        tap(&mut h, LEADER_LINE);
        check_controls(&h, &format!("{what}: leader page"));
        tap(&mut h, "Back to Land");
        scroll_to(&mut h, REPEAT_LABEL);
        tap(&mut h, REPEAT_LABEL);
        for name in [
            OVER_HOLES,
            AVOID_POLYGONS,
            LARGEST_PART,
            &value_of(REPEAT_DISTANCE),
            &value_of(OVERRUN),
            &value_of(MIN_AREA),
        ] {
            scroll_up_to(&mut h, name);
            scroll_to(&mut h, name);
            assert!(control(&h, name).is_some(), "{what}: {name}");
            check_controls(&h, &format!("{what}: {name}"));
        }
    }
}

#[test]
fn the_polygon_options_survive_a_close_and_an_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut doc = Document::sample();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let mut s = state();
    s.doc = doc;
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    let map = frame(&h, 0).map;
    let land = layer_id(&h, "Land");
    let area = vale_style::LabelClass::new("Land", GeometryKind::Polygon, 9).unwrap();
    h.state_mut().doc.set_label_classes(map, land, &[area]);
    h.state_mut().touch();
    h.run_steps(2);
    show_tab(&mut h, FRAME_TABS[3]);
    open_land_placement(&mut h);
    scroll_to(&mut h, ZONES);
    tap(&mut h, ZONES);
    tap(&mut h, "Inside top");
    tap(&mut h, "Outside bottom");
    tap(&mut h, "Back to Land");
    scroll_to(&mut h, LEADER_LINE);
    tap(&mut h, LEADER_LINE);
    tap(&mut h, vale_style::LeaderAnchor::Center.name());
    tap(&mut h, "Back to Land");
    for name in [OVER_HOLES, AVOID_POLYGONS, LARGEST_PART, REPEAT_LABEL] {
        scroll_to(&mut h, name);
        tap(&mut h, name);
    }
    set_number(&mut h, REPEAT_DISTANCE, "600");
    set_number(&mut h, OVERRUN, "2");
    set_number(&mut h, MIN_AREA, "250");
    let lands = classes(&h, map, "Land");
    let c = &lands[0];
    assert_eq!((c.zones_inside[1], c.zones_outside[6]), (2, 1));
    assert_eq!(c.anchor, vale_style::LeaderAnchor::Center);
    assert!(c.over_holes && c.avoid_polygons && !c.largest_part && c.polygon_repeat);
    assert_eq!(
        (c.polygon_repeat_distance, c.overrun, c.min_area),
        (600.0, 2.0, 250.0)
    );
    let mut project = h.state().doc.project.clone();
    session.flush(&mut project, &mut []).unwrap();
    drop(session);

    let mut doc = Document::sample();
    let _session = Session::open(&path, &mut doc).unwrap();
    assert_eq!(doc.label_classes(Some(map), land), lands);
}

/// Opens the Fallbacks page of the first class of `layer`.
fn open_fallbacks(h: &mut Pad, layer: &str) {
    tap(h, layer);
    tap(h, SEGMENTS[2].0);
    scroll_to(h, FALLBACKS);
    tap(h, FALLBACKS);
}

/// The fallbacks of the first class of "Places", each with its switch.
fn place_fallbacks(h: &Pad, map: MapId) -> Vec<(vale_style::LabelFallback, bool)> {
    (classes(h, map, "Places")[0].fallbacks.iter())
        .map(|r| (r.fallback, r.on))
        .collect()
}

#[test]
fn a_tap_or_a_drag_on_the_fallbacks_page_is_one_undo_step() {
    use vale_style::LabelFallback::{Abbreviate, Compress, Leader, SmallerFont, Stack, Truncate};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    let map = frame(&h, 0).map;
    h.state_mut().save_waiting().unwrap();
    show_tab(&mut h, FRAME_TABS[3]);
    open_fallbacks(&mut h, "Places");
    let start = classes(&h, map, "Places")[0].clone();
    let all_on = vec![
        (SmallerFont, true),
        (Compress, true),
        (Stack, true),
        (Abbreviate, true),
        (Leader, true),
        (Truncate, false),
    ];
    assert_eq!(place_fallbacks(&h, map), all_on);

    tap(&mut h, Abbreviate.name());
    let off = vec![
        (SmallerFont, true),
        (Compress, true),
        (Stack, true),
        (Abbreviate, false),
        (Leader, true),
        (Truncate, false),
    ];
    assert_eq!(place_fallbacks(&h, map), off);

    // A finger drags the leader line to the top.
    let to = below(&h, SmallerFont.name(), -10.0);
    hold_drag(&mut h, Leader.name(), to);
    let moved = vec![
        (Leader, true),
        (SmallerFont, true),
        (Compress, true),
        (Stack, true),
        (Abbreviate, false),
        (Truncate, false),
    ];
    assert_eq!(place_fallbacks(&h, map), moved);

    tap(&mut h, "Undo");
    assert_eq!(place_fallbacks(&h, map), off);
    tap(&mut h, "Undo");
    assert_eq!(classes(&h, map, "Places")[0], start);
}

#[test]
fn a_line_class_has_no_stacked_lines_or_leader_line() {
    use vale_style::LabelFallback::{Abbreviate, Compress, Leader, SmallerFont, Stack, Truncate};
    let mut h = labels_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    open_fallbacks(&mut h, "Rivers");
    for f in [SmallerFont, Compress, Abbreviate, Truncate] {
        assert!(control(&h, f.name()).is_some(), "{}", f.name());
    }
    for name in [Stack.name(), Leader.name(), &value_of(MAX_LINES)] {
        assert!(control(&h, name).is_none(), "{name}");
    }
    for name in [BREAK_AT_SPACES, OTHER_SEPARATORS, &value_of(MIN_LINE_CHARS)] {
        assert!(control(&h, name).is_none(), "{name}");
    }
    assert!(control(&h, &value_of(LEADER_DISTANCE)).is_none());
    assert!(h.query_by_label(LINE_FALLBACKS).is_some());

    // A drag among the rows that show skips the rows that do not.
    let to = below(&h, SmallerFont.name(), -10.0);
    hold_drag(&mut h, Abbreviate.name(), to);
    let order: Vec<_> = (classes(&h, map, "Rivers")[0].fallbacks.iter())
        .map(|r| r.fallback)
        .collect();
    assert_eq!(
        order,
        [Abbreviate, SmallerFont, Compress, Stack, Leader, Truncate]
    );
}

#[test]
fn the_steppers_of_the_fallbacks_page_change_the_numbers() {
    let mut h = labels_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    open_fallbacks(&mut h, "Places");
    set_number(&mut h, MIN_SIZE, "8");
    scroll_to(&mut h, &value_of(SIZE_STEP));
    step(&mut h, SIZE_STEP, true);
    set_number(&mut h, MAX_LINES, "3");
    scroll_to(&mut h, &value_of(MAX_LINES));
    step(&mut h, MAX_LINES, true);
    // The plus button stops at the most lines.
    assert!(control(&h, &format!("Increase {MAX_LINES}")).is_none());
    set_number(&mut h, LEADER_DISTANCE, "20");
    let c = &classes(&h, map, "Places")[0];
    assert_eq!((c.min_size, c.size_step), (8.0, 1.25));
    assert_eq!(c.max_lines, 4);
    assert_eq!(c.leader_distance, 20.0);
}

/// Adds the abbreviation "Lake", "L." on the Abbreviations page.
fn add_lake(h: &mut Pad) {
    scroll_to(h, ADD_ABBREVIATION);
    tap(h, ADD_ABBREVIATION);
    let n = vale_style::ABBREVIATIONS.len() + 1;
    let word = format!("{WORD} {n}");
    scroll_to(h, &word);
    type_text(h, &word, "Lake");
    type_text(h, &format!("{SHORT_FORM} {n}"), "L.");
}

#[test]
fn the_abbreviations_page_adds_edits_and_deletes_a_pair() {
    let mut h = labels_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    open_fallbacks(&mut h, "Places");
    scroll_to(&mut h, ABBREVIATIONS);
    tap(&mut h, ABBREVIATIONS);
    let pairs = |h: &Pad| classes(h, map, "Places")[0].abbreviations.clone();
    assert_eq!(pairs(&h), vale_style::default_abbreviations());
    add_lake(&mut h);
    let list = pairs(&h);
    assert_eq!(list.len(), vale_style::ABBREVIATIONS.len() + 1);
    assert_eq!(list.last().unwrap(), &("Lake".to_owned(), "L.".to_owned()));

    scroll_up_to(&mut h, &format!("{WORD} 1"));
    type_text(&mut h, &format!("{SHORT_FORM} 1"), "Mnt.");
    assert_eq!(pairs(&h)[0], ("Mount".to_owned(), "Mnt.".to_owned()));
    swipe_row(&mut h, &format!("{ABBREVIATION} 1"), -120.0);
    tap(&mut h, &format!("{DELETE_ABBREVIATION} 1"));
    let list = pairs(&h);
    assert_eq!(list[0].0, "Mountains");
    assert_eq!(list.len(), vale_style::ABBREVIATIONS.len());
    tap(&mut h, "Back to Fallbacks");
    assert_eq!(
        h.state().atlas.label_page,
        Some(vale_app::ui::atlas::ClassPage::Fallbacks)
    );
}

#[test]
fn the_fallback_pages_work_with_a_finger() {
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = labels_pad(size);
        open_fallbacks(&mut h, "Places");
        check_controls(&h, &format!("{what}: fallbacks page"));
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-atlas-label-fallbacks");
        }
        for name in [
            &value_of(MIN_SIZE),
            &value_of(SIZE_STEP),
            &value_of(MIN_WIDTH),
            &value_of(WIDTH_STEP),
            &value_of(MAX_LINES),
            BREAK_AT_SPACES,
            OTHER_SEPARATORS,
            &value_of(MIN_LINE_CHARS),
            &value_of(MAX_LINE_CHARS),
            vale_style::StackAlign::Right.name(),
            ABBREVIATIONS,
            TRUNCATION_MARKER,
            &value_of(LEADER_DISTANCE),
        ] {
            scroll_to(&mut h, name);
            assert!(control(&h, name).is_some(), "{what}: {name}");
            check_controls(&h, &format!("{what}: {name}"));
        }
        nudge_up_to(&mut h, ABBREVIATIONS);
        tap(&mut h, ABBREVIATIONS);
        check_controls(&h, &format!("{what}: abbreviations page"));
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-atlas-label-abbreviations");
        }
        scroll_to(&mut h, ADD_ABBREVIATION);
        for name in [ADD_ABBREVIATION, &format!("{ABBREVIATION} 12")] {
            assert!(control(&h, name).is_some(), "{what}: {name}");
        }
        check_controls(&h, &format!("{what}: bottom of the abbreviations"));
        tap(&mut h, "Back to Fallbacks");
        tap(&mut h, "Back to Places");
        tap(&mut h, "Back to Labels");
        open_fallbacks(&mut h, "Rivers");
        check_controls(&h, &format!("{what}: line fallbacks"));
    }
}

#[test]
fn the_fallback_options_survive_a_close_and_an_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut doc = Document::sample();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let mut s = state();
    s.doc = doc;
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    let map = frame(&h, 0).map;
    show_tab(&mut h, FRAME_TABS[3]);
    open_fallbacks(&mut h, "Places");
    tap(&mut h, vale_style::LabelFallback::Stack.name());
    set_number(&mut h, MIN_SIZE, "7");
    set_number(&mut h, MAX_LINES, "3");
    set_number(&mut h, LEADER_DISTANCE, "15");
    nudge_up_to(&mut h, ABBREVIATIONS);
    tap(&mut h, ABBREVIATIONS);
    add_lake(&mut h);
    let places = classes(&h, map, "Places");
    let c = &places[0];
    assert!(!c.fallbacks[2].on);
    assert_eq!((c.min_size, c.max_lines, c.leader_distance), (7.0, 3, 15.0));
    assert_eq!(c.abbreviations.last().unwrap().0, "Lake");
    let mut project = h.state().doc.project.clone();
    session.flush(&mut project, &mut []).unwrap();
    drop(session);
    let mut doc = Document::sample();
    let _session = Session::open(&path, &mut doc).unwrap();
    assert_eq!(doc.label_classes(Some(map), layer_id(&h, "Places")), places);
}

#[test]
fn the_fallback_options_reach_the_labeler() {
    use vale_labeler::Fallback;
    use vale_style::LabelFallback::{Abbreviate, Leader};
    let mut h = labels_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    open_fallbacks(&mut h, "Places");
    tap(&mut h, Abbreviate.name());
    let to = below(&h, "Smaller font", -10.0);
    hold_drag(&mut h, Leader.name(), to);
    set_number(&mut h, MIN_SIZE, "5");
    set_number(&mut h, SIZE_STEP, "0.5");
    set_number(&mut h, MAX_LINES, "3");
    set_number(&mut h, LEADER_DISTANCE, "18");
    let f = vale_app::labels::fallbacks(&classes(&h, map, "Places")[0]);
    assert_eq!(
        f.order,
        [
            Fallback::Leader,
            Fallback::SmallerFont,
            Fallback::Compress,
            Fallback::Stack
        ]
    );
    // A page unit is one point.
    assert_eq!((f.min_size, f.size_step), (5.0, 0.5));
    assert_eq!(f.max_lines, 3);
    assert_eq!(f.leader_distance, 18.0);
    assert_eq!(f.abbreviations, vale_style::default_abbreviations());
}

/// Sets the options of the fallbacks "Smaller font", "Narrow letters",
/// "Stacked lines", and "Truncation" of the first class of "Places" on its
/// open Fallbacks page.
fn set_new_fallback_options(h: &mut Pad) {
    scroll_to(h, &value_of(MIN_WIDTH));
    set_number(h, MIN_WIDTH, "60");
    scroll_to(h, &value_of(WIDTH_STEP));
    step(h, WIDTH_STEP, true);
    scroll_to(h, BREAK_AT_SPACES);
    tap(h, BREAK_AT_SPACES);
    scroll_to(h, OTHER_SEPARATORS);
    type_text(h, OTHER_SEPARATORS, "-/");
    set_number(h, MIN_LINE_CHARS, "30");
    set_number(h, MAX_LINE_CHARS, "10");
    let left = vale_style::StackAlign::Left.name();
    scroll_to(h, left);
    tap(h, left);
    scroll_to(h, TRUNCATION_MARKER);
    type_text(h, TRUNCATION_MARKER, "…");
}

#[test]
fn the_new_fallback_controls_change_the_class() {
    let mut h = labels_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    open_fallbacks(&mut h, "Places");
    let c = classes(&h, map, "Places")[0].clone();
    assert_eq!((c.min_width, c.width_step), (80.0, 5.0));
    assert_eq!(c.stack_separators, " ");
    set_new_fallback_options(&mut h);
    let c = &classes(&h, map, "Places")[0];
    assert_eq!((c.min_width, c.width_step), (60.0, 10.0));
    assert_eq!(c.stack_separators, "-/");
    // Each count keeps the fewest characters at most the most characters.
    assert_eq!((c.min_line_chars, c.max_line_chars), (10, 10));
    assert_eq!(c.stack_align, vale_style::StackAlign::Left);
    assert_eq!(c.truncation_marker, "…");
    assert!(h.query_by_label(SEPARATORS_HINT).is_some());

    // The space comes first, and the field shows the other separators.
    scroll_up_to(&mut h, BREAK_AT_SPACES);
    tap(&mut h, BREAK_AT_SPACES);
    assert_eq!(classes(&h, map, "Places")[0].stack_separators, " -/");
    type_text(&mut h, OTHER_SEPARATORS, "- ,");
    assert_eq!(classes(&h, map, "Places")[0].stack_separators, " -,");
}

#[test]
fn each_new_fallback_control_is_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    let map = frame(&h, 0).map;
    h.state_mut().save_waiting().unwrap();
    show_tab(&mut h, FRAME_TABS[3]);
    open_fallbacks(&mut h, "Places");
    let start = classes(&h, map, "Places")[0].clone();
    let mut states = vec![start.clone()];
    scroll_to(&mut h, &value_of(MIN_WIDTH));
    step(&mut h, MIN_WIDTH, false);
    states.push(classes(&h, map, "Places")[0].clone());
    scroll_to(&mut h, BREAK_AT_SPACES);
    tap(&mut h, BREAK_AT_SPACES);
    states.push(classes(&h, map, "Places")[0].clone());
    let right = vale_style::StackAlign::Right.name();
    scroll_to(&mut h, right);
    tap(&mut h, right);
    states.push(classes(&h, map, "Places")[0].clone());
    let last = states.last().unwrap();
    assert_eq!(last.min_width, 75.0);
    assert_eq!(last.stack_separators, "");
    assert_eq!(last.stack_align, vale_style::StackAlign::Right);
    for (n, before) in states.iter().rev().skip(1).enumerate() {
        tap(&mut h, "Undo");
        assert_eq!(&classes(&h, map, "Places")[0], before, "undo {}", n + 1);
    }
}

#[test]
fn a_drag_that_puts_truncation_first_keeps_it_after_the_text_fallbacks() {
    use vale_style::LabelFallback::{Abbreviate, Compress, Leader, SmallerFont, Stack, Truncate};
    let mut h = labels_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    open_fallbacks(&mut h, "Places");
    tap(&mut h, Truncate.name());
    let to = below(&h, SmallerFont.name(), -10.0);
    hold_drag(&mut h, Truncate.name(), to);
    let order: Vec<_> = (classes(&h, map, "Places")[0].fallbacks.iter())
        .map(|r| (r.fallback, r.on))
        .collect();
    assert_eq!(
        order,
        [
            (SmallerFont, true),
            (Compress, true),
            (Stack, true),
            (Abbreviate, true),
            (Truncate, true),
            (Leader, true),
        ]
    );
    // The rows show the same order.
    let y = |f: vale_style::LabelFallback| control(&h, f.name()).unwrap().center().y;
    assert!(y(Abbreviate) < y(Truncate) && y(Truncate) < y(Leader));
}

#[test]
fn the_new_fallback_options_reach_the_labeler() {
    use vale_labeler::{Fallback, StackAlign};
    use vale_style::LabelFallback::Truncate;
    let mut h = labels_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    open_fallbacks(&mut h, "Places");
    tap(&mut h, Truncate.name());
    set_new_fallback_options(&mut h);
    let f = vale_app::labels::fallbacks(&classes(&h, map, "Places")[0]);
    assert_eq!(
        f.order,
        [
            Fallback::SmallerFont,
            Fallback::Compress,
            Fallback::Stack,
            Fallback::Abbreviate,
            Fallback::Leader,
            Fallback::Truncate,
        ]
    );
    // The labeler takes the widths as fractions of the full width.
    assert!((f.min_width - 0.6).abs() < 1e-9 && (f.width_step - 0.1).abs() < 1e-9);
    assert_eq!(f.stack_separators, "-/");
    assert_eq!((f.min_line_chars, f.max_line_chars), (10, 10));
    assert_eq!(f.stack_align, StackAlign::Left);
    assert_eq!(f.truncation_marker, "…");
}

/// The color of the leader lines in the leader tests.
const LEADER_COLOR: vale_render::Color = vale_render::Color::rgb(200, 10, 90);

/// The color of the halo of the leader lines in the leader tests.
const LEADER_HALO: vale_render::Color = vale_render::Color::rgb(10, 200, 90);

/// A leader line in the colors of the leader tests.
fn leader_style() -> vale_style::LeaderStyle {
    vale_style::LeaderStyle {
        color: Some(LEADER_COLOR),
        halo_color: Some(LEADER_HALO),
        ..Default::default()
    }
}

/// The items of the first frame, with the class "Land" outside its polygons and its leader
/// line in `leader`.
fn leader_frame(h: &mut Pad, map: MapId, leader: vale_style::LeaderStyle) -> Vec<Item> {
    let land = layer_id(h, "Land");
    let mut class = classes(h, map, "Land")[0].clone();
    class.zones_inside = [0; 9];
    class.zones_outside = [1; 8];
    class.leader = leader;
    h.state_mut().doc.set_label_classes(map, land, &[class]);
    h.state_mut().touch();
    h.run_steps(2);
    frame_items(h, 0)
}

/// The paths and the widths of the strokes in `color`.
fn strokes_in(items: &[Item], of: vale_render::Color) -> Vec<(kurbo::BezPath, f64)> {
    (items.iter())
        .filter_map(|i| match i {
            Item::Stroke {
                path, color, width, ..
            } if *color == of => Some((path.clone(), *width)),
            _ => None,
        })
        .collect()
}

/// The paths of the fills in `color`.
fn fills_in(items: &[Item], of: vale_render::Color) -> Vec<kurbo::BezPath> {
    (items.iter())
        .filter_map(|i| match i {
            Item::Fill { path, color, .. } if *color == of => Some(path.clone()),
            _ => None,
        })
        .collect()
}

/// The first and the last point of a path.
fn path_ends(path: &kurbo::BezPath) -> (Point, Point) {
    use kurbo::PathEl;
    let point = |e: &PathEl| match *e {
        PathEl::MoveTo(p) | PathEl::LineTo(p) => p,
        _ => panic!("not a line: {e:?}"),
    };
    let els = path.elements();
    (point(&els[0]), point(&els[els.len() - 1]))
}

/// The ends of the leader line in `items` that starts nearest to `anchor`.
fn leader_from(items: &[Item], anchor: Point) -> (Point, Point) {
    (strokes_in(items, LEADER_COLOR).iter())
        .map(|(path, _)| path_ends(path))
        .min_by(|a, b| a.0.distance(anchor).total_cmp(&b.0.distance(anchor)))
        .unwrap()
}

/// The number of subpaths of a path.
fn subpaths(path: &kurbo::BezPath) -> usize {
    (path.elements().iter())
        .filter(|e| matches!(e, kurbo::PathEl::MoveTo(_)))
        .count()
}

#[test]
fn a_label_outside_its_polygon_draws_a_leader_line() {
    let (mut h, map) = land_pad(BOARDS[0]);
    let land = layer_id(&h, "Land");
    let mut class = classes(&h, map, "Land")[0].clone();
    class.leader = leader_style();
    // The fallback "Leader line" uses the zones outside too.
    for r in &mut class.fallbacks {
        r.on = false;
    }
    h.state_mut()
        .doc
        .set_label_classes(map, land, std::slice::from_ref(&class));
    h.state_mut().touch();
    h.run_steps(2);
    assert!(strokes_in(&frame_items(&mut h, 0), LEADER_COLOR).is_empty());

    let items = leader_frame(&mut h, map, leader_style());
    assert!(label_runs(&mut h, 0).iter().any(|g| g.text == "LAND"));
    let lines = strokes_in(&items, LEADER_COLOR);
    assert!(!lines.is_empty());
    for (path, width) in &lines {
        assert_eq!(*width, vale_style::LeaderStyle::default().width);
        assert_eq!(subpaths(path), 1);
    }
    // The leaders are under the text.
    let first_glyphs = items.iter().position(|i| matches!(i, Item::Glyphs(_)));
    let last_leader = items
        .iter()
        .rposition(|i| matches!(i, Item::Stroke { color, .. } if *color == LEADER_COLOR));
    assert!(last_leader < first_glyphs);
}

#[test]
fn the_leader_line_style_reaches_the_display_list() {
    use vale_style::{LeaderEnd, LeaderStyle};
    let (mut h, map) = land_pad(BOARDS[0]);
    let base = leader_style();
    let items = leader_frame(&mut h, map, base);
    let lines = strokes_in(&items, LEADER_COLOR);
    assert!(!lines.is_empty());
    // The longest leader, so that an end mark is shorter than it.
    let k = (0..lines.len())
        .max_by(|&a, &b| {
            let len = |i: usize| {
                let (a, e) = path_ends(&lines[i].0);
                a.distance(e)
            };
            len(a).total_cmp(&len(b))
        })
        .unwrap();
    let (anchor, end) = path_ends(&lines[k].0);
    let length = anchor.distance(end);
    assert!(length > 0.0);
    assert!(fills_in(&items, LEADER_COLOR).is_empty());

    // A hidden line draws nothing, and the label keeps its place.
    let items = leader_frame(
        &mut h,
        map,
        LeaderStyle {
            show: false,
            ..base
        },
    );
    assert!(strokes_in(&items, LEADER_COLOR).is_empty());
    assert!(label_runs(&mut h, 0).iter().any(|g| g.text == "LAND"));

    let items = leader_frame(&mut h, map, LeaderStyle { width: 2.0, ..base });
    assert_eq!(strokes_in(&items, LEADER_COLOR)[k].1, 2.0);

    // The alpha of the leader color reaches the strokes.
    let half = vale_render::Color {
        a: 128,
        ..LEADER_COLOR
    };
    let faded = LeaderStyle {
        color: Some(half),
        ..base
    };
    let items = leader_frame(&mut h, map, faded);
    assert_eq!(strokes_in(&items, half).len(), lines.len());

    let dashed = LeaderStyle {
        dashed: true,
        dash: 1.0,
        dash_gap: 1.0,
        ..base
    };
    let items = leader_frame(&mut h, map, dashed);
    let (path, _) = &strokes_in(&items, LEADER_COLOR)[k];
    assert!(subpaths(path) > 2, "{}", subpaths(path));

    let halo = LeaderStyle {
        halo: true,
        halo_width: 1.5,
        ..base
    };
    let items = leader_frame(&mut h, map, halo);
    let halos = strokes_in(&items, LEADER_HALO);
    assert_eq!(halos.len(), lines.len());
    assert_eq!(halos[k].1, base.width + 3.0);
    assert_eq!(strokes_in(&items, LEADER_COLOR).len(), lines.len());
    // The halo is under the line.
    let at =
        |c| (items.iter()).position(|i| matches!(i, Item::Stroke { color, .. } if *color == c));
    assert!(at(LEADER_HALO) < at(LEADER_COLOR));

    let dot = LeaderStyle {
        end: LeaderEnd::Dot,
        end_size: 4.0,
        ..base
    };
    let items = leader_frame(&mut h, map, dot);
    let marks = fills_in(&items, LEADER_COLOR);
    assert_eq!(marks.len(), lines.len());
    let bounds = kurbo::Shape::bounding_box(&marks[k]);
    assert!(bounds.center().distance(anchor) < 0.01, "{bounds:?}");
    assert!((bounds.width() - 4.0).abs() < 0.05, "{bounds:?}");

    let arrow = LeaderStyle {
        end: LeaderEnd::Arrow,
        end_size: 4.0,
        ..base
    };
    let items = leader_frame(&mut h, map, arrow);
    let marks = fills_in(&items, LEADER_COLOR);
    assert_eq!(marks.len(), lines.len());
    let bounds = kurbo::Shape::bounding_box(&marks[k]);
    assert!(bounds.inflate(0.01, 0.01).contains(anchor), "{bounds:?}");
    // The line stops at the base of the arrow.
    let (from, to) = leader_from(&items, anchor);
    assert!((from.distance(anchor) - 4.0).abs() < 1e-6);
    assert!(to.distance(end) < 1e-6);

    let gaps = LeaderStyle {
        label_gap: 3.0,
        anchor_gap: 2.0,
        ..base
    };
    let items = leader_frame(&mut h, map, gaps);
    let (from, to) = leader_from(&items, anchor);
    assert!((from.distance(anchor) - 2.0).abs() < 1e-6);
    // The default gap at the label is 1 point.
    assert!((from.distance(to) - (length - 4.0)).abs() < 1e-6);
}

/// Taps the color square of the color row `name`, near its top right corner, and closes the
/// picker.
fn pick_color(h: &mut Pad, name: &str) {
    scroll_to(h, name);
    tap(h, name);
    let shade = format!("{name} shade");
    scroll_to(h, &shade);
    let square = control(h, &shade).unwrap();
    tap_with(h, square.right_top() + vec2(-4.0, 4.0), Input::Finger);
    close_picker(h);
}

/// Opens the color picker of the color row `name`, taps its opacity strip
/// at the fraction `t` of its width, and closes the picker.
fn pick_opacity(h: &mut Pad, name: &str, t: f32) {
    scroll_to(h, name);
    tap(h, name);
    let strip = format!("{name} opacity");
    scroll_to(h, &strip);
    let rect = control(h, &strip).unwrap();
    let at = pos2(rect.left() + t * rect.width(), rect.center().y);
    tap_with(h, at, Input::Finger);
    close_picker(h);
}

#[test]
fn the_leader_line_page_edits_the_style() {
    use vale_style::{LeaderEnd, LeaderStyle};
    let (mut h, map) = land_pad(BOARDS[0]);
    let leader = |h: &Pad| classes(h, map, "Land")[0].leader;
    let text = classes(&h, map, "Land")[0].color;
    open_leader_page(&mut h);
    assert_eq!(leader(&h), LeaderStyle::default());

    scroll_tap(&mut h, SHOW_LINE);
    assert!(!leader(&h).show);
    assert!(control(&h, MATCH_TEXT).is_none());
    assert!(control(&h, &value_of(LINE_WIDTH)).is_none());
    scroll_tap(&mut h, SHOW_LINE);
    assert!(leader(&h).show);

    assert!(control(&h, COLOR).is_none());
    scroll_tap(&mut h, MATCH_TEXT);
    assert_eq!(leader(&h).color, Some(text));
    pick_color(&mut h, COLOR);
    let color = leader(&h).color.unwrap();
    assert_ne!((color.r, color.g, color.b), (text.r, text.g, text.b));

    set_number(&mut h, LINE_WIDTH, "2");
    assert!(control(&h, &value_of("Opacity")).is_none());
    pick_opacity(&mut h, COLOR, 0.5);
    scroll_tap(&mut h, DASHED);
    set_number(&mut h, DASH, "4");
    set_number(&mut h, DASH_GAP, "1");
    scroll_tap(&mut h, HALO);
    set_number(&mut h, HALO_WIDTH, "2");
    assert!(control(&h, HALO_COLOR).is_none());
    scroll_tap(&mut h, MATCH_HALO);
    let halo = classes(&h, map, "Land")[0].halo_color;
    assert_eq!(leader(&h).halo_color, Some(halo));
    pick_color(&mut h, HALO_COLOR);
    scroll_tap(&mut h, LeaderEnd::Arrow.name());
    set_number(&mut h, END_SIZE, "5");
    set_number(&mut h, LABEL_GAP, "2");
    set_number(&mut h, ANCHOR_GAP, "1");

    let l = leader(&h);
    assert_eq!(l.width, 2.0);
    assert!(
        (l.color.unwrap().a as i32 - 128).abs() <= 2,
        "{:?}",
        l.color
    );
    assert!(l.dashed);
    assert_eq!((l.dash, l.dash_gap), (4.0, 1.0));
    assert!(l.halo);
    assert_eq!(l.halo_width, 2.0);
    let c = l.halo_color.unwrap();
    assert_ne!((c.r, c.g, c.b), (halo.r, halo.g, halo.b));
    assert_eq!((l.end, l.end_size), (LeaderEnd::Arrow, 5.0));
    assert_eq!((l.label_gap, l.anchor_gap), (2.0, 1.0));

    scroll_tap(&mut h, LeaderEnd::None.name());
    assert_eq!(leader(&h).end, LeaderEnd::None);
    assert!(control(&h, &value_of(END_SIZE)).is_none());
    scroll_tap(&mut h, MATCH_TEXT);
    assert_eq!(leader(&h).color, None);
    scroll_tap(&mut h, MATCH_HALO);
    assert_eq!(leader(&h).halo_color, None);
    assert!(control(&h, HALO_COLOR).is_none());
}

#[test]
fn the_leader_line_page_works_with_a_finger() {
    use vale_style::{LeaderAnchor, LeaderEnd};
    for size in BOARDS {
        let what = format!("{size:?}");
        let (mut h, _) = land_pad(size);
        open_leader_page(&mut h);
        check_controls(&h, &format!("{what}: leader page"));
        for name in [
            MATCH_TEXT,
            DASHED,
            HALO,
            MATCH_HALO,
            LeaderEnd::Arrow.name(),
        ] {
            scroll_tap(&mut h, name);
        }
        scroll_up_to(&mut h, LeaderAnchor::Center.name());
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-atlas-leader-line");
        }
        if size == BOARDS[3] {
            screenshot::save(&mut h, "pad-atlas-leader-line-small");
        }
        let names = [
            LeaderAnchor::Center.name().to_owned(),
            LeaderAnchor::Inside.name().to_owned(),
            LeaderAnchor::Outline.name().to_owned(),
            SHOW_LINE.to_owned(),
            MATCH_TEXT.to_owned(),
            COLOR.to_owned(),
            value_of(LINE_WIDTH),
            DASHED.to_owned(),
            value_of(DASH),
            value_of(DASH_GAP),
            HALO.to_owned(),
            MATCH_HALO.to_owned(),
            HALO_COLOR.to_owned(),
            value_of(HALO_WIDTH),
            LeaderEnd::None.name().to_owned(),
            LeaderEnd::Dot.name().to_owned(),
            LeaderEnd::Arrow.name().to_owned(),
            value_of(END_SIZE),
            value_of(LABEL_GAP),
            value_of(ANCHOR_GAP),
        ];
        for name in &names {
            scroll_up_to(&mut h, name);
            scroll_to(&mut h, name);
            assert!(control(&h, name).is_some(), "{what}: {name}");
            check_controls(&h, &format!("{what}: {name}"));
        }
    }
}

#[test]
fn each_tap_on_a_leader_switch_is_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    let map = frame(&h, 0).map;
    let land = layer_id(&h, "Land");
    let mut area = vale_style::LabelClass::new("Land", GeometryKind::Polygon, 9).unwrap();
    area.zones_outside[4] = 1;
    h.state_mut().doc.set_label_classes(map, land, &[area]);
    h.state_mut().touch();
    h.state_mut().save_waiting().unwrap();
    let leader = |h: &Pad| classes(h, map, "Land")[0].leader;
    show_tab(&mut h, FRAME_TABS[3]);
    open_land_placement(&mut h);
    scroll_to(&mut h, LEADER_LINE);
    tap(&mut h, LEADER_LINE);
    let start = leader(&h);
    scroll_tap(&mut h, DASHED);
    scroll_tap(&mut h, vale_style::LeaderEnd::Dot.name());
    let l = leader(&h);
    assert!(l.dashed);
    assert_eq!(l.end, vale_style::LeaderEnd::Dot);

    tap(&mut h, "Undo");
    let l = leader(&h);
    assert!(l.dashed);
    assert_eq!(l.end, vale_style::LeaderEnd::None);
    tap(&mut h, "Undo");
    assert_eq!(leader(&h), start);
}

#[test]
fn the_leader_style_survives_a_close_and_an_open() {
    use vale_style::{LeaderEnd, LeaderStyle};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut doc = Document::sample();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let mut s = state();
    s.doc = doc;
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    let map = frame(&h, 0).map;
    let land = layer_id(&h, "Land");
    let mut area = vale_style::LabelClass::new("Land", GeometryKind::Polygon, 9).unwrap();
    area.zones_outside[4] = 1;
    h.state_mut().doc.set_label_classes(map, land, &[area]);
    h.state_mut().touch();
    h.run_steps(2);
    show_tab(&mut h, FRAME_TABS[3]);
    open_land_placement(&mut h);
    scroll_to(&mut h, LEADER_LINE);
    tap(&mut h, LEADER_LINE);
    for name in [MATCH_TEXT, DASHED, HALO, LeaderEnd::Arrow.name()] {
        scroll_tap(&mut h, name);
    }
    scroll_up_to(&mut h, &value_of(LINE_WIDTH));
    set_number(&mut h, LINE_WIDTH, "2");
    set_number(&mut h, ANCHOR_GAP, "3");
    let lands = classes(&h, map, "Land");
    let l = lands[0].leader;
    assert_ne!(l, LeaderStyle::default());
    assert!(l.color.is_some() && l.dashed && l.halo);
    assert_eq!((l.end, l.width, l.anchor_gap), (LeaderEnd::Arrow, 2.0, 3.0));
    let mut project = h.state().doc.project.clone();
    session.flush(&mut project, &mut []).unwrap();
    drop(session);

    let mut doc = Document::sample();
    let _session = Session::open(&path, &mut doc).unwrap();
    assert_eq!(doc.label_classes(Some(map), land), lands);
}

/// Saves a picture of a leader line with a halo, a dash, and an arrow, at four times the size.
#[test]
fn manual_a_leader_line_with_a_halo_a_dash_and_an_arrow() {
    use vale_style::{LeaderEnd, LeaderStyle};
    if std::env::var_os("VALE_SCREENSHOTS").is_none() {
        return;
    }
    let (mut h, map) = land_pad(BOARDS[0]);
    let style = LeaderStyle {
        dashed: true,
        halo: true,
        halo_color: Some(vale_render::Color::rgb(255, 255, 255)),
        end: LeaderEnd::Arrow,
        end_size: 4.0,
        ..leader_style()
    };
    let items = leader_frame(&mut h, map, style);
    let (path, _) = &strokes_in(&items, LEADER_COLOR)[0];
    let around = kurbo::Shape::bounding_box(path).inflate(60.0, 30.0);
    let mut list = vale_render::DisplayList::new(around.x1, around.y1);
    list.push(Item::Fill {
        path: kurbo::Shape::to_path(&kurbo::Rect::new(0.0, 0.0, around.x1, around.y1), 0.1),
        color: vale_render::Color::rgb(255, 255, 255),
        rule: vale_render::FillRule::NonZero,
    });
    list.items.extend(items);
    let scale = 4.0;
    let png = vale_render::render_png(&list, scale).unwrap();
    let image = image::load_from_memory(&png).unwrap();
    let crop = image.crop_imm(
        (around.x0.max(0.0) * scale) as u32,
        (around.y0.max(0.0) * scale) as u32,
        (around.width() * scale) as u32,
        (around.height() * scale) as u32,
    );
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/app");
    std::fs::create_dir_all(dir).unwrap();
    crop.save(format!("{dir}/test-leader-line.png")).unwrap();
}

#[test]
fn the_conflict_options_reach_the_labeler() {
    let mut h = labeled_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    let count = |h: &mut Pad| place_texts(h, 0).len();
    tap(&mut h, "Places");
    tap(&mut h, SEGMENTS[2].0);
    set_number(&mut h, BUFFER, "0");
    assert_eq!(classes(&h, map, "Places")[0].buffer, 0.0);
    let tight = count(&mut h);
    set_number(&mut h, BUFFER, "10");
    assert_eq!(classes(&h, map, "Places")[0].buffer, 10.0);
    let loose = count(&mut h);
    assert!(loose < tight, "{loose} {tight}");

    // Each place has the same text.
    tap(&mut h, SEGMENTS[0].0);
    scroll_up_to(&mut h, TEXT);
    type_code(&mut h, "'Town'");
    assert_eq!(classes(&h, map, "Places")[0].text, "'Town'");
    tap(&mut h, SEGMENTS[2].0);
    set_number(&mut h, DUPLICATE_DISTANCE, "3000");
    assert_eq!(classes(&h, map, "Places")[0].duplicate_distance, 2000.0);
    let apart = count(&mut h);
    tap(&mut h, REMOVE_DUPLICATES);
    assert!(!classes(&h, map, "Places")[0].remove_duplicates);
    let all = count(&mut h);
    assert!(apart > 0 && apart < all, "{apart} {all}");
}

#[test]
fn the_conflicts_segment_shows_the_switches_and_no_weights() {
    let weights = [SYMBOL_WEIGHT, LINE_WEIGHT, FILL_WEIGHT, OUTLINE_WEIGHT];
    let check = |h: &mut Pad, what: &str| {
        for name in [HARD_BUFFER, BACKGROUND, NEVER_REMOVE] {
            scroll_to(h, name);
            assert!(control(h, name).is_some(), "{what}: {name}");
        }
        let names: Vec<String> = (h.state().pad.controls.iter())
            .map(|c| c.name.clone())
            .collect();
        for name in weights {
            let shown = names
                .iter()
                .any(|n| n == name || n.ends_with(&format!(" {name} value")));
            assert!(!shown, "{what}: {name} in {names:?}");
        }
    };
    let mut h = labels_pad(BOARDS[0]);
    tap(&mut h, "Places");
    tap(&mut h, SEGMENTS[2].0);
    check(&mut h, "point");
    tap(&mut h, "Back to Labels");
    tap(&mut h, "Rivers");
    tap(&mut h, SEGMENTS[2].0);
    check(&mut h, "line");

    let (mut h, _) = land_pad(BOARDS[0]);
    tap(&mut h, "Land");
    tap(&mut h, SEGMENTS[2].0);
    check(&mut h, "polygon");
}

#[test]
fn the_conflict_switches_change_the_map_class() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    h.state_mut().save_waiting().unwrap();
    let map = frame(&h, 0).map;
    let class = |h: &Pad| classes(h, map, "Places")[0].clone();
    show_tab(&mut h, FRAME_TABS[3]);
    tap(&mut h, "Places");
    tap(&mut h, SEGMENTS[2].0);
    let start = class(&h);
    assert!(start.buffer_hard && !start.background && !start.never_remove);

    for name in [HARD_BUFFER, BACKGROUND, NEVER_REMOVE] {
        scroll_to(&mut h, name);
        tap(&mut h, name);
    }
    let c = class(&h);
    assert!(!c.buffer_hard && c.background && c.never_remove);
    // Each switch is one undo step.
    tap(&mut h, "Undo");
    let c = class(&h);
    assert!(!c.buffer_hard && c.background && !c.never_remove);
}

#[test]
fn the_weights_of_a_layer_reach_the_labeler() {
    use vale_app::labels::{placement, weight};
    use vale_app::ui::pad::labels::weight_text;
    use vale_labeler::Weight;
    use vale_style::Weights;
    assert_eq!(weight(0.0), Weight::FREE);
    assert_eq!(weight(30.0), Weight::Cost(3.0));
    assert_eq!(weight(99.0), Weight::Cost(9.9));
    assert_eq!(weight(100.0), Weight::Forbidden);
    assert_eq!(
        (weight_text(0.0), weight_text(42.0), weight_text(100.0)),
        ("Free".into(), "42".into(), "Forbidden".into())
    );

    let mut w = Weights::default();
    let line = vale_style::LabelClass::new("R", GeometryKind::Line, 0).unwrap();
    let Placement::Line(p) = placement(&line, GeometryKind::Line, &w) else {
        panic!("not a line placement");
    };
    assert_eq!(p.weight, Weight::Cost(3.0));
    w.line = 100.0;
    let Placement::Line(p) = placement(&line, GeometryKind::Line, &w) else {
        panic!("not a line placement");
    };
    assert_eq!(p.weight, Weight::Forbidden);

    let point = vale_style::LabelClass::new("P", GeometryKind::Point, 0).unwrap();
    let Placement::Point(p) = placement(&point, GeometryKind::Point, &w) else {
        panic!("not a point placement");
    };
    assert_eq!(p.weight, Weight::Forbidden);

    let area = vale_style::LabelClass::new("L", GeometryKind::Polygon, 0).unwrap();
    let Placement::Polygon(p) = placement(&area, GeometryKind::Polygon, &w) else {
        panic!("not a polygon placement");
    };
    assert_eq!(
        (p.inside_weight, p.outline_weight),
        (Weight::FREE, Weight::FREE)
    );
    (w.fill, w.outline) = (100.0, 55.0);
    let Placement::Polygon(p) = placement(&area, GeometryKind::Polygon, &w) else {
        panic!("not a polygon placement");
    };
    assert_eq!(p.inside_weight, Weight::Forbidden);
    assert_eq!(p.outline_weight, Weight::Cost(5.5));
}

/// The names of the weight sliders of the Weights page that show.
fn weight_sliders(h: &Pad) -> Vec<String> {
    let all = [SYMBOL_WEIGHT, LINE_WEIGHT, FILL_WEIGHT, OUTLINE_WEIGHT];
    (h.state().pad.controls.iter())
        .map(|c| c.name.clone())
        .filter(|n| all.iter().any(|w| n.ends_with(&format!(" {w}"))))
        .collect()
}

#[test]
fn the_weights_row_opens_the_weights_page() {
    let mut h = labels_pad(BOARDS[0]);
    let id = frame(&h, 0).id;
    assert!(control(&h, WEIGHTS).is_some());
    // The row is above the list of classes.
    assert!(control(&h, WEIGHTS).unwrap().top() < control(&h, "Places").unwrap().top());
    tap(&mut h, WEIGHTS);
    assert_eq!(h.state().atlas.open_weights(), Some(id));
    assert!(control(&h, "Places").is_none());
    assert!(!weight_sliders(&h).is_empty());
    tap(&mut h, "Back to Labels");
    assert_eq!(h.state().atlas.open_weights(), None);
    assert!(control(&h, "Places").is_some());
}

#[test]
fn the_weights_page_shows_the_sliders_of_each_feature_type() {
    let mut h = labels_pad(BOARDS[0]);
    tap(&mut h, WEIGHTS);
    // The top layer comes first.
    let top = |h: &Pad, layer: &str, name: &str| {
        control(h, &value_of(&weight_name(layer, name))).map(|r| r.top())
    };
    let (places, rivers, land) = (
        top(&h, "Places", SYMBOL_WEIGHT).unwrap(),
        top(&h, "Rivers", LINE_WEIGHT).unwrap(),
        top(&h, "Land", FILL_WEIGHT).unwrap(),
    );
    assert!(places < rivers && rivers < land, "{places} {rivers} {land}");
    for (layer, names) in [
        ("Places", &[SYMBOL_WEIGHT][..]),
        ("Rivers", &[LINE_WEIGHT][..]),
        ("Land", &[FILL_WEIGHT, OUTLINE_WEIGHT][..]),
    ] {
        let all = [SYMBOL_WEIGHT, LINE_WEIGHT, FILL_WEIGHT, OUTLINE_WEIGHT];
        for name in all {
            let slider = weight_name(layer, name);
            if names.contains(&name) {
                scroll_to(&mut h, &value_of(&slider));
                assert!(control(&h, &value_of(&slider)).is_some(), "{slider}");
            } else {
                assert!(control(&h, &value_of(&slider)).is_none(), "{slider}");
            }
        }
    }

    // A map with no vector layers shows a hint.
    let mut s = state();
    let vector: Vec<LayerId> = (s.doc.project.layers().iter())
        .filter(|l| l.geometry().is_some())
        .map(|l| l.id)
        .collect();
    for id in vector {
        s.doc.remove_layer(id);
    }
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    show_tab(&mut h, FRAME_TABS[3]);
    tap(&mut h, WEIGHTS);
    assert!(weight_sliders(&h).is_empty());
    assert!(h.query_by_label(NO_VECTOR_LAYERS).is_some());
}

#[test]
fn the_controls_of_the_weights_page_work_with_a_finger() {
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = labels_pad(size);
        check_controls(&h, &format!("{what}: labels tab"));
        tap(&mut h, WEIGHTS);
        check_controls(&h, &format!("{what}: weights page"));
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-atlas-label-weights");
        }
        let land = weight_name("Land", OUTLINE_WEIGHT);
        scroll_to(&mut h, &value_of(&land));
        check_controls(&h, &format!("{what}: weights page, scrolled"));
    }
}

#[test]
fn a_weight_edit_changes_the_map_and_is_one_undo_step() {
    use vale_labeler::Weight;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    h.state_mut().save_waiting().unwrap();
    let map = frame(&h, 0).map;
    let (places, rivers) = (layer_id(&h, "Places"), layer_id(&h, "Rivers"));
    show_tab(&mut h, FRAME_TABS[3]);
    tap(&mut h, WEIGHTS);
    assert_eq!(h.state().doc.weights(map, places).point, 100.0);
    let point = |h: &Pad| match labeler_placement(h, map, "Places", GeometryKind::Point) {
        Placement::Point(p) => p.weight,
        _ => panic!("not a point placement"),
    };
    assert_eq!(point(&h), Weight::Forbidden);

    set_number(&mut h, &weight_name("Places", SYMBOL_WEIGHT), "40");
    assert_eq!(h.state().doc.weights(map, places).point, 40.0);
    assert_eq!(point(&h), Weight::Cost(4.0));
    // The app saves the edit a short time later.
    let now = Instant::now();
    h.state_mut().save_tick(false, now);
    h.state_mut()
        .save_tick(false, now + std::time::Duration::from_secs(5));
    set_number(&mut h, &weight_name("Rivers", LINE_WEIGHT), "0");
    assert_eq!(h.state().doc.weights(map, rivers).line, 0.0);

    // Each edit is one undo step.
    tap(&mut h, "Undo");
    assert_eq!(h.state().doc.weights(map, rivers).line, 30.0);
    assert_eq!(h.state().doc.weights(map, places).point, 40.0);
    tap(&mut h, "Undo");
    assert_eq!(h.state().doc.weights(map, places).point, 100.0);
}

#[test]
fn the_weights_row_shows_edited_for_a_linked_map_with_changed_weights() {
    use vale_app::ui::pad::labels::weights_value;
    let mut h = labels_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    assert_eq!(weights_value(h.state(), map), "");
    let style = h.state_mut().save_as_map_style(map).unwrap();
    h.state_mut().set_map_style_link(map, Some(style));
    h.run_steps(2);
    assert_eq!(weights_value(h.state(), map), "");
    tap(&mut h, WEIGHTS);
    set_number(&mut h, &weight_name("Rivers", LINE_WEIGHT), "80");
    assert_eq!(weights_value(h.state(), map), EDITED);
    tap(&mut h, "Back to Labels");
    assert!(control(&h, WEIGHTS).is_some());
    assert!(
        h.state()
            .doc
            .local_changes(map)
            .contains(&layer_id(&h, "Rivers"))
    );

    // An unlinked map has no mark.
    h.state_mut().set_map_style_link(map, None);
    h.run_steps(2);
    assert_eq!(weights_value(h.state(), map), "");
}

#[test]
fn a_class_row_shows_edited_for_a_linked_map_with_a_changed_class() {
    use vale_app::ui::pad::labels::class_note;
    let mut h = labels_pad(BOARDS[0]);
    let map = frame(&h, 0).map;
    let places = layer_id(&h, "Places");
    let rivers = layer_id(&h, "Rivers");
    let note = |h: &Pad, layer| {
        let of = if layer == places { "Places" } else { "Rivers" };
        class_note(h.state(), map, layer, 0, &classes(h, map, of)[0].name)
    };
    assert!(!note(&h, places).contains(EDITED));
    let style = h.state_mut().save_as_map_style(map).unwrap();
    h.state_mut().set_map_style_link(map, Some(style));
    h.run_steps(2);
    assert!(!note(&h, places).contains(EDITED));
    h.state_mut()
        .label_class_step(map, places, 0, |c| c.buffer += 1.0);
    h.run_steps(2);
    assert!(note(&h, places).contains(EDITED));
    assert!(!note(&h, rivers).contains(EDITED));

    // The map style takes the change, and the mark goes away.
    h.state_mut().update_map_style(map);
    h.run_steps(2);
    assert!(!note(&h, places).contains(EDITED));
}

#[test]
fn each_change_of_a_placement_option_is_one_undo_step() {
    use vale_style::LabelPosition;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    h.state_mut().save_waiting().unwrap();
    let map = frame(&h, 0).map;
    let class = |h: &Pad, layer: &str| classes(h, map, layer)[0].clone();
    show_tab(&mut h, FRAME_TABS[3]);
    tap(&mut h, "Places");
    tap(&mut h, SEGMENTS[1].0);
    let start = class(&h, "Places");

    // One step of the offset.
    step(&mut h, OFFSET, true);
    let offset = class(&h, "Places").offset;
    assert_ne!(offset, start.offset);

    tap(&mut h, POSITIONS);
    tap(&mut h, "Top left");
    let to = below(&h, "Top right", -10.0);
    hold_drag(&mut h, "Bottom", to);
    assert_eq!(
        class(&h, "Places").positions[0].position,
        LabelPosition::Bottom
    );
    tap(&mut h, "Back to Places");
    tap(&mut h, SEGMENTS[2].0);
    tap(&mut h, REMOVE_DUPLICATES);
    assert!(!class(&h, "Places").remove_duplicates);

    tap(&mut h, "Undo");
    let c = class(&h, "Places");
    assert!(c.remove_duplicates);
    assert_eq!(c.positions[0].position, LabelPosition::Bottom);
    tap(&mut h, "Undo");
    let c = class(&h, "Places");
    assert_eq!(c.positions[0].position, LabelPosition::TopRight);
    assert!(!c.positions[1].on);
    tap(&mut h, "Undo");
    let c = class(&h, "Places");
    assert!(c.positions.iter().all(|r| r.on));
    assert_eq!(c.offset, offset);
    tap(&mut h, "Undo");
    assert_eq!(class(&h, "Places"), start);

    // The repeat switch of a line class.
    tap(&mut h, "Back to Labels");
    tap(&mut h, "Rivers");
    tap(&mut h, SEGMENTS[1].0);
    scroll_to(&mut h, REPEAT);
    tap(&mut h, REPEAT);
    assert!(!class(&h, "Rivers").repeat);
    tap(&mut h, "Undo");
    assert!(class(&h, "Rivers").repeat);

    // A switch and a choice of the line options.
    let start = class(&h, "Rivers");
    scroll_to(&mut h, FOLLOW_DIRECTION);
    tap(&mut h, FOLLOW_DIRECTION);
    assert!(class(&h, "Rivers").follow_direction);
    scroll_up_to(&mut h, ORIENTATION);
    tap(&mut h, ORIENTATION);
    tap(&mut h, vale_style::LineOrientation::Straight.name());
    assert_eq!(
        class(&h, "Rivers").orientation,
        vale_style::LineOrientation::Straight
    );
    tap(&mut h, "Undo");
    let c = class(&h, "Rivers");
    assert_eq!(c.orientation, vale_style::LineOrientation::Curved);
    assert!(c.follow_direction);
    tap(&mut h, "Undo");
    assert_eq!(class(&h, "Rivers"), start);
}

/// The names of the rules of Places in a map, or in the globe style.
fn places_rule_names(h: &Pad, map: Option<MapId>) -> Vec<String> {
    let places = layer_id(h, "Places");
    let doc = &h.state().doc;
    let style = match map {
        Some(map) => doc.map_style(map, places).unwrap(),
        None => doc.layer_style(places).unwrap(),
    };
    style.style.rules.iter().map(|r| r.name.clone()).collect()
}

/// Classifies Places by its population in the panel of the selected frame,
/// with quantiles.
fn classify_places_in_frame(h: &mut Pad) {
    use vale_app::ui::pad::classify::{CLASSIFY, EXPRESSION, REPLACE_RULES};
    show_tab(h, FRAME_TABS[2]);
    scroll_to(h, "Open Places");
    tap(h, "Open Places");
    scroll_to(h, CLASSIFY);
    tap(h, CLASSIFY);
    assert_eq!(
        h.state().atlas.layer_page,
        Some(vale_app::ui::pad::Page::Classify)
    );
    check_controls(h, "classify in a frame");
    scroll_to(h, EXPRESSION);
    type_text(h, EXPRESSION, "pop_max");
    scroll_to(h, "Quantiles");
    tap(h, "Quantiles");
    scroll_to(h, REPLACE_RULES);
    tap(h, REPLACE_RULES);
    assert_eq!(h.state().atlas.layer_page, None);
}

#[test]
fn classify_in_a_frame_picks_a_ramp_with_a_finger() {
    use vale_app::ui::pad::Page;
    use vale_app::ui::pad::classify::CLASSIFY;
    use vale_app::ui::pad::raster::USE_RAMP;
    for size in [BOARDS[0], (393.0, 852.0)] {
        let what = format!("{size:?}");
        let mut h = inset_pad(size);
        show_tab(&mut h, FRAME_TABS[2]);
        scroll_to(&mut h, "Open Places");
        tap(&mut h, "Open Places");
        scroll_to(&mut h, CLASSIFY);
        tap(&mut h, CLASSIFY);
        scroll_to(&mut h, "Bold");
        tap(&mut h, "Bold");
        assert_eq!(h.state().atlas.layer_page, Some(Page::Ramps), "{what}");
        scroll_to(&mut h, "Viridis");
        tap(&mut h, "Viridis");
        assert!(control(&h, USE_RAMP).is_some(), "{what}");
        check_controls(&h, &what);
        tap(&mut h, USE_RAMP);
        assert_eq!(h.state().atlas.layer_page, Some(Page::Classify), "{what}");
        assert!(control(&h, "Viridis").is_some(), "{what}");
        assert!(control(&h, "Bold").is_none(), "{what}");
    }
}

#[test]
fn classify_in_a_frame_changes_only_that_map() {
    let mut h = inset_pad(BOARDS[0]);
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
    let globe = places_rule_names(&h, None);
    classify_places_in_frame(&mut h);
    let made = places_rule_names(&h, Some(inset));
    assert!((2..=5).contains(&made.len()), "{made:?}");
    assert_ne!(made, globe);
    assert_eq!(places_rule_names(&h, None), globe);
    assert_eq!(places_rule_names(&h, Some(main)), globe);

    // In a linked map, the change is a local change of the map. Update map
    // style moves it into each map of the map style.
    let mut h = inset_pad(BOARDS[0]);
    add_frame(&mut h);
    let maps = [0, 1, 2].map(|i| frame(&h, i).map);
    let style = h.state_mut().save_as_map_style(maps[1]).unwrap();
    h.state_mut().set_map_style_link(maps[2], Some(style));
    h.state_mut().atlas.selection = AtlasSelection::Frame(frame(&h, 1).id);
    h.run_steps(2);
    classify_places_in_frame(&mut h);
    let made = places_rule_names(&h, Some(maps[1]));
    assert_ne!(made, globe);
    assert_eq!(places_rule_names(&h, Some(maps[2])), globe);
    h.state_mut().update_map_style(maps[1]);
    assert_eq!(places_rule_names(&h, Some(maps[2])), made);
    assert_eq!(places_rule_names(&h, Some(maps[0])), globe);
    assert_eq!(places_rule_names(&h, None), globe);
}

#[test]
fn the_mask_switch_of_a_class_shows_the_width_and_the_masked_layers() {
    use vale_app::ui::pad::labels::{MASK_LAYERS, MASK_WIDTH, MASKED_LAYERS};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    h.state_mut().save_waiting().unwrap();
    let map = frame(&h, 0).map;
    let class = |h: &Pad| classes(h, map, "Places")[0].clone();
    let id = |h: &Pad, name: &str| {
        (h.state().doc.project.layers().iter())
            .find(|l| l.name == name)
            .unwrap()
            .id
    };
    let (rivers, places) = (id(&h, "Rivers"), id(&h, "Places"));
    show_tab(&mut h, FRAME_TABS[3]);
    tap(&mut h, "Places");
    tap(&mut h, SEGMENTS[2].0);
    scroll_to(&mut h, MASK_LAYERS);
    assert!(control(&h, &value_of(MASK_WIDTH)).is_none());
    assert!(control(&h, MASKED_LAYERS).is_none());
    tap(&mut h, MASK_LAYERS);
    assert!(class(&h).mask);
    scroll_to(&mut h, MASKED_LAYERS);
    assert!(control(&h, &value_of(MASK_WIDTH)).is_some());
    set_number(&mut h, MASK_WIDTH, "3");
    assert_eq!(class(&h).mask_width, 3.0);

    // The page lists each vector layer, the layer of the class too.
    scroll_to(&mut h, MASKED_LAYERS);
    tap(&mut h, MASKED_LAYERS);
    for name in ["Land", "Rivers", "Places"] {
        assert!(control(&h, name).is_some(), "{name}");
    }
    tap(&mut h, "Rivers");
    tap(&mut h, "Places");
    assert_eq!(class(&h).masked_layers, vec![rivers, places]);
    // Each tap is one undo step.
    tap(&mut h, "Undo");
    assert_eq!(class(&h).masked_layers, vec![rivers]);
    tap(&mut h, "Rivers");
    assert!(class(&h).masked_layers.is_empty());
}
