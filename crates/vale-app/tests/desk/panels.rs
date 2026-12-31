//! The content of the docks: the layer list at the left, and at the right
//! the panel of the tool over Attributes.

use eframe::egui::{self, Rect};
use egui_kittest::kittest::Queryable;
use vale_app::globe::Tool;
use vale_app::globe::select::FeatureRef;
use vale_app::ui::desk::docks::{self, PanelId};
use vale_app::ui::desk::panels;
use vale_app::ui::pad::LayerRef;
use vale_app::ui::panels::ROCK_CHOICES;
use vale_store::LayerId;
use vale_terrain::Mode;

use crate::{Desk, WINDOW, desk, desk_with, painted_texts, state};

fn control(h: &Desk, name: &str) -> Option<Rect> {
    let controls = h.state().desk.panels.controls();
    controls.iter().find(|c| c.name == name).map(|c| c.rect)
}

fn layer(h: &Desk, name: &str) -> LayerId {
    let layers = h.state().doc.project.layers();
    layers.iter().find(|l| l.name == name).unwrap().id
}

/// Selects the first feature of the first vector layer with features.
fn select_feature(h: &mut Desk) {
    let state = h.state_mut();
    let layers = state.doc.project.layers();
    let l = layers.iter().find(|l| !l.features.is_empty()).unwrap();
    let found = FeatureRef {
        layer: l.id,
        uuid: l.features[0].uuid(),
    };
    state.select(Some(LayerRef::Vector(found.layer)));
    state.feature_selection = vec![found];
    h.run_steps(3);
}

#[test]
fn attributes_folds_for_a_brush_and_opens_on_a_selection() {
    let mut h = desk();
    h.state_mut().add_height();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(3);
    assert!(h.state().globe.brushing());
    assert!(h.state().desk.panels.folded);
    assert!(panels::attributes_folded(h.state()));
    let placed = &h.state().desk.docking.placed.stacks;
    let room = |i| {
        let found = placed
            .iter()
            .find(|p| p.0 == docks::Side::Right && p.1 == i);
        found.expect("a stack").2
    };
    assert_eq!(room(1).height(), docks::TAB_STRIP, "Attributes is its tabs");
    assert!(
        room(0).height() > 2.0 * room(1).height(),
        "the Tool panel gets the room"
    );

    h.state_mut().globe.tool = Tool::Select;
    select_feature(&mut h);
    assert!(!h.state().feature_selection.is_empty());
    assert!(!h.state().desk.panels.folded);
    let show = docks::show(h.state());
    let lower = &h.state().desk.docks.model.right[1];
    assert_eq!(lower.active(&show), Some(PanelId::Attributes));
}

#[test]
fn the_tool_panel_has_the_deposition_of_the_basin_and_erode_brushes() {
    let mut h = desk();
    h.state_mut().add_height();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(3);
    assert!(control(&h, "Brush deposition").is_none());
    for (mode, shown) in [
        (Mode::Basin, true),
        (Mode::Erode, true),
        (Mode::Uplift, false),
    ] {
        h.state_mut().globe.brush.mode = mode;
        h.run_steps(3);
        assert_eq!(control(&h, "Brush deposition").is_some(), shown, "{mode:?}");
    }
}

#[test]
fn the_tool_panel_has_the_rivers_of_the_erode_brush_with_particles() {
    let mut h = desk();
    h.state_mut().add_height();
    h.state_mut().globe.tool = Tool::Brush;
    h.state_mut().globe.brush.mode = Mode::Erode;
    for on in [false, true] {
        h.state_mut().globe.brush.erode_particles = on;
        h.run_steps(3);
        assert!(control(&h, "Brush particles").is_some());
        assert_eq!(control(&h, "Brush river size value").is_some(), on);
        assert_eq!(control(&h, "Brush bends value").is_some(), on);
        assert_eq!(control(&h, "Brush deposition").is_some(), !on);
    }
}

#[test]
fn the_tool_panel_has_the_rivers_of_the_tilt_brush_with_particles() {
    let mut h = desk();
    h.state_mut().add_height();
    h.state_mut().globe.tool = Tool::Brush;
    h.state_mut().globe.brush.mode = Mode::Tilt;
    for on in [false, true] {
        h.state_mut().globe.brush.tilt_particles = on;
        h.run_steps(3);
        assert!(control(&h, "Brush particles").is_some());
        assert_eq!(control(&h, "Brush river size value").is_some(), on);
        assert_eq!(control(&h, "Brush bends value").is_some(), on);
    }
}

#[test]
fn the_tool_panel_has_the_rivers_of_the_mountains_brush_with_particles() {
    let mut h = desk();
    h.state_mut().add_height();
    h.state_mut().globe.tool = Tool::Brush;
    h.state_mut().globe.brush.mode = Mode::Mountains;
    for on in [false, true] {
        h.state_mut().globe.brush.mountains_particles = on;
        h.run_steps(3);
        assert!(control(&h, "Brush particles").is_some());
        assert_eq!(control(&h, "Brush river size value").is_some(), on);
        assert_eq!(control(&h, "Brush bends value").is_some(), on);
    }
}

#[test]
fn the_tool_panel_of_the_basin_brush_has_the_settings_of_its_erosion() {
    let mut h = desk();
    h.state_mut().add_height();
    h.state_mut().globe.tool = Tool::Brush;
    h.state_mut().globe.brush.mode = Mode::Basin;
    for on in [false, true] {
        h.state_mut().globe.brush.basin_particles = on;
        h.run_steps(3);
        assert!(control(&h, "Brush particles").is_some());
        for row in ["Brush river size value", "Brush bends value"] {
            assert_eq!(control(&h, row).is_some(), on, "{row}");
        }
        for row in ["Brush deposition", "Brush erosion", "Brush branching"] {
            assert_eq!(control(&h, row).is_some(), !on, "{row}");
        }
    }
}

#[test]
fn the_tool_panel_of_the_uplift_and_range_brushes_has_the_particles_switch() {
    let mut h = desk();
    h.state_mut().add_height();
    h.state_mut().globe.tool = Tool::Brush;
    for mode in [Mode::Uplift, Mode::Range] {
        h.state_mut().globe.brush.mode = mode;
        for on in [false, true] {
            let brush = &mut h.state_mut().globe.brush;
            (brush.uplift_particles, brush.range_particles) = (on, on);
            h.run_steps(3);
            let uplift = mode == Mode::Uplift;
            for (row, shown) in [
                ("Brush particles", true),
                ("Brush erosion", true),
                ("Brush branching", uplift),
                ("Brush irregularity", uplift),
                ("Brush river size value", on),
                ("Brush bends value", on),
                ("Brush wind", !on),
                ("Brush rain shadow", !on),
            ] {
                assert_eq!(control(&h, row).is_some(), shown, "{mode:?} {on} {row}");
            }
        }
    }
}

#[test]
fn the_tool_panel_has_the_rock_choice_of_the_mountain_brushes_on_rock_layers() {
    let mut h = desk();
    let id = h.state_mut().add_height();
    h.state_mut().globe.tool = Tool::Brush;
    for (mode, rock, shown) in [
        (Mode::Uplift, false, false),
        (Mode::Uplift, true, true),
        (Mode::Range, true, true),
        (Mode::Erode, true, false),
    ] {
        let state = h.state_mut();
        assert!(state.set_rock_detail(id, rock.then_some(4)).is_ok());
        state.globe.brush.mode = mode;
        h.run_steps(3);
        for choice in ROCK_CHOICES {
            assert_eq!(control(&h, choice).is_some(), shown, "{mode:?} {choice}");
        }
        if shown {
            crate::screenshot::save(&mut h, &format!("desk-rock-choice-{mode:?}"));
        }
    }
}

fn click(h: &mut Desk, name: &str) {
    h.get_by_label(name).click();
    h.run_steps(3);
}

#[test]
fn the_tool_panel_has_the_rock_sets_of_the_folds_brush() {
    use vale_app::ui::pad::rock_set::{ADD_LAYER, NEW_SET};
    use vale_app::ui::panels::ROCK;
    let mut h = desk();
    h.state_mut().add_height();
    h.state_mut().globe.tool = Tool::Brush;
    h.state_mut().globe.brush.mode = Mode::Folds;
    h.run_steps(3);
    crate::screenshot::save(&mut h, "desk-folds-rock");
    click(&mut h, ROCK);
    click(&mut h, "Hard core");
    crate::screenshot::save(&mut h, "desk-rock-sets");
    click(&mut h, NEW_SET);
    click(&mut h, ADD_LAYER);
    crate::screenshot::save(&mut h, "desk-rock-set");
    assert_eq!(h.state().doc.project.rock_sets()[0].layers.len(), 3);
}

#[test]
fn the_tool_panel_has_the_branching_of_the_basin_brush() {
    let mut h = desk();
    h.state_mut().add_height();
    h.state_mut().globe.tool = Tool::Brush;
    h.state_mut().globe.brush.mode = Mode::Range;
    h.run_steps(3);
    assert!(control(&h, "Brush branching").is_none());
    h.state_mut().globe.brush.mode = Mode::Basin;
    h.run_steps(3);
    assert!(control(&h, "Brush branching").is_some());
}

#[test]
fn the_tool_panel_has_the_settings_of_the_tilt_brush() {
    use vale_app::ui::pad::TILT_DIRECTION;
    let mut h = desk();
    h.state_mut().add_height();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(3);
    assert!(control(&h, TILT_DIRECTION).is_none());
    h.state_mut().globe.brush.mode = Mode::Tilt;
    h.run_steps(3);
    for row in [
        "Brush size",
        "Brush strength",
        "Brush angle",
        TILT_DIRECTION,
        "Brush erosion",
    ] {
        assert!(control(&h, row).is_some(), "{row}");
    }
    for row in ["Brush hardness", "Brush flow"] {
        assert!(control(&h, row).is_none(), "{row}");
    }
}

#[test]
fn attributes_is_open_for_a_tool_that_is_not_a_brush() {
    let mut h = desk();
    h.state_mut().globe.tool = Tool::Select;
    h.run_steps(3);
    assert!(!h.state().desk.panels.folded);
    assert!(!panels::attributes_folded(h.state()));
}

#[test]
fn the_eye_shows_on_a_hidden_layer_the_active_layer_and_the_hovered_row() {
    let mut st = state();
    st.globe.tool = Tool::Select;
    let mut h = desk_with(st, WINDOW);
    let (land, rivers) = (layer(&h, "Land"), layer(&h, "Rivers"));
    h.state_mut().select(Some(LayerRef::Vector(land)));
    h.state_mut().set_layer_visible(rivers, false);
    h.run_steps(3);
    assert!(control(&h, "Hide Land").is_some(), "the active layer");
    assert!(control(&h, "Show Rivers").is_some(), "a hidden layer");
    assert!(control(&h, "Hide Places").is_none(), "another layer");

    let row = control(&h, "Open Places").expect("the open arrow of the row");
    h.input_mut()
        .events
        .push(egui::Event::PointerMoved(row.center()));
    h.run_steps(3);
    assert!(
        control(&h, "Hide Places").is_some(),
        "the row under the pointer"
    );
}

#[test]
fn the_layer_list_has_no_feature_counts_and_no_search_field() {
    let h = desk();
    assert!(h.query_by_label_contains("Search").is_none());
    let texts = painted_texts(&h);
    let names: Vec<_> = (h.state().doc.project.layers().iter())
        .map(|l| l.name.clone())
        .collect();
    for name in &names {
        assert!(texts.contains(name), "{name} in {texts:?}");
    }
    // A count would be a number beside a name.
    let left = h.state().desk.rects.unwrap().left_dock.unwrap();
    assert!(left.width() > 0.0);
    let counts = (h.state().doc.project.layers().iter())
        .map(|l| l.features.len().to_string())
        .filter(|n| n != "0");
    for count in counts {
        assert!(!texts.contains(&count), "the count {count} in {texts:?}");
    }
}

#[test]
fn the_table_opens_in_the_bottom_dock() {
    let mut h = desk();
    assert!(h.state().desk.rects.unwrap().bottom_dock.is_none());
    let land = layer(&h, "Land");
    vale_app::ui::desk::table_dock::open(h.state_mut(), land);
    h.run_steps(3);
    let rects = h.state().desk.rects.unwrap();
    let bottom = rects.bottom_dock.expect("the bottom dock");
    let (left, right) = (rects.left_dock.unwrap(), rects.right_dock.unwrap());
    assert!(bottom.left() >= left.right() && bottom.right() <= right.left());
    let table = h.state().table.as_ref().unwrap().rect.unwrap();
    assert_eq!(table, bottom);
    assert!(h.query_by_label("Filter").is_some());

    h.state_mut().table = None;
    h.run_steps(3);
    assert!(h.state().desk.rects.unwrap().bottom_dock.is_none());
}
