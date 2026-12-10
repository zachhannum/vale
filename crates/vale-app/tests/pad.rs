//! The iPad layout of the world workspace.

mod common;
mod images;
mod screenshot;

use eframe::egui::{self, Pos2, Rect, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use vale_app::document::Document;
use vale_app::globe::brush::{AreaPaint, BrushSettings};
use vale_app::globe::select::FeatureRef;
use vale_app::globe::view::GlobeView;
use vale_app::globe::{StackItem, Tool, WorldView};
use vale_app::headless;
use vale_app::pen::{PenEvent, PenPhase, PenQueue};
use vale_app::projects::Locations;
use vale_app::session::Session;
use vale_app::ui::collection_choice::CollectionChoice;
use vale_app::ui::export_form::{self, EXPORT, ExportForm};
use vale_app::ui::gradient::{band_row, widest_gap_value};
use vale_app::ui::pad::collection_choice;
use vale_app::ui::pad::eyedropper;
use vale_app::ui::pad::flyout::Flyout;
use vale_app::ui::pad::geometry::{BrushCard, TOOLS, WidthClass};
use vale_app::ui::pad::number::TRACK_INSET;
use vale_app::ui::pad::raster;
use vale_app::ui::pad::stops::{ADD_STOP, HISTOGRAM, cell_name, stop_name};
use vale_app::ui::pad::widgets::PANEL_ROW;
use vale_app::ui::pad::{
    ADD_LAYER, CLEAR_PATH, DESELECT, EXPORT_GEOTIFF, GRATICULE, IMPORT_HEIGHTMAP, ISLAND_FIDELITY,
    LAYER_NAME, LINE, LayerRef, MEASURE, MOUNTAINS_BASINS, MOUNTAINS_PLATEAU, MOUNTAINS_VALLEYS,
    MOUNTAINS_VARIANCE, ModeGroup, NEW_GEOJSON, NEW_HEIGHTMAP, NEW_IMAGE, NEW_RASTER, OPACITY,
    PANELS, POLYGON, PROJECTION, Page, Panel, RECENTER, RESET, SCULPT, SMOOTHING, SNAP,
    SNAP_DISTANCE, SNAPPING, TERRAIN, TERRAIN_BALANCE, TERRAIN_FIT, TERRAIN_FIT_SWITCH, TOOLBOX,
    VECTOR, VIEW, VIEWS, WORLD_PROPERTIES, WORLDS, WORLDS_ROW, brush_size_text,
    collection::collection_row, panels_menu, readout_line, readout_text, theme,
};
use vale_app::ui::raster_form::{self, PRESETS, RasterForm, face_size_name};
use vale_app::ui::select;
use vale_app::ui::table::SHOW_IN_TABLE;
use vale_app::ui::world_form::{CREATE, FormMode, NAME, NEW_WORLD, RADIUS_SLIDER, WorldForm};
use vale_app::ui::{Action, AppState, FontTarget, Layout, RampApply, Workspace, draw, panels};
use vale_app::world::{radius_fraction, three_significant};
use vale_store::{GeometryKind, Hillshade, LayerKind, RasterDisplay, RasterId, Units, World};
use vale_terrain::{Elevation, FarSide, Mode, Rain, TrenchMargin, TrenchSide};

type Pad = Harness<'static, AppState>;

/// The boards of the mockup: landscape, portrait, half split view, and
/// narrow split view.
const BOARDS: [(f32, f32); 4] = [
    (1194.0, 834.0),
    (834.0, 1194.0),
    (597.0, 834.0),
    (375.0, 834.0),
];
/// The bands that the system uses at the top and at the bottom.
const BANDS: (f32, f32) = (24.0, 20.0);
const WORLD_VIEWS: [WorldView; 2] = [WorldView::Globe, WorldView::Flat];

/// Shows each raster layer, and a globe with no layers, with this display.
fn show_as(state: &mut AppState, display: RasterDisplay) {
    state.globe.preview.display = display;
    let ids: Vec<RasterId> = state.doc.project.rasters().iter().map(|r| r.id).collect();
    for id in ids {
        state.set_raster_display(id, display);
    }
}

fn state() -> AppState {
    let mut state = AppState::new(Document::sample()).unwrap();
    state.headless = true;
    state.set_layout(Layout::Pad);
    state
}

/// The layout of a world with no raster layer.
fn empty_pad((width, height): (f32, f32)) -> Pad {
    let mut h = Harness::builder()
        .with_size(vec2(width, height))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state());
    h.run_steps(3);
    h
}

/// The layout of a world with a height layer that the pen paints.
fn pad(size: (f32, f32)) -> Pad {
    let mut h = empty_pad(size);
    h.state_mut().add_height();
    h.run_steps(2);
    h
}

/// The layout of a world with a painted height layer.
fn painted_pad(size: (f32, f32)) -> Pad {
    let mut h = pad(size);
    let globe = &mut h.state_mut().globe;
    globe.map.set(0, 0, 0, Elevation::default().level(100.0));
    assert!(h.state().has_raster());
    h.run_steps(2);
    h
}

fn control(h: &Pad, name: &str) -> Option<Rect> {
    let controls = &h.state().pad.controls;
    controls.iter().find(|c| c.name == name).map(|c| c.rect)
}

fn panel(h: &Pad, panel: Panel) -> Option<Rect> {
    let panels = &h.state().pad.panels;
    panels.iter().find(|(p, _)| *p == panel).map(|(_, r)| *r)
}

/// The place of the panel of the open sheet of a compact screen: the sheet
/// above the line of its footer.
fn sheet_panel(rects: &vale_app::ui::pad::geometry::Rects) -> Rect {
    let sheet = rects.sheet.expect("no sheet");
    // A sheet beside the rail has no footer, and its panel ends 8 points
    // above its bottom or above the bottom band.
    let band = rects.screen.bottom() - rects.bands.bottom;
    let end = match rects.footer {
        Some(footer) => footer.top() - 1.0,
        None if rects.rail => sheet.bottom().min(band) - 8.0,
        None => sheet.bottom(),
    };
    Rect::from_min_max(sheet.min, pos2(sheet.right(), end))
}

/// The first touch is also the pointer. A touch with a force is a pen.
fn touch(h: &mut Pad, phase: egui::TouchPhase, pos: Pos2, force: Option<f32>) {
    h.event(egui::Event::Touch {
        device_id: egui::TouchDeviceId(0),
        id: egui::TouchId(1),
        phase,
        pos,
        force,
    });
    h.event(egui::Event::PointerMoved(pos));
    if phase != egui::TouchPhase::Move {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: phase == egui::TouchPhase::Start,
            modifiers: egui::Modifiers::NONE,
        });
    }
    if phase == egui::TouchPhase::End {
        h.event(egui::Event::PointerGone);
    }
}

/// A touch that moves from one place to another. A force makes it a pen.
fn drag(h: &mut Pad, from: Pos2, to: Pos2, force: Option<f32>) {
    touch(h, egui::TouchPhase::Start, from, force);
    h.step();
    for i in 1..=6 {
        touch(
            h,
            egui::TouchPhase::Move,
            from.lerp(to, i as f32 / 6.0),
            force,
        );
        h.step();
    }
    touch(h, egui::TouchPhase::End, to, force);
    h.run_steps(3);
}

/// Pulls an open sheet of the row layout down to its title row, above the
/// tool strip.
fn lower_sheet(h: &mut Pad) {
    let rects = h.state().pad.rects.unwrap();
    if let Some(sheet) = rects.sheet.filter(|_| rects.row) {
        let bar = pos2(sheet.center().x, sheet.top() + 26.0);
        drag(h, bar, bar + vec2(0.0, sheet.height()), None);
        let rects = h.state().pad.rects.unwrap();
        assert_eq!(h.state().pad.sheet.offset, rects.sheet_travel);
        assert!(rects.tool_cells > 0);
    }
}

/// Puts an open sheet of the row layout at its full height, as a user
/// pulls it up to show more of its panel.
fn sheet_up(h: &mut Pad) {
    let rects = h.state().pad.rects.unwrap();
    if rects.sheet.is_some() && h.state().pad.sheet.offset > -rects.sheet_rise {
        h.state_mut().pad.sheet.offset = -rects.sheet_rise;
        // The sheet moves to its place on a spring.
        let mut last = None;
        for _ in 0..60 {
            h.step();
            let sheet = h.state().pad.rects.unwrap().sheet;
            if sheet == last {
                break;
            }
            last = sheet;
        }
        h.run_steps(2);
    }
}

/// Opens the Layers panel. A sheet goes up to its full height, so it shows
/// each row of the list.
fn open_layers(h: &mut Pad) {
    open_panel(h, "Layers");
    sheet_up(h);
}

/// Opens or closes the Toolbox panel.
fn toolbox(h: &mut Pad) {
    open_panel(h, "Toolbox");
}

/// Opens or closes a panel with its tile in the Panels menu.
fn open_panel(h: &mut Pad, name: &str) {
    tap(h, vale_app::ui::pad::PANELS);
    tap(h, name);
}

/// The strip sliders of the Raise mode.
const STRIP_SIZE: &str = "Strip size";
const STRIP_STRENGTH: &str = "Strip strength";

/// A tap of a finger on the middle of a control. If the control is below
/// an open sheet, the sheet goes up to its full height first.
fn tap(h: &mut Pad, name: &str) {
    if control(h, name).is_none() {
        sheet_up(h);
    }
    let rect = control(h, name).unwrap_or_else(|| panic!("no control `{name}`"));
    let pos = rect.center();
    touch(h, egui::TouchPhase::Start, pos, None);
    h.step();
    touch(h, egui::TouchPhase::End, pos, None);
    h.run_steps(3);
}

/// Types `text` in the value field of the slider or the stepper `name`
/// with its keypad, and closes the keypad.
#[allow(dead_code)]
fn type_value(h: &mut Pad, name: &str, text: &str) {
    let field = format!("{name} value");
    tap(h, &field);
    for c in text.chars() {
        tap(h, &format!("{field} {c}"));
    }
    tap(h, &format!("{field} Done"));
}

/// A tap on the plus button (`up`) or the minus button of the stepper
/// `name`. A `tap` lasts long enough for the button to repeat, and a
/// `quick_tap` does not.
#[allow(dead_code)]
fn step(h: &mut Pad, name: &str, up: bool) {
    let button = if up { "Increase" } else { "Decrease" };
    quick_tap(h, &format!("{button} {name}"));
}

/// The control `name`, or the value field of the stepper `name`.
fn row_of(h: &Pad, name: &str) -> Option<Rect> {
    control(h, name).or_else(|| control(h, &format!("{name} value")))
}

/// A drag on the slider `name`, along its track, that is longer than the
/// track. It moves the value to the highest end with `up`, or else to the
/// lowest end.
fn slide_to_end(h: &mut Pad, name: &str, up: bool) {
    let rect = control(h, name).unwrap_or_else(|| panic!("no control `{name}`"));
    let length = rect.width().max(rect.height()) + 40.0;
    let sign = if up { 1.0 } else { -1.0 };
    let along = if rect.height() > rect.width() {
        vec2(0.0, -sign * length)
    } else {
        vec2(sign * length, 0.0)
    };
    drag(h, rect.center(), rect.center() + along, None);
}

/// A tap of a finger on the middle of a control, with each half of the
/// touch in one frame. A `tap` lasts as long as a hold on the brush cell.
fn quick_tap(h: &mut Pad, name: &str) {
    quick_touch(h, name, None);
}

/// A `quick_tap` of the pen.
fn quick_pen_tap(h: &mut Pad, name: &str) {
    quick_touch(h, name, Some(0.5));
}

/// A `quick_tap`. A force makes it a pen.
fn quick_touch(h: &mut Pad, name: &str, force: Option<f32>) {
    if control(h, name).is_none() {
        sheet_up(h);
    }
    let pos = control(h, name)
        .unwrap_or_else(|| panic!("no control `{name}`"))
        .center();
    for pressed in [true, false] {
        let phase = if pressed {
            egui::TouchPhase::Start
        } else {
            egui::TouchPhase::End
        };
        let events = &mut h.input_mut().events;
        events.push(egui::Event::Touch {
            device_id: egui::TouchDeviceId(0),
            id: egui::TouchId(1),
            phase,
            pos,
            force,
        });
        events.push(egui::Event::PointerMoved(pos));
        events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        if !pressed {
            events.push(egui::Event::PointerGone);
        }
        h.step();
    }
    h.run_steps(3);
}

/// The group of the brush mode with this name.
fn group_of(name: &str) -> ModeGroup {
    let has = |group: &ModeGroup| group.modes().iter().any(|(mode, ..)| *mode == name);
    ModeGroup::ALL.into_iter().find(has).unwrap()
}

/// The names of all brush modes.
fn all_modes() -> impl Iterator<Item = &'static str> {
    ModeGroup::ALL
        .into_iter()
        .flat_map(|group| group.modes().iter().map(|(name, ..)| *name))
}

/// Opens the flyout of a group with taps on its cell.
fn open_group(h: &mut Pad, group: ModeGroup) {
    if h.state().pad.flyouts.open != Some(Flyout::Brush(group)) {
        let globe = &h.state().globe;
        if !globe.brushing() || ModeGroup::of(globe.brush.mode) != group {
            quick_tap(h, group.name());
        }
        quick_tap(h, group.name());
    }
    assert_eq!(h.state().pad.flyouts.open, Some(Flyout::Brush(group)));
}

/// Opens the flyout of the group of the brush mode.
fn open_modes(h: &mut Pad) {
    let group = ModeGroup::of(h.state().globe.brush.mode);
    open_group(h, group);
}

/// Chooses a brush mode in the flyout of its group. The flyout scrolls to
/// a row below its bottom.
fn choose_mode(h: &mut Pad, name: &str) {
    open_group(h, group_of(name));
    scroll_flyout_to(h, name);
    tap(h, name);
}

/// Scrolls the open flyout to its last rows if the row `name` is not
/// visible, and then to its first rows if it is still not visible.
fn scroll_flyout_to(h: &mut Pad, name: &str) {
    let menu = h.state().pad.flyouts.rect.unwrap();
    let from = menu.center();
    for by in [-menu.height(), 2.0 * menu.height()] {
        if control(h, name).is_some_and(|row| menu.contains_rect(row)) {
            return;
        }
        drag(h, from, from + vec2(0.0, by), None);
    }
}

/// The place of the draw cell: the third cell of the tool strip.
fn draw_cell(h: &Pad) -> Rect {
    let sculpt = control(h, SCULPT).unwrap();
    if h.state().pad.rects.unwrap().row {
        sculpt.translate(vec2(2.0 * sculpt.width(), 0.0))
    } else {
        sculpt.translate(vec2(0.0, 2.0 * sculpt.height()))
    }
}

/// The card with the controls of the tool: the row above the tool strip
/// in the row layout, and else the tool column.
fn context_card(h: &Pad) -> Rect {
    let rects = h.state().pad.rects.unwrap();
    rects.brush.unwrap_or(rects.tools)
}

/// The rectangles of all cards on the screen.
fn cards(h: &Pad) -> Vec<Rect> {
    let pad = &h.state().pad;
    let r = pad.rects.unwrap();
    let mut cards = vec![r.workspace, r.actions, r.tools];
    cards.extend(pad.view_rect);
    cards.extend(pad.view_menu_rect);
    cards.extend(pad.place_rect);
    cards.extend(pad.scale_rect);
    cards.extend(r.brush);
    cards.extend(pad.panels.iter().map(|(_, rect)| *rect));
    cards.extend(pad.menu_rect);
    cards.extend(pad.flyouts.rect);
    cards.extend(pad.add_rect);
    cards
}

#[test]
fn the_canvas_fills_the_screen_and_the_panels_float_over_it() {
    for size in BOARDS {
        let mut h = pad(size);
        let screen = Rect::from_min_size(Pos2::ZERO, size.into());
        assert_eq!(h.state().globe.rect, screen, "{size:?}");
        open_panel(&mut h, "Layers");
        if h.state().pad.rects.unwrap().class != WidthClass::Compact {
            tap(&mut h, "Brush settings");
        }
        assert!(!h.state().pad.panels.is_empty());
        // The dock floats over the canvas, so the globe stays in place.
        assert_eq!(h.state().globe.rect, screen, "{size:?}");
        for card in cards(&h) {
            assert!(screen.contains_rect(card), "{size:?}: {card:?}");
        }
    }
}

/// Makes sure that a finger can hit each control of the frame.
fn check_controls(h: &Pad, what: &str) {
    let rects = h.state().pad.rects.unwrap();
    let screen = rects.screen;
    let controls = &h.state().pad.controls;
    // A sheet at half or full height covers the rows of the tool strip.
    let least = if rects.row && rects.sheet.is_some() && rects.tool_cells == 0 {
        3
    } else {
        6
    };
    assert!(
        controls.len() >= least,
        "{what}: {} controls",
        controls.len()
    );
    let in_menu = h.state().pad.menu_rect.is_some();
    let in_modes = h.state().pad.flyouts.rect.is_some();
    let in_add = h.state().pad.add_rect.is_some();
    let in_collections = h.state().pad.collections_rect.is_some();
    let in_panels = h.state().pad.panels_menu_rect.is_some();
    let in_list = h.state().pad.projections_rect.is_some();
    let in_view = h.state().pad.view_menu_rect.is_some();
    let in_pane_menu = h.state().pad.dock_ui.menu.is_some();
    let in_stop = h.state().pad.style.card.is_some() || h.state().pad.style.reset_card.is_some();
    let in_edit = controls
        .iter()
        .any(|c| c.name == vale_app::ui::pad::widgets::COPY);
    // The rows of the open menu of the values of a field.
    let choice_rows: Vec<String> = (h.state().selection_form.as_ref())
        .and_then(|form| {
            let open = form.open.as_ref()?;
            let i = form.fields.iter().position(|f| &f.name == open)?;
            let rows = form.choices[i].iter();
            Some(
                rows.map(|c| vale_app::ui::pad::widgets::choice_row_name(open, c))
                    .collect(),
            )
        })
        .unwrap_or_default();
    let popup = !choice_rows.is_empty()
        || in_edit
        || in_menu
        || in_modes
        || in_add
        || in_collections
        || in_panels
        || in_list
        || in_view
        || in_pane_menu
        || in_stop;
    for (i, a) in controls.iter().enumerate() {
        let (name, rect) = (&a.name, a.rect);
        assert!(
            rect.width() >= 44.0 && rect.height() >= 44.0,
            "{what}: {name} is {rect:?}"
        );
        assert!(rect.top() >= BANDS.0, "{what}: {name} is in the top band");
        assert!(
            rect.bottom() <= screen.bottom() - BANDS.1,
            "{what}: {name} is in the bottom band"
        );
        assert!(
            rect.left() >= 0.0 && rect.right() <= screen.right(),
            "{what}: {name}"
        );
        for b in &controls[i + 1..] {
            assert_ne!(a.name, b.name, "{what}");
            // The open menu, the open list of projections, the open view
            // options, the open flyout of the brush modes, and the open menu
            // of the new layers cover the cards below them.
            let row = |c: &vale_app::ui::pad::widgets::Control| {
                let name = c.name.as_str();
                let kind = vale_sphere::ProjectionKind::ALL
                    .iter()
                    .any(|k| k.name() == name);
                let menu = ["World", "Atlas", WORLDS_ROW].contains(&name);
                let modes = in_modes
                    && (all_modes().any(|mode| mode == name)
                        || vale_app::ui::pad::POLYGON_MODES.iter().any(|m| m.0 == name)
                        || vale_app::ui::pad::AREA_PAINTS.iter().any(|m| m.0 == name)
                        || vale_app::ui::pad::VECTOR_TOOLS
                            .iter()
                            .any(|t| t.name == name));
                let rows = [
                    NEW_RASTER,
                    NEW_IMAGE,
                    NEW_GEOJSON,
                    "Lines",
                    "Points",
                    "Polygons",
                    NEW_HEIGHTMAP,
                    collection_choice::COLLECTION,
                    collection_choice::NEW_COLLECTION_ROW,
                    collection_choice::NEW_COLLECTION_NAME,
                    vale_app::ui::pad::collection::SEARCH_COLLECTIONS,
                    "Back to Add layer",
                    "Close Collection",
                ];
                let picker_row = name.starts_with(&collection_choice::row_name(""));
                let add = in_add && (rows.contains(&name) || picker_row);
                let tiles = [
                    "Layers",
                    select::ATTRIBUTES,
                    "Toolbox",
                    "Brush",
                    panels_menu::CLOSE_ALL,
                    panels_menu::RESET_LAYOUT,
                    panels_menu::SNAP_TILE,
                ];
                let add = add || in_panels && tiles.contains(&name);
                let pane_menu = in_pane_menu
                    && (name.starts_with("Close ")
                        || name == vale_app::ui::pad::dock_ui::MOVE_TO_NEW_PANE
                        || name == vale_app::ui::pad::dock_ui::COLLAPSE_PANE
                        || name == vale_app::ui::pad::dock_ui::EXPAND_PANE);
                let add = add || pane_menu;
                let view = in_view && view_rows().contains(&name);
                let add = add || view;
                let add = add || in_collections && in_collection_menu(h, name);
                use vale_app::ui::pad::raster::{FILL_COLOR, LINE_COLOR};
                let color = name.starts_with(FILL_COLOR) || name.starts_with(LINE_COLOR);
                let stop = in_stop && (color || raster_stop(name));
                menu || kind || modes || add || stop || (in_menu && name == "Projection")
            };
            // The edit menu and the menu of the values of a field cover the
            // controls below them.
            let edit = |c: &vale_app::ui::pad::widgets::Control| {
                use vale_app::ui::pad::widgets::{COPY, CUT, PASTE};
                c.name == CUT || c.name == COPY || c.name == PASTE
            };
            // The value field of a vertical slider is at the top of the
            // slider, and it takes the touches there.
            let field = |a: &str, b: &str| b.strip_suffix(" value") == Some(a);
            let own = field(&a.name, &b.name) || field(&b.name, &a.name);
            let choice = |c: &vale_app::ui::pad::widgets::Control| choice_rows.contains(&c.name);
            let covered =
                own || popup && (row(a) != row(b) || edit(a) != edit(b) || choice(a) != choice(b));
            // The width handle is on the edge of the dock, over the left
            // ends of the rows of the panes, and it takes only a drag.
            let handle = |c: &vale_app::ui::pad::widgets::Control| {
                c.name == vale_app::ui::pad::dock_ui::DOCK_WIDTH
            };
            let covered = covered || handle(a) || handle(b);
            // The row of a condition or of a group is under its controls,
            // and it takes the touches between them.
            let condition = |c: &vale_app::ui::pad::widgets::Control| {
                c.name.starts_with("Condition ") || c.name.starts_with("Group ")
            };
            let covered = covered || condition(a) || condition(b);
            // The row of a band on the page of the color stops is under the
            // values of the stops at its edges and under its button.
            let numbered = |c: &vale_app::ui::pad::widgets::Control, prefix: &str| {
                (c.name.strip_prefix(prefix)).is_some_and(|n| n.parse::<usize>().is_ok())
            };
            let over = |c: &vale_app::ui::pad::widgets::Control| {
                numbered(c, "Stop ") || c.name == vale_app::ui::pad::stops::ADD_STOP
            };
            let band = |c: &vale_app::ui::pad::widgets::Control| numbered(c, "Band ");
            // The color cell of a row is over the row.
            let cell = |c: &vale_app::ui::pad::widgets::Control| {
                (c.name.strip_suffix(" color")).is_some_and(|n| {
                    (n.strip_prefix("Band ")).is_some_and(|n| n.parse::<usize>().is_ok())
                })
            };
            let over = |c: &vale_app::ui::pad::widgets::Control| over(c) || cell(c);
            let covered = covered || (band(a) && over(b)) || (over(a) && band(b));
            let free = !a.rect.shrink(0.5).intersects(b.rect.shrink(0.5));
            assert!(free || covered, "{what}: {name} and {} overlap", b.name);
        }
    }
}

/// True for a control of the open collection menu.
fn in_collection_menu(h: &Pad, name: &str) -> bool {
    use vale_app::ui::pad::collection::{
        COLLECTION_NAME, COLLECTIONS_SIDE, MAPS_SIDE, NEW_COLLECTION,
    };
    use vale_app::ui::pad::widgets::RENAME;
    let collections = h.state().doc.project.collections().iter();
    let names: Vec<String> = collections
        .flat_map(|c| {
            [
                collection_row(&c.name),
                format!("{RENAME} {}", c.name),
                format!("Delete {}", c.name),
            ]
        })
        .collect();
    let manage = vale_app::ui::pad::manage::MANAGE_COLLECTIONS;
    [
        COLLECTIONS_SIDE,
        MAPS_SIDE,
        NEW_COLLECTION,
        COLLECTION_NAME,
        manage,
    ]
    .contains(&name)
        || names.iter().any(|n| n == name)
        || (h.state().doc.project.atlas.maps.iter())
            .any(|m| vale_app::ui::pad::collection::map_row(&m.name) == name)
}

/// The controls of the View popover.
fn view_rows() -> [&'static str; 6] {
    [VIEWS[0], VIEWS[1], GRATICULE, PROJECTION, RECENTER, RESET]
}

/// Opens the View popover of the readout and taps the control `name` in it.
fn tap_in_view(h: &mut Pad, name: &str) {
    if !h.state().pad.view_menu {
        tap(h, VIEW);
    }
    tap(h, name);
}

/// A control of the card of the selected stop.
fn raster_stop(name: &str) -> bool {
    use vale_app::ui::pad::raster;
    [
        raster::BAND_NAME,
        raster::STOP_VALUE,
        raster::FILL_COLOR,
        raster::LINE_COLOR,
        raster::LINE,
        raster::LINE_WEIGHT,
        raster::LINE_SOURCE,
        raster::FROM_FILL,
        raster::CUSTOM,
        raster::DARKEN,
        raster::REMOVE_STOP,
        raster::RESET,
    ]
    .contains(&name)
}

#[test]
fn each_control_is_large_and_is_outside_the_system_bands() {
    for size in BOARDS {
        let mut h = painted_pad(size);
        check_controls(&h, &format!("{size:?}"));
        for name in [
            "Layers",
            "Open Height",
            select::ATTRIBUTES,
            "Brush settings",
        ] {
            let tile = name == "Layers" || name == select::ATTRIBUTES;
            // The Brush button shows below an open sheet.
            if name == "Brush settings" {
                assert!(control(&h, name).is_some(), "{size:?}");
            }
            if tile {
                open_panel(&mut h, name);
            } else {
                tap(&mut h, name);
            }
            check_controls(&h, &format!("{size:?} after {name}"));
        }
        lower_sheet(&mut h);
        check_controls(&h, &format!("{size:?} with the sheet at its title row"));
        for group in ModeGroup::ALL {
            open_group(&mut h, group);
            let modes = h.state().pad.flyouts.rect.unwrap();
            let screen = h.state().pad.rects.unwrap().screen;
            assert!(screen.contains_rect(modes), "{size:?}: {modes:?}");
            // A list that is taller than the room scrolls to the rows past
            // its bottom.
            let shown =
                |h: &Pad, name: &str| control(h, name).is_some_and(|r| modes.contains_rect(r));
            let names = group.modes().iter().map(|(name, ..)| *name);
            let hidden: Vec<&str> = names.filter(|name| !shown(&h, name)).collect();
            if !hidden.is_empty() {
                let from = modes.center();
                drag(&mut h, from, from - vec2(0.0, modes.height()), None);
            }
            for name in hidden {
                assert!(shown(&h, name), "{size:?}: {name}");
            }
            let what = format!("{size:?} with the {} modes", group.name());
            check_controls(&h, &what);
            quick_tap(&mut h, group.name());
            assert_eq!(h.state().pad.flyouts.open, None, "{size:?}");
        }
        if control(&h, "Workspace").is_some() {
            tap(&mut h, "Workspace");
            assert!(h.state().pad.menu);
            check_controls(&h, &format!("{size:?} with the menu"));
            h.state_mut().pad.menu = false;
        }
        tap(&mut h, PANELS);
        assert!(h.state().pad.panels_menu, "{size:?}");
        check_controls(&h, &format!("{size:?} with the Panels menu"));
        h.state_mut().pad.panels_menu = false;

        // The list of the layers, the menu of the new layers, and the panel
        // of a vector layer.
        let pad = &mut h.state_mut().pad;
        pad.close(Panel::Brush);
        pad.layer = None;
        pad.open(Panel::Layers);
        h.run_steps(2);
        sheet_up(&mut h);
        for name in [
            "Layer Height",
            "Layer Land",
            "Hide Rivers",
            "Open Places",
            ADD_LAYER,
        ] {
            assert!(control(&h, name).is_some(), "{size:?}: {name}");
        }
        check_controls(&h, &format!("{size:?} with the layer list"));
        tap(&mut h, ADD_LAYER);
        let menu = h.state().pad.add_rect.unwrap();
        for name in ["Lines", "Points", "Polygons"] {
            let row = control(&h, name).unwrap();
            assert!(menu.contains_rect(row), "{size:?}: {name}");
        }
        check_controls(&h, &format!("{size:?} with the menu of the new layers"));
        tap(&mut h, "Lines");
        for name in [LAYER_NAME, "Back to Layers"] {
            assert!(control(&h, name).is_some(), "{size:?}: {name}");
        }
        check_controls(&h, &format!("{size:?} with the panel of a layer"));
    }
}

#[test]
fn panel_text_follows_the_text_size_of_the_system() {
    use vale_app::text_size::TextSize;
    use vale_app::ui::pad::theme;
    for size in BOARDS {
        let mut h = painted_pad(size);
        assert_eq!(theme::body().size, 15.0);
        h.state_mut().text_size = TextSize::Accessibility5;
        let pad = &mut h.state_mut().pad;
        pad.close(Panel::Brush);
        pad.open(Panel::Layers);
        h.run_steps(2);
        assert_eq!(theme::body().size, 24.5, "{size:?}");
        for name in ["Layer Land", "Hide Rivers", "Open Places", ADD_LAYER] {
            assert!(control(&h, name).is_some(), "{size:?}: {name}");
        }
        check_controls(&h, &format!("{size:?} with the largest text"));
    }
}

/// The name of a raster layer, from its layer record.
fn raster_name(h: &Pad, id: vale_store::RasterId) -> String {
    let layer = h.state().doc.project.raster_layer(id);
    layer.unwrap().name.clone()
}

/// The vector layer with a name.
fn vector(h: &Pad, name: &str) -> vale_store::LayerId {
    let layers = h.state().doc.project.layers();
    let layer = layers.iter().find(|l| l.name == name);
    layer.unwrap_or_else(|| panic!("no layer {name}")).id
}

/// The raster layers that the globe draws, from the bottom.
fn drawn(h: &Pad) -> Vec<vale_store::RasterId> {
    let stack = h.state().globe.stack().unwrap_or_default();
    let ids = stack.iter().filter_map(|item| match item {
        StackItem::Raster { id, .. } => Some(*id),
        StackItem::Vector(_) | StackItem::Image { .. } => None,
    });
    ids.collect()
}

/// The raster layer of the readout.
fn shown(h: &Pad) -> Option<vale_store::RasterId> {
    h.state().shown_raster().map(|raster| raster.id)
}

#[test]
fn the_layers_panel_adds_selects_and_hides_raster_layers() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = empty_pad(size);
        h.state_mut().form_face_size = Some(64);
        // With no raster layer, the brush cells are off and the tool is Move.
        for name in [SCULPT, TERRAIN, VECTOR] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        assert!(control(&h, "Pan").is_some(), "{what}");
        open_panel(&mut h, "Layers");
        assert!(control(&h, "Layer Height").is_none(), "{what}");
        assert!(control(&h, IMPORT_HEIGHTMAP).is_none(), "{what}");

        // The last row of the section "New" opens the form of a raster
        // layer. The form adds a layer, selects it, and opens its panel.
        tap(&mut h, ADD_LAYER);
        let (raster, polygons) = (control(&h, NEW_RASTER), control(&h, "Polygons"));
        assert!(polygons.unwrap().bottom() <= raster.unwrap().top() + 0.5);
        check_controls(&h, &format!("{what} with the menu of the new layers"));
        tap(&mut h, NEW_RASTER);
        assert!(!h.state().pad.add && h.state().raster_form.is_some());
        tap(&mut h, "Height");
        form_tap(&mut h, raster_form::ADD);
        let rasters = h.state().doc.project.rasters();
        assert_eq!(rasters.len(), 1, "{what}");
        let first = rasters[0].id;
        let record = &rasters[0];
        assert_eq!(record.unit, "m");
        assert_eq!((record.value_min, record.value_max), (-6000.0, 6000.0));
        assert_eq!((record.face_size, record.opacity), (64, 1.0));
        assert_eq!(raster_name(&h, first), "Height");
        assert_eq!(h.state().pad.layer, Some(LayerRef::Raster(first)));
        assert_eq!(h.state().selected_layer, Some(LayerRef::Raster(first)));
        assert_eq!(h.state().globe.raster(), Some(first));
        check_controls(&h, &format!("{what} with the panel of a raster layer"));
        tap(&mut h, "Back to Layers");
        tap(&mut h, ADD_LAYER);
        tap(&mut h, NEW_RASTER);
        form_tap(&mut h, raster_form::ADD);
        tap(&mut h, "Back to Layers");
        let second = h.state().doc.project.rasters()[1].id;
        assert_eq!(raster_name(&h, second), "Raster");
        assert_eq!(h.state().selected_layer, Some(LayerRef::Raster(second)));

        // The list has one row for each layer of each kind, in the draw
        // order. A new raster layer is above the top raster layer.
        assert_eq!(
            layer_names(&h),
            ["Height", "Raster", "Land", "Rivers", "Places"],
            "{what}"
        );
        // A sheet at its full height shows each row.
        sheet_up(&mut h);
        check_controls(&h, &format!("{what} with two raster layers"));
        let top = |name: &str| control(&h, name).unwrap().top();
        let names = layer_names(&h);
        let rows: Vec<f32> = names.iter().map(|n| top(&format!("Layer {n}"))).collect();
        // The top layer is in the first row.
        assert!(rows.is_sorted_by(|a, b| a > b), "{what}: {rows:?}");
        for name in &names {
            for control_name in [format!("Hide {name}"), format!("Open {name}")] {
                assert!(
                    control(&h, &control_name).is_some(),
                    "{what}: {control_name}"
                );
            }
        }

        // A tap selects a layer, and the globe shows it.
        tap(&mut h, "Layer Height");
        assert_eq!(h.state().selected_layer, Some(LayerRef::Raster(first)));
        assert_eq!(h.state().globe.raster(), Some(first));
        assert!(h.state().globe.paintable, "{what}");

        // The globe draws the two raster layers in the draw order, and the
        // selection does not change that.
        assert_eq!(drawn(&h), [first, second], "{what}");

        // The eye hides the layer. The brush does not paint a hidden layer,
        // and the globe draws the other layer. The readout has the top
        // visible raster layer.
        tap(&mut h, "Hide Height");
        let layer = h.state().doc.project.raster_layer(first).unwrap();
        assert!(!layer.visible, "{what}");
        assert_eq!(h.state().selected_layer, Some(LayerRef::Raster(first)));
        assert_eq!(h.state().globe.raster(), Some(first));
        assert_eq!((drawn(&h), shown(&h)), (vec![second], Some(second)));
        assert!(!h.state().globe.paintable, "{what}");
        tap(&mut h, "Hide Raster");
        assert_eq!((drawn(&h), shown(&h)), (vec![], None), "{what}");
        tap(&mut h, "Show Height");
        tap(&mut h, "Show Raster");
        assert_eq!(h.state().globe.raster(), Some(first));
        assert_eq!((drawn(&h), shown(&h)), (vec![first, second], Some(first)));
        assert!(h.state().globe.paintable, "{what}");

        // The brush does not paint a vector layer. The readout then has the
        // top raster layer of the draw order.
        tap(&mut h, "Layer Rivers");
        assert_eq!(shown(&h), Some(second));
        assert!(!h.state().globe.paintable, "{what}");
        let height = h.state().doc.project.raster_layer(first).unwrap().id;
        let world = h.state().doc.project.world_collection();
        assert!(h.state_mut().move_in_collection(world, height, 4));
        h.run_steps(2);
        assert_eq!((drawn(&h), shown(&h)), (vec![second, first], Some(first)));

        // The app takes a raster layer away, with its row.
        assert!(h.state_mut().remove_raster(second));
        h.run_steps(2);
        assert!(control(&h, "Layer Raster").is_none(), "{what}");
        assert_eq!(layer_names(&h), ["Land", "Rivers", "Places", "Height"]);
        assert_eq!(h.state().globe.raster(), Some(first));
    }
}

#[test]
fn the_brush_cells_are_on_for_a_selected_raster_layer_only() {
    let mut h = pad(BOARDS[0]);
    let cells = [SCULPT, TERRAIN, STRIP_SIZE, STRIP_STRENGTH];
    let on = |h: &Pad| cells.map(|name| control(h, name).is_some());
    assert_eq!(on(&h), [true; 4]);
    assert_eq!(h.state().globe.tool, Tool::Brush);
    h.state_mut().select(None);
    h.run_steps(2);
    assert_eq!(on(&h), [false; 4]);
    // The cells stay in their places, and the Move cell is the tool.
    let tools = h.state().pad.rects.unwrap().tools;
    assert!(tools.contains_rect(control(&h, "Pan").unwrap()));
    assert!(!h.state().globe.brushing());
    let height = h.state().doc.project.rasters()[0].id;
    h.state_mut().select(Some(LayerRef::Raster(height)));
    h.run_steps(2);
    assert_eq!(on(&h), [true; 4]);
    assert!(h.state().globe.brushing());

    // A raster layer of another unit has no mode that needs heights.
    let rain = vale_app::ui::RasterSpec {
        name: "Rain".to_string(),
        unit: "mm".to_string(),
        min: 0.0,
        max: 4000.0,
        face_size: 256,
    };
    h.state_mut().globe.brush.mode = Mode::Carve;
    h.state_mut().add_raster(rain).unwrap();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Raise);
    assert!(!h.state().globe.is_height());
    // The Terrain cell is off, and the Sculpt cell stays on.
    assert!(control(&h, TERRAIN).is_none());
    assert!(disabled(&h, TERRAIN));
    assert!(!disabled(&h, SCULPT));
    let terrain = control(&h, SCULPT).unwrap().translate(vec2(0.0, 52.0));
    finger_tap(&mut h, terrain.center());
    assert_eq!(h.state().pad.flyouts.open, None);
    assert_eq!(h.state().globe.brush.mode, Mode::Raise);
    open_modes(&mut h);
    assert_eq!(
        h.state().pad.flyouts.open,
        Some(Flyout::Brush(ModeGroup::Sculpt))
    );
    for (name, ..) in ModeGroup::Sculpt.modes() {
        assert!(control(&h, name).is_some(), "{name}");
    }
    tap(&mut h, "Warp");
    assert_eq!(h.state().globe.brush.mode, Mode::Warp);
}

/// Opens the form of a new raster layer from the Layers panel.
fn open_raster_form(h: &mut Pad) {
    if control(h, "Back to Layers").is_some() {
        tap(h, "Back to Layers");
    }
    tap(h, ADD_LAYER);
    tap(h, NEW_RASTER);
    assert!(h.state().raster_form.is_some());
}

#[test]
fn a_new_raster_layer_has_the_picked_face_size() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = empty_pad(size);
        // The face size of `--face-size` is in the list, and it is on.
        h.state_mut().form_face_size = Some(64);
        open_panel(&mut h, "Layers");
        open_raster_form(&mut h);
        let form = h.state().raster_form.clone().unwrap();
        assert_eq!(
            (form.sizes.as_slice(), form.face_size),
            (&[64, 1024, 2048, 4096, 8192][..], 64)
        );
        assert_eq!((form.name.as_str(), form.height()), ("Raster", false));
        check_controls(&h, &format!("{what} with the form of a raster layer"));
        for size in [64, 1024, 2048, 4096, 8192] {
            assert!(
                control(&h, &face_size_name(size)).is_some(),
                "{what}: {size}"
            );
        }

        tap(&mut h, &face_size_name(1024));
        assert_eq!(h.state().raster_form.as_ref().unwrap().face_size, 1024);
        form_tap(&mut h, raster_form::ADD);
        assert!(h.state().raster_form.is_none(), "{what}");
        let state = h.state();
        let rasters = state.doc.project.rasters();
        assert_eq!(rasters.len(), 1, "{what}");
        let first = rasters[0].id;
        assert_eq!(rasters[0].face_size, 1024, "{what}");
        assert_eq!(state.globe.raster_map(first).unwrap().face_size(), 1024);
        assert_eq!(state.pad.layer, Some(LayerRef::Raster(first)));
        assert_eq!(state.selected_layer, Some(LayerRef::Raster(first)));
        assert_eq!(state.globe.raster(), Some(first));

        // The next layer has the size that is on at first.
        open_raster_form(&mut h);
        assert_eq!(h.state().raster_form.as_ref().unwrap().name, "Raster 2");
        form_tap(&mut h, raster_form::ADD);
        let second = h.state().doc.project.rasters()[1].clone();
        assert_eq!(raster_name(&h, second.id), "Raster 2");
        assert_eq!(second.face_size, 64);
        let state = h.state();
        assert_eq!(state.globe.raster_map(second.id).unwrap().face_size(), 64);
        assert_eq!(state.globe.raster_map(first).unwrap().face_size(), 1024);

        // The close button adds no layer.
        open_raster_form(&mut h);
        tap(&mut h, &format!("Close {}", raster_form::TITLE));
        assert!(h.state().raster_form.is_none());
        assert_eq!(h.state().doc.project.rasters().len(), 2, "{what}");
    }
}

#[test]
fn the_form_offers_four_face_sizes_and_the_preset_gives_the_default() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = empty_pad(size);
        open_panel(&mut h, "Layers");
        open_raster_form(&mut h);
        // The form opens on the custom preset.
        let form = h.state().raster_form.clone().unwrap();
        assert_eq!(form.sizes, [1024, 2048, 4096, 8192], "{what}");
        assert_eq!(PRESETS[form.preset].name, "Custom");
        assert_eq!(form.face_size, 2048, "{what}");
        check_controls(&h, &format!("{what} with the four face sizes"));
        let screen = h.state().pad.rects.unwrap().screen;
        for preset in PRESETS {
            let chip = control(&h, preset.name).unwrap();
            assert!(screen.contains_rect(chip), "{what}: {}", preset.name);
        }
        let top = |size: &usize| control(&h, &face_size_name(*size)).unwrap().top();
        let tops: Vec<f32> = form.sizes.iter().map(top).collect();
        assert!(tops.is_sorted(), "{what}: {tops:?}");

        // The face size follows the preset.
        for preset in PRESETS {
            tap(&mut h, preset.name);
            let form = h.state().raster_form.as_ref().unwrap();
            assert_eq!(form.face_size, preset.face_size, "{}", preset.name);
        }
        let sizes: Vec<usize> = PRESETS.iter().map(|preset| preset.face_size).collect();
        assert_eq!(sizes, [8192, 2048, 2048, 2048, 2048]);

        // A face size that the user picks is the size of the layer.
        tap(&mut h, "Precipitation");
        tap(&mut h, &face_size_name(1024));
        form_tap(&mut h, raster_form::ADD);
        let rain = h.state().doc.project.rasters()[0].clone();
        assert_eq!((rain.face_size, rain.unit.as_str()), (1024, "mm"), "{what}");
    }

    // With `--face-size`, that size is on for each preset.
    let mut state = state();
    state.form_face_size = Some(256);
    let mut form = RasterForm::open(&state);
    for index in 0..PRESETS.len() {
        form.set_preset(index, &state);
        assert_eq!(form.face_size, 256);
    }
    // A device with a small limit has no larger face size.
    let sizes = raster_form::face_sizes(None, 4096);
    assert_eq!(sizes, [1024, 2048, 4096]);
    assert_eq!(raster_form::first_face_size(&sizes, 8192), 4096);
}

#[test]
fn each_preset_adds_a_layer_with_its_unit_and_its_range() {
    let mut h = empty_pad(BOARDS[0]);
    h.state_mut().form_face_size = Some(64);
    open_panel(&mut h, "Layers");
    let wanted = [
        ("Height", "m", (-6000.0, 6000.0)),
        ("Precipitation", "mm", (0.0, 4000.0)),
        ("Temperature", "°C", (-60.0, 60.0)),
        ("Pressure", "hPa", (950.0, 1050.0)),
        ("Custom", "", (0.0, 100.0)),
    ];
    for (index, (preset, unit, range)) in wanted.into_iter().enumerate() {
        open_raster_form(&mut h);
        tap(&mut h, preset);
        // The name follows the preset. The unit and the range of each
        // preset but Height are fields.
        let name = if preset == "Custom" { "Raster" } else { preset };
        let form = h.state().raster_form.clone().unwrap();
        assert_eq!((form.name.as_str(), form.unit.as_str()), (name, unit));
        let fields = control(&h, raster_form::UNIT).is_some()
            && control(&h, raster_form::MINIMUM).is_some()
            && control(&h, raster_form::MAXIMUM).is_some();
        assert_eq!(fields, preset != "Height", "{preset}");
        check_controls(&h, &format!("the form of the preset {preset}"));
        form_tap(&mut h, raster_form::ADD);
        let state = h.state();
        let rasters = state.doc.project.rasters();
        assert_eq!(rasters.len(), index + 1, "{preset}");
        let raster = &rasters[index];
        assert_eq!(raster.unit, unit, "{preset}");
        assert_eq!((raster.value_min, raster.value_max), range, "{preset}");
        assert_eq!(raster.face_size, 64, "{preset}");
        assert_eq!(raster_name(&h, raster.id), name);
        // The bands of the layer have stops in the range.
        let bands = &state.globe.raster_map(raster.id).unwrap().bands;
        assert_eq!((bands.min(), bands.max()), range, "{preset}");
        let stops = bands.stops();
        let inner: Vec<f64> = stops[1..stops.len() - 1].iter().map(|s| s.value).collect();
        assert!(inner.len() >= 4, "{preset}: {inner:?}");
        let inside = |value: &f64| *value > range.0 && *value < range.1;
        assert!(inner.iter().all(inside), "{preset}: {inner:?}");
        // Only the height preset gives a height layer. It has a sea split,
        // and it starts as a sea. Each other layer has one ramp, and it
        // starts at the minimum of its range.
        let height = preset == "Height";
        assert_eq!(state.globe.is_height(), height, "{preset}");
        assert_eq!(bands.sea().is_some(), height, "{preset}");
        let map = state.globe.raster_map(raster.id).unwrap();
        let start = if height { -2500.0 } else { range.0 };
        assert_eq!(map.base(), bands.level(start), "{preset}");
        assert_eq!(map.allocated_tiles(), 0, "{preset}");
    }

    // A name that the user typed stays when the preset changes.
    open_raster_form(&mut h);
    type_text(&mut h, raster_form::NAME, "Rain");
    tap(&mut h, "Precipitation");
    let form = h.state().raster_form.clone().unwrap();
    assert_eq!((form.name.as_str(), form.unit.as_str()), ("Rain", "mm"));
    // A preset is a start only: the unit and the range are free.
    type_text(&mut h, raster_form::UNIT, "cm");
    type_text(&mut h, raster_form::MAXIMUM, "400");
    form_tap(&mut h, raster_form::ADD);
    let rain = h.state().doc.project.rasters()[5].clone();
    assert_eq!((rain.unit.as_str(), rain.value_max), ("cm", 400.0));
}

#[test]
fn the_height_preset_sets_the_elevation_range() {
    let mut h = empty_pad(BOARDS[0]);
    h.state_mut().form_face_size = Some(64);
    open_panel(&mut h, "Layers");
    open_raster_form(&mut h);
    tap(&mut h, "Height");
    for name in [raster_form::LOWEST, raster_form::HIGHEST] {
        assert!(control(&h, name).is_some(), "{name}");
    }
    let texts: Vec<String> = painted_texts(&h).into_iter().map(|t| t.0).collect();
    assert!(texts.iter().any(|t| t == "0.18 m"), "{texts:?}");
    check_controls(&h, "the form of a height layer");

    // A range that does not hold sea level is refused.
    type_text(&mut h, raster_form::LOWEST, "50");
    assert!(control(&h, raster_form::ADD).is_none());
    assert!(h.query_by_label(vale_app::ui::LOWEST_TOO_HIGH).is_some());
    type_text(&mut h, raster_form::LOWEST, "-31000");
    assert!(control(&h, raster_form::ADD).is_none());
    assert!(h.query_by_label(vale_app::ui::LOWEST_TOO_LOW).is_some());

    // The meters of one level follow the range.
    type_text(&mut h, raster_form::LOWEST, "-11000");
    type_text(&mut h, raster_form::HIGHEST, "9000");
    let texts: Vec<String> = painted_texts(&h).into_iter().map(|t| t.0).collect();
    assert!(texts.iter().any(|t| t == "0.31 m"), "{texts:?}");
    form_tap(&mut h, raster_form::ADD);
    let raster = h.state().doc.project.rasters()[0].clone();
    assert_eq!((raster.value_min, raster.value_max), (-11000.0, 9000.0));
    let map = h.state().globe.raster_map(raster.id).unwrap();
    let range = map.elevation();
    assert_eq!((range.min, range.max), (-11000.0, 9000.0));
    assert_eq!(map.base(), range.level(-2500.0));
    assert!(h.state().globe.is_height());
}

#[test]
fn the_form_shows_the_values_next_to_each_face_size() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = empty_pad(size);
        open_panel(&mut h, "Layers");
        open_raster_form(&mut h);
        let card = |h: &Pad, name: &str| control(h, name).unwrap();
        let shows = |h: &Pad, text: &str, row: Rect| {
            let label = h.get_by_label(text).rect();
            assert!(
                row.expand(1.0).contains_rect(label),
                "{what}: {text} at {label:?}"
            );
        };
        let (small, large) = (face_size_name(4096), face_size_name(8192));
        shows(&h, "2.4 km per pixel", card(&h, &small));
        shows(&h, "16,384 × 8,192 · 201 MB", card(&h, &small));
        shows(&h, "1.2 km per pixel", card(&h, &large));
        shows(&h, "32,768 × 16,384 · 805 MB", card(&h, &large));

        // The ground of a pixel follows the radius and the units of the
        // world.
        h.state_mut().doc.set_radius_km(6371.0 / 2.0);
        h.run_steps(2);
        shows(&h, "1.2 km per pixel", card(&h, &small));
        shows(&h, "610 m per pixel", card(&h, &large));
        shows(&h, "32,768 × 16,384 · 805 MB", card(&h, &large));
        h.state_mut().doc.set_radius_km(6371.0);
        h.state_mut().doc.project.world.units = Units::Imperial;
        h.run_steps(2);
        shows(&h, "1.5 mi per pixel", card(&h, &small));
    }
}

#[test]
fn the_form_adds_a_raster_layer_of_another_unit() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        h.state_mut().form_face_size = Some(64);
        open_panel(&mut h, "Layers");
        open_raster_form(&mut h);
        // The form opens on the custom preset, with a plain value.
        let form = h.state().raster_form.clone().unwrap();
        assert_eq!((form.name.as_str(), form.height()), ("Raster", false));
        assert_eq!(
            (form.unit.as_str(), form.min.as_str(), form.max.as_str()),
            ("", "0", "100")
        );
        // The height layer of the world has the name Height. A height has
        // a fixed unit and a fixed range.
        tap(&mut h, "Height");
        assert_eq!(h.state().raster_form.as_ref().unwrap().name, "Height 2");
        for name in [
            raster_form::UNIT,
            raster_form::MINIMUM,
            raster_form::MAXIMUM,
        ] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        tap(&mut h, "Precipitation");
        let form = h.state().raster_form.clone().unwrap();
        assert_eq!(
            (form.name.as_str(), form.height()),
            ("Precipitation", false)
        );
        assert_eq!(
            (form.unit.as_str(), form.min.as_str(), form.max.as_str()),
            ("mm", "0", "4000")
        );
        check_controls(&h, &format!("{what} with the form of another raster layer"));
        let screen = h.state().pad.rects.unwrap().screen;
        form_scroll_to(&mut h, raster_form::ADD);
        for name in [raster_form::UNIT, raster_form::MAXIMUM, raster_form::ADD] {
            assert!(
                screen.contains_rect(control(&h, name).unwrap()),
                "{what}: {name}"
            );
        }

        // The form does not add a layer with an empty range.
        type_text(&mut h, raster_form::MAXIMUM, "0");
        assert!(control(&h, raster_form::ADD).is_none(), "{what}");
        assert!(
            h.query_by_label("Maximum must be greater than minimum.")
                .is_some()
        );
        type_text(&mut h, raster_form::MAXIMUM, "2500");
        // A plain value has no unit.
        type_text(&mut h, raster_form::UNIT, " ");
        form_scroll_to(&mut h, raster_form::ADD);
        assert!(control(&h, raster_form::ADD).is_some(), "{what}");
        assert_eq!(h.state().doc.project.rasters().len(), 1);

        type_text(&mut h, raster_form::UNIT, "°C");
        type_text(&mut h, raster_form::MINIMUM, "-50");
        type_text(&mut h, raster_form::MAXIMUM, "50");
        type_text(&mut h, raster_form::NAME, "Heat");
        form_tap(&mut h, raster_form::ADD);
        let heat = h.state().doc.project.rasters()[1].clone();
        assert_eq!(raster_name(&h, heat.id), "Heat");
        assert_eq!(heat.unit, "°C");
        assert_eq!(
            (heat.value_min, heat.value_max, heat.face_size),
            (-50.0, 50.0, 64)
        );
        let state = h.state();
        assert_eq!(state.selected_layer, Some(LayerRef::Raster(heat.id)));
        assert!(!state.globe.is_height());
        check_controls(
            &h,
            &format!("{what} with the panel of another raster layer"),
        );
    }
}

#[test]
fn the_values_of_a_raster_layer_have_the_unit_and_the_range_of_the_layer() {
    let mut h = pad(BOARDS[0]);
    let height = h.state().doc.project.rasters()[0].id;
    let rain = vale_app::ui::RasterSpec {
        name: "Rain".to_string(),
        unit: "mm".to_string(),
        min: 0.0,
        max: 4000.0,
        face_size: 64,
    };
    let rain = h.state_mut().add_raster(rain).unwrap();
    h.run_steps(2);

    // The readout, the limits, the flatten level, and the strength of the
    // brush are values of the layer that the globe shows.
    let state = h.state_mut();
    assert_eq!(state.globe.raster(), Some(rain));
    assert_eq!(state.shown_unit(), "mm");
    let value = state.value_text(1234.4);
    assert_eq!(
        readout_text(Some([24.6, 31.2]), Some(&value)),
        "24.6°E 31.2°N · 1234 mm"
    );
    let bands = state.globe.map.bands.clone();
    let brush = &mut state.globe.brush;
    assert_eq!(brush.value_range, (0.0, 4000.0));
    (brush.floor_on, brush.floor_m) = (true, 1000.0);
    (brush.ceiling_on, brush.ceiling_m) = (true, 3000.0);
    let limits = brush.limits();
    assert_eq!(
        (limits.floor, limits.ceiling),
        (bands.level(1000.0), bands.level(3000.0))
    );
    assert_eq!(limits.floor, 16384);
    brush.flatten_level = Some(brush.level(2000.0));
    assert_eq!(brush.flatten_level, Some(bands.level(2000.0)));
    assert!((brush.value(bands.level(2000.0)) - 2000.0).abs() < 0.1);
    brush.strength_m = 1500.0;
    assert_eq!(brush.strength_value(), 500.0);

    // The levels of the Brush panel go over the range of the layer, with
    // the precision of their text.
    tap(&mut h, "Brush settings");
    type_value(&mut h, "Brush floor level", "9000");
    assert_eq!(h.state().globe.brush.floor_m, 4000.0);
    type_value(&mut h, "Brush floor level", "1234");
    assert_eq!(h.state().globe.brush.floor_m, 1234.0);

    // A height layer has meters, as before.
    h.state_mut().select(Some(LayerRef::Raster(height)));
    h.run_steps(2);
    let state = h.state_mut();
    assert_eq!(state.shown_unit(), "m");
    let value = state.value_text(-120.4);
    assert_eq!(
        readout_text(Some([-70.04, -8.0]), Some(&value)),
        "70.0°W 8.0°S · -120 m"
    );
    let brush = &mut state.globe.brush;
    assert_eq!(brush.value_range, (-6000.0, 6000.0));
    brush.floor_m = 0.0;
    assert_eq!(brush.limits().floor, Elevation::default().level(0.0));
    assert_eq!(brush.level(1500.0), Elevation::default().level(1500.0));
    assert_eq!(brush.strength_value(), 1500.0);
}

#[test]
fn the_panel_of_a_raster_layer_renames_the_layer_and_a_swipe_deletes_it() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = pad(size);
        let state = h.state_mut();
        state.session = Some(Session::open(&dir.path().join("w.gpkg"), &mut state.doc).unwrap());
        let height = state.doc.project.rasters()[0].id;
        let level = Elevation::default().level(100.0);
        state.globe.map.set(0, 0, 0, level);
        state.save_waiting().unwrap();
        h.run_steps(2);

        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Height");
        check_controls(&h, &format!("{what} with the panel of a raster layer"));
        type_text(&mut h, LAYER_NAME, "Ground");
        assert_eq!(raster_name(&h, height), "Ground");
        assert!(h.state().pad.is_open(Panel::Layers), "{what}");
        // A blank name changes nothing.
        type_text(&mut h, LAYER_NAME, "  ");
        assert_eq!(raster_name(&h, height), "Ground");

        tap(&mut h, "Back to Layers");
        swipe_and_delete(&mut h, "Ground");
        let state = h.state();
        assert!(state.doc.project.rasters().is_empty(), "{what}");
        assert!(state.globe.raster_map(height).is_none());
        assert_eq!((state.pad.layer, state.selected_layer), (None, None));
        assert!(control(&h, "Layer Ground").is_none(), "{what}");

        // One undo puts back the layer and its tiles.
        h.state_mut().undo();
        h.run_steps(2);
        let state = h.state();
        assert_eq!(state.globe.raster_map(height).unwrap().get(0, 0, 0), level);
        assert_eq!(raster_name(&h, height), "Ground");
        assert!(control(&h, "Layer Ground").is_some(), "{what}");
    }
}

fn layer_names(h: &Pad) -> Vec<String> {
    let layers = h.state().doc.project.layers();
    layers.iter().map(|l| l.name.clone()).collect()
}

#[test]
fn you_make_rename_hide_and_delete_a_layer() {
    for size in [BOARDS[0], BOARDS[3]] {
        let mut h = pad(size);
        open_layers(&mut h);
        tap(&mut h, ADD_LAYER);
        assert!(h.state().pad.add);
        let (menu, layers) = (
            h.state().pad.add_rect.unwrap(),
            panel(&h, Panel::Layers).unwrap(),
        );
        if size == BOARDS[0] {
            // The menu is at the left of the panel, with its top at the top
            // of the panel.
            assert_eq!(menu.right_top(), layers.left_top() - vec2(8.0, 0.0));
        } else {
            // On a compact screen, the menu is a popover of its button,
            // below the top row and inside the margins.
            let rects = h.state().pad.rects.unwrap();
            assert!(menu.top() >= rects.column_top - 4.0, "{menu:?}");
            assert!(menu.right() <= size.0 - 8.0, "{menu:?}");
        }
        assert_eq!(menu.width(), 220.0);

        // A new layer goes on top, and its panel opens.
        tap(&mut h, "Polygons");
        assert!(!h.state().pad.add && h.state().pad.add_rect.is_none());
        assert_eq!(
            layer_names(&h),
            ["Height", "Land", "Rivers", "Places", "Polygons 1"],
            "{size:?}"
        );
        let id = vector(&h, "Polygons 1");
        assert_eq!(h.state().pad.layer, Some(LayerRef::Vector(id)));
        assert_eq!(
            h.state().doc.layer(id).unwrap().geometry(),
            Some(vale_store::GeometryKind::Polygon)
        );
        assert!(h.state().pad.is_open(Panel::Layers));

        type_text(&mut h, LAYER_NAME, "Coast");
        assert_eq!(h.state().doc.layer(id).unwrap().name, "Coast");
        assert!(h.state().pad.is_open(Panel::Layers));

        tap(&mut h, "Back to Layers");
        assert_eq!(h.state().pad.layer, None);
        tap(&mut h, "Hide Coast");
        assert!(!h.state().doc.visible(id));
        assert!(control(&h, "Hide Coast").is_none());
        tap(&mut h, "Show Coast");
        assert!(h.state().doc.visible(id));

        swipe(&mut h, "Coast", -120.0);
        tap(&mut h, "Delete Coast");
        assert_eq!(
            layer_names(&h),
            ["Height", "Land", "Rivers", "Places"],
            "{size:?}"
        );
        assert_eq!(h.state().pad.layer, None);
        assert!(control(&h, ADD_LAYER).is_some());
        assert!(control(&h, "Open Coast").is_none());
    }
}

#[test]
fn a_press_outside_closes_the_menu_of_the_new_layers() {
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    tap(&mut h, ADD_LAYER);
    assert!(h.state().pad.add);
    tap(&mut h, ADD_LAYER);
    assert!(!h.state().pad.add);
    tap(&mut h, ADD_LAYER);
    let pos = pos2(400.0, 500.0);
    touch(&mut h, egui::TouchPhase::Start, pos, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, pos, None);
    h.run_steps(2);
    assert!(!h.state().pad.add);
    assert_eq!(layer_names(&h).len(), 4);
}

#[test]
fn the_arrow_of_a_row_opens_the_panel_of_the_layer() {
    for size in BOARDS {
        let mut h = painted_pad(size);
        open_layers(&mut h);
        let list = panel(&h, Panel::Layers).unwrap();
        let rivers = vector(&h, "Rivers");
        tap(&mut h, "Open Rivers");
        assert_eq!(h.state().pad.layer, Some(LayerRef::Vector(rivers)));
        assert_eq!(h.state().selected_layer, Some(LayerRef::Vector(rivers)));
        // The rows of the tools of the layer change the room of a sheet,
        // and a user pulls it up again.
        sheet_up(&mut h);
        let open = panel(&h, Panel::Layers).unwrap();
        assert_eq!(open.left_top(), list.left_top(), "{size:?}");
        assert_eq!(open.width(), list.width(), "{size:?}");
        for name in ["Back to Layers", LAYER_NAME] {
            assert!(control(&h, name).is_some(), "{size:?}: {name}");
        }
        assert!(control(&h, ADD_LAYER).is_none());
        tap(&mut h, "Back to Layers");
        tap(&mut h, "Open Height");
        let height = h.state().doc.project.rasters()[0].id;
        assert_eq!(h.state().pad.layer, Some(LayerRef::Raster(height)));
        assert_eq!(h.state().selected_layer, Some(LayerRef::Raster(height)));
        assert!(h.state().pad.is_open(Panel::Layers));

        // The panel of a layer closes when an undo takes the layer away.
        h.state_mut().pad.layer = Some(LayerRef::Vector(rivers));
        h.state_mut().doc.remove_layer(rivers);
        h.run_steps(2);
        assert_eq!(h.state().pad.layer, None);
    }
}

/// The gestures and the selected rows of the card of World.
fn layer_list(h: &Pad) -> &vale_app::ui::pad::list::ListState<vale_store::LayerId> {
    let state = h.state();
    let world = state.doc.project.world_collection();
    state.pad.cards.lists.get(&world).expect("a card of World")
}

/// Holds a finger on a row of the layer list until the row lifts.
fn hold(h: &mut Pad, name: &str) -> Pos2 {
    let pos = control(h, name).unwrap().center();
    touch(h, egui::TouchPhase::Start, pos, None);
    for _ in 0..200 {
        h.step();
        if layer_list(h).lift.is_some() {
            break;
        }
    }
    pos
}

#[test]
fn a_hold_and_a_drag_change_the_order() {
    for size in [BOARDS[0], BOARDS[3]] {
        let mut h = pad(size);
        open_layers(&mut h);
        let land = vector(&h, "Land");
        let places = control(&h, "Layer Places").unwrap().center();
        let from = hold(&mut h, "Layer Land");
        assert_eq!(layer_list(&h).lift.map(|l| l.key), Some(land));
        // The order changes when the finger goes up.
        for i in 1..=6 {
            let pos = from.lerp(places + vec2(0.0, 6.0), i as f32 / 6.0);
            touch(&mut h, egui::TouchPhase::Move, pos, None);
            h.step();
        }
        assert_eq!(layer_names(&h), ["Height", "Land", "Rivers", "Places"]);
        touch(&mut h, egui::TouchPhase::End, places, None);
        h.run_steps(3);
        assert_eq!(layer_list(&h).lift, None);
        // The rows of the tools of the layer change the room of a sheet,
        // and a user pulls it up again.
        sheet_up(&mut h);
        assert_eq!(
            layer_names(&h),
            ["Height", "Rivers", "Places", "Land"],
            "{size:?}"
        );
        assert_eq!(
            control(&h, "Layer Land").unwrap().center().y,
            places.y,
            "{size:?}"
        );

        // The row goes to the last row, the bottom of the drawing.
        let height = control(&h, "Layer Height").unwrap().center();
        let from = hold(&mut h, "Layer Land");
        touch(&mut h, egui::TouchPhase::Move, from.lerp(height, 0.5), None);
        h.step();
        touch(
            &mut h,
            egui::TouchPhase::Move,
            height + vec2(0.0, 6.0),
            None,
        );
        h.step();
        touch(&mut h, egui::TouchPhase::End, height + vec2(0.0, 6.0), None);
        h.run_steps(3);
        assert_eq!(
            layer_names(&h),
            ["Land", "Height", "Rivers", "Places"],
            "{size:?}"
        );
    }
}

/// Runs one frame and the save of the app, as the window does.
fn step_and_save(h: &mut Pad, hold: bool) {
    h.step();
    h.state_mut().save_tick(hold, std::time::Instant::now());
}

/// The layout of a world with a height layer and a project file. The file
/// holds each change.
fn saved_pad(size: (f32, f32), dir: &std::path::Path) -> Pad {
    let mut h = pad(size);
    let state = h.state_mut();
    state.session = Some(Session::open(&dir.join("w.gpkg"), &mut state.doc).unwrap());
    state.save_waiting().unwrap();
    h.run_steps(2);
    h
}

/// The number of the saves of the project file.
fn saves(h: &Pad) -> u64 {
    h.state().session.as_ref().unwrap().saves()
}

#[test]
fn a_drag_moves_a_raster_row_past_a_vector_row_and_undo_puts_it_back() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        open_layers(&mut h);
        let before = ["Height", "Land", "Rivers", "Places"];
        assert_eq!(layer_names(&h), before, "{what}");
        let height = h.state().doc.project.rasters()[0].id;
        let layer = h.state().doc.project.raster_layer(height).unwrap().id;
        let saved = saves(&h);

        // The finger holds the raster row and moves it past two vector rows.
        let rivers = control(&h, "Layer Rivers").unwrap().center();
        let from = hold(&mut h, "Layer Height");
        assert_eq!(layer_list(&h).lift.map(|l| l.key), Some(layer));
        for i in 1..=6 {
            let pos = from.lerp(rivers + vec2(0.0, 6.0), i as f32 / 6.0);
            touch(&mut h, egui::TouchPhase::Move, pos, None);
            step_and_save(&mut h, true);
        }
        assert_eq!(layer_names(&h), before, "{what}");
        touch(&mut h, egui::TouchPhase::End, rivers, None);
        for _ in 0..3 {
            step_and_save(&mut h, false);
        }
        let after = ["Land", "Rivers", "Height", "Places"];
        assert_eq!(layer_names(&h), after, "{what}");
        assert_eq!(
            control(&h, "Layer Height").unwrap().center().y,
            rivers.y,
            "{what}"
        );
        // The map has the vector layers only, in their order.
        let entries = &h.state().doc.frame.entries;
        let on_map: Vec<_> = entries.iter().map(|e| e.layer).collect();
        assert_eq!(on_map, ["Land", "Rivers", "Places"].map(|n| vector(&h, n)));
        // The move is one undo step.
        assert_eq!(saves(&h), saved + 1, "{what}");

        tap(&mut h, "Undo");
        assert_eq!(layer_names(&h), before, "{what}");
        assert!(h.state().globe.raster_map(height).is_some(), "{what}");
        tap(&mut h, "Redo");
        assert_eq!(layer_names(&h), after, "{what}");

        // A vector row moves past the raster row.
        let land = control(&h, "Layer Land").unwrap().center();
        let from = hold(&mut h, "Layer Places");
        for i in 1..=6 {
            let pos = from.lerp(land, i as f32 / 6.0);
            touch(&mut h, egui::TouchPhase::Move, pos, None);
            step_and_save(&mut h, true);
        }
        touch(&mut h, egui::TouchPhase::End, land, None);
        for _ in 0..3 {
            step_and_save(&mut h, false);
        }
        assert_eq!(
            layer_names(&h),
            ["Places", "Land", "Rivers", "Height"],
            "{what}"
        );
        tap(&mut h, "Undo");
        assert_eq!(layer_names(&h), after, "{what}");
    }
}

#[test]
fn the_blend_page_sets_the_blend_mode_and_is_one_undo_step() {
    use vale_store::BlendMode;
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        let height = h.state().doc.project.rasters()[0].id;
        let blend = |h: &Pad| h.state().doc.project.raster(height).unwrap().blend;
        assert_eq!(blend(&h), BlendMode::Normal, "{what}");
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Height");
        scroll_to(&mut h, raster::BLEND);
        tap(&mut h, raster::BLEND);
        check_controls(&h, &format!("{what} with the blend page"));
        tap(&mut h, "Blend mode Multiply");
        let card = panel(&h, Panel::Layers).unwrap();
        for mode in BlendMode::ALL {
            let name = format!(
                "{} {}",
                raster::BLEND,
                vale_app::ui::elevation::blend_label(mode)
            );
            scroll_to(&mut h, &name);
            let rect = control(&h, &name).unwrap_or_else(|| panic!("{what}: no {name}"));
            assert!(card.contains_rect(rect), "{what}: {name} is {rect:?}");
        }
        for _ in 0..3 {
            step_and_save(&mut h, false);
        }
        assert_eq!(blend(&h), BlendMode::Multiply, "{what}");
        let style = h.state().doc.project.raster_layer(height).unwrap();
        let style = vale_style::LayerStyle::from_json(style.style.as_deref().unwrap()).unwrap();
        assert_eq!(
            style.raster_symbolizer().unwrap().blend,
            BlendMode::Multiply
        );
        tap(&mut h, "Undo");
        assert_eq!(blend(&h), BlendMode::Normal, "{what}");
    }
}

#[test]
fn the_opacity_slider_changes_the_layer_and_is_one_undo_step() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        let height = h.state().doc.project.rasters()[0].id;
        let opacity = |h: &Pad| h.state().doc.project.raster(height).unwrap().opacity;
        assert_eq!(opacity(&h), 1.0);
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Height");
        // A sheet goes up to its full height, so it shows the rows.
        sheet_up(&mut h);
        check_controls(&h, &format!("{what} with the opacity slider"));
        let slider = control(&h, OPACITY).unwrap();
        let card = panel(&h, Panel::Layers).unwrap();
        assert!(card.contains_rect(slider), "{what}: {slider:?}");
        // The row is below the rows of the values, of the face size, and
        // of the collections.
        let name = control(&h, LAYER_NAME).unwrap();
        assert_eq!(slider.top(), name.bottom() + 144.0, "{what}");
        let saved = saves(&h);

        // One drag has many values and one save.
        let y = slider.center().y;
        let (from, to) = (pos2(slider.right() - 70.0, y), pos2(slider.left(), y));
        touch(&mut h, egui::TouchPhase::Start, from, None);
        step_and_save(&mut h, true);
        let mut values = vec![opacity(&h)];
        for i in 1..=6 {
            touch(
                &mut h,
                egui::TouchPhase::Move,
                from.lerp(to, i as f32 / 6.0),
                None,
            );
            step_and_save(&mut h, true);
            values.push(opacity(&h));
        }
        assert_eq!(saves(&h), saved, "{what}");
        touch(&mut h, egui::TouchPhase::End, to, None);
        for _ in 0..3 {
            step_and_save(&mut h, false);
        }
        values.dedup();
        assert!(values.len() >= 4, "{what}: {values:?}");
        assert!(values.is_sorted_by(|a, b| a > b), "{what}: {values:?}");
        assert_eq!(opacity(&h), 0.0, "{what}");
        assert_eq!(saves(&h), saved + 1, "{what}");

        // A tap on the track changes nothing, and a typed value sets a whole
        // percent.
        let middle = pos2(slider.center().x + 3.3, y);
        touch(&mut h, egui::TouchPhase::Start, middle, None);
        step_and_save(&mut h, true);
        touch(&mut h, egui::TouchPhase::End, middle, None);
        for _ in 0..3 {
            step_and_save(&mut h, false);
        }
        assert_eq!(opacity(&h), 0.0, "{what}");
        type_value(&mut h, OPACITY, "42.4");
        step_and_save(&mut h, false);
        // The change saves after a short wait.
        let later = std::time::Instant::now() + std::time::Duration::from_secs(10);
        h.state_mut().save_tick(false, later);
        assert_eq!(opacity(&h), 0.42, "{what}");
        assert_eq!(saves(&h), saved + 2, "{what}");

        // One undo puts back the opacity from before the typed value, and the
        // next one puts back the opacity from before the drag.
        tap(&mut h, "Undo");
        assert_eq!(opacity(&h), 0.0, "{what}");
        tap(&mut h, "Undo");
        assert_eq!(opacity(&h), 1.0, "{what}");
        tap(&mut h, "Redo");
        assert_eq!(opacity(&h), 0.0, "{what}");
    }
}

#[test]
fn a_quick_drag_does_not_lift_a_row() {
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    let from = control(&h, "Layer Land").unwrap().center();
    let to = control(&h, "Layer Places").unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, from, None);
    touch(&mut h, egui::TouchPhase::Move, from.lerp(to, 0.5), None);
    for _ in 0..8 {
        h.step();
        assert_eq!(layer_list(&h).lift, None);
    }
    touch(&mut h, egui::TouchPhase::End, to, None);
    h.run_steps(3);
    assert_eq!(layer_names(&h), ["Height", "Land", "Rivers", "Places"]);
    // A tap makes the layer the selected layer.
    tap(&mut h, "Layer Rivers");
    let rivers = vector(&h, "Rivers");
    assert_eq!(h.state().selected_layer, Some(LayerRef::Vector(rivers)));
}

/// A sideways drag of a finger on the row of a layer, from near the right
/// end of its body.
fn swipe(h: &mut Pad, name: &str, dx: f32) {
    let body = control(h, &format!("Layer {name}")).unwrap_or_else(|| panic!("no row {name}"));
    let from = body.right_center() - vec2(10.0, 0.0);
    drag(h, from, from + vec2(dx, 0.0), None);
}

/// A swipe that opens a row, and a tap on its Delete button.
fn swipe_and_delete(h: &mut Pad, name: &str) {
    swipe(h, name, -120.0);
    tap(h, &format!("Delete {name}"));
}

#[test]
fn a_swipe_shows_delete_a_tap_deletes_and_undo_brings_it_back() {
    for size in BOARDS {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        open_layers(&mut h);
        assert!(control(&h, "Delete Rivers").is_none(), "{what}");
        swipe(&mut h, "Rivers", -120.0);
        let rivers = vector(&h, "Rivers");
        let open = layer_list(&h).open.unwrap();
        assert_eq!((open.row, open.moving), (rivers, false), "{what}");
        let delete = control(&h, "Delete Rivers").unwrap_or_else(|| panic!("{what}"));
        assert!(delete.width() >= 88.0 - 0.5, "{what}: {delete:?}");
        // The eye and the arrow of the open row take no touch.
        assert!(control(&h, "Hide Rivers").is_none(), "{what}");
        assert!(control(&h, "Open Rivers").is_none(), "{what}");
        assert!(control(&h, "Hide Land").is_some(), "{what}");
        check_controls(&h, &format!("{what} with an open row"));
        tap(&mut h, "Delete Rivers");
        assert_eq!(layer_names(&h), ["Height", "Land", "Places"], "{what}");
        assert_eq!(layer_list(&h).open, None, "{what}");
        step_and_save(&mut h, false);
        h.state_mut().undo();
        h.run_steps(2);
        assert_eq!(layer_names(&h), ["Height", "Land", "Rivers", "Places"]);
        assert!(control(&h, "Hide Rivers").is_some(), "{what}");

        // A long swipe only opens the row, and it deletes nothing.
        let height = h.state().doc.project.rasters()[0].id;
        let width = panel(&h, Panel::Layers).unwrap().width();
        swipe(&mut h, "Height", -0.9 * width);
        assert_eq!(layer_names(&h), ["Height", "Land", "Rivers", "Places"]);
        let open = layer_list(&h).open.unwrap();
        assert_eq!(
            open.offset,
            -vale_app::ui::pad::widgets::RENAME_WIDTH,
            "{what}"
        );
        tap(&mut h, "Delete Height");
        assert!(h.state().doc.project.rasters().is_empty(), "{what}");
        assert_eq!(layer_names(&h), ["Land", "Rivers", "Places"], "{what}");
        step_and_save(&mut h, false);
        h.state_mut().undo();
        h.run_steps(2);
        assert_eq!(raster_name(&h, height), "Height", "{what}");
        assert_eq!(layer_names(&h), ["Height", "Land", "Rivers", "Places"]);
    }
}

#[test]
fn a_short_swipe_snaps_shut() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        open_panel(&mut h, "Layers");
        swipe(&mut h, "Land", -30.0);
        assert_eq!(layer_list(&h).open, None, "{what}");
        assert!(control(&h, "Delete Land").is_none(), "{what}");
        assert!(control(&h, "Hide Land").is_some(), "{what}");
        assert_eq!(layer_names(&h).len(), 4, "{what}");

        // A tap on the body of an open row shuts it, and a press elsewhere
        // shuts it.
        swipe(&mut h, "Land", -120.0);
        assert!(layer_list(&h).open.is_some(), "{what}");
        tap(&mut h, "Layer Land");
        assert_eq!(layer_list(&h).open, None, "{what}");
        swipe(&mut h, "Land", -120.0);
        tap(&mut h, "Layer Places");
        assert_eq!(layer_list(&h).open, None, "{what}");
        assert!(control(&h, "Hide Land").is_some(), "{what}");
        // Only one row is open.
        swipe(&mut h, "Land", -120.0);
        swipe(&mut h, "Places", -120.0);
        let open = layer_list(&h).open.map(|s| s.row);
        assert_eq!(open, Some(vector(&h, "Places")), "{what}");
        assert!(control(&h, "Delete Land").is_none(), "{what}");
        assert_eq!(layer_names(&h).len(), 4, "{what}");
    }
}

#[test]
fn a_vertical_drag_on_the_list_scrolls_and_opens_no_row() {
    let mut h = pad(BOARDS[3]);
    for _ in 0..12 {
        h.state_mut().doc.add_layer(vale_store::GeometryKind::Line);
    }
    h.run_steps(2);
    open_panel(&mut h, "Layers");
    let top = control(&h, "Layer Lines 12").unwrap().center().y;
    let from = control(&h, "Layer Lines 10").unwrap().center();
    drag(&mut h, from, from - vec2(10.0, 150.0), None);
    assert_eq!(layer_list(&h).open, None);
    assert_eq!(layer_list(&h).lift, None);
    assert!(
        control(&h, "Layer Lines 12").is_none_or(|r| r.center().y < top - 50.0),
        "the list did not scroll"
    );
    assert_eq!(layer_names(&h).len(), 16);
    assert!(control(&h, "Delete Lines 10").is_none());
}

#[test]
fn a_swipe_to_the_right_selects_layers_and_the_header_deletes_them_in_one_step() {
    use vale_app::ui::pad::DELETE_LAYERS;
    use vale_app::ui::pad::list::{DESELECT_ALL, SELECT_ALL};
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        open_panel(&mut h, "Layers");
        let picked = |h: &Pad| layer_list(h).picked.clone();
        assert!(control(&h, DELETE_LAYERS).is_none(), "{what}");
        swipe_right(&mut h, "Layer Places");
        swipe_right(&mut h, "Layer Land");
        let (land, places) = (vector(&h, "Land"), vector(&h, "Places"));
        assert_eq!(picked(&h), [places, land], "{what}");
        for name in [SELECT_ALL, DELETE_LAYERS, DESELECT_ALL, ADD_LAYER] {
            assert!(control(&h, name).is_some(), "{what}: {name}");
        }
        check_controls(&h, &format!("{what} with selected layers"));
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-layer-select");
        }
        // A second swipe deselects the layer.
        swipe_right(&mut h, "Layer Land");
        assert_eq!(picked(&h), [places], "{what}");
        tap(&mut h, SELECT_ALL);
        assert_eq!(picked(&h).len(), 4, "{what}");
        assert!(control(&h, SELECT_ALL).is_none(), "{what}");
        tap(&mut h, DESELECT_ALL);
        assert!(picked(&h).is_empty(), "{what}");
        assert!(control(&h, DELETE_LAYERS).is_none(), "{what}");

        // The group delete is one undo step, for a raster layer and a vector
        // layer.
        swipe_right(&mut h, "Layer Height");
        swipe_right(&mut h, "Layer Rivers");
        tap(&mut h, DELETE_LAYERS);
        assert_eq!(layer_names(&h), ["Land", "Places"], "{what}");
        assert!(picked(&h).is_empty(), "{what}");
        step_and_save(&mut h, false);
        h.state_mut().undo();
        h.run_steps(2);
        assert_eq!(
            layer_names(&h),
            ["Height", "Land", "Rivers", "Places"],
            "{what}"
        );
    }
}

#[test]
fn a_tap_on_a_selected_layer_makes_it_the_active_layer() {
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    swipe_right(&mut h, "Layer Rivers");
    let rivers = vector(&h, "Rivers");
    assert_eq!(layer_list(&h).picked, [rivers]);
    // A `tap` lasts as long as a hold, and a hold clears the selection.
    quick_tap(&mut h, "Layer Land");
    let land = vector(&h, "Land");
    assert_eq!(h.state().selected_layer, Some(LayerRef::Vector(land)));
    assert_eq!(layer_list(&h).picked, [rivers]);
}

/// Writes a 16-bit greyscale PNG with a slope from west to east.
fn heightmap_file(name: &str, width: u32, height: u32) -> std::path::PathBuf {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/app/test-import");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let level = |x: u32, _| image::Luma([(x * 65535 / width) as u16]);
    let image = image::ImageBuffer::<image::Luma<u16>, _>::from_fn(width, height, level);
    image.save(&path).unwrap();
    path
}

#[test]
fn the_height_panel_asks_for_a_heightmap_file() {
    for size in BOARDS {
        let mut h = painted_pad(size);
        // iOS has no file dialog of the desktop.
        h.state_mut().file_buttons = false;
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Height");
        check_controls(&h, &format!("{size:?}"));
        assert!(h.state().actions.is_empty());
        tap(&mut h, IMPORT_HEIGHTMAP);
        let actions = &h.state().actions;
        assert_eq!(actions, &[Action::ImportHeightmapDialog], "{size:?}");
    }
}

#[test]
fn the_height_panel_shows_the_warning_of_a_wrong_aspect_ratio() {
    let path = heightmap_file("pad-ratio.png", 300, 200);
    for size in BOARDS {
        // A world with no height layer has the import row in the menu of
        // the new layers. The import makes the Height layer and opens its
        // panel.
        let mut h = empty_pad(size);
        open_panel(&mut h, "Layers");
        assert!(control(&h, "Open Height").is_none());
        tap(&mut h, ADD_LAYER);
        check_controls(&h, &format!("{size:?} with the import row"));
        tap(&mut h, NEW_HEIGHTMAP);
        assert!(!h.state().pad.add, "{size:?}");
        assert_eq!(
            h.state_mut().actions.pop(),
            Some(Action::ImportHeightmapDialog)
        );
        assert!(h.query_by_label_contains("not 2:1").is_none());
        h.state_mut()
            .run_action(Action::ImportHeightmap(path.clone()));
        h.run_steps(3);
        assert!(h.state().import_note.as_ref().unwrap().warning);
        assert!(h.query_by_label_contains("not 2:1").is_some(), "{size:?}");
        check_controls(&h, &format!("{size:?} with the warning"));
    }
}

#[test]
fn the_import_row_is_off_while_an_import_runs() {
    let path = heightmap_file("pad-busy.png", 512, 256);
    let mut h = painted_pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Height");
    assert!(control(&h, IMPORT_HEIGHTMAP).is_some());
    // The worker gives one face in each frame.
    h.state_mut().globe.start_import(path);
    h.run_steps(2);
    assert!(h.state().globe.importing());
    assert!(control(&h, IMPORT_HEIGHTMAP).is_none());
    assert!(
        h.query_by_label_contains("Importing pad-busy.png")
            .is_some()
    );
    let start = std::time::Instant::now();
    while h.state().globe.busy() {
        assert!(start.elapsed().as_secs() < 30, "the import did not end");
        h.step();
    }
    h.run_steps(2);
    assert!(control(&h, IMPORT_HEIGHTMAP).is_some());
    assert!(h.query_by_label_contains("Imported pad-busy.png").is_some());
    assert!(!h.state().import_note.as_ref().unwrap().warning);
}

#[test]
fn the_note_of_an_import_shows_only_in_the_panel_of_its_layer_and_goes_away() {
    use vale_app::ui::pad::NOTE_TIME;
    let path = heightmap_file("pad-note.png", 512, 256);
    let mut h = painted_pad(BOARDS[0]);
    let rain = vale_app::ui::RasterSpec {
        name: "Rain".to_string(),
        unit: "mm".to_string(),
        min: 0.0,
        max: 4000.0,
        face_size: 64,
    };
    h.state_mut().add_raster(rain).unwrap();
    h.run_steps(2);
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Height");
    h.state_mut()
        .run_action(Action::ImportHeightmap(path.clone()));
    let start = std::time::Instant::now();
    while h.state().globe.busy() {
        assert!(start.elapsed().as_secs() < 30, "the import did not end");
        h.step();
    }
    h.run_steps(2);
    let note = |h: &Pad| h.query_by_label_contains("Imported pad-note.png").is_some();
    assert!(note(&h));
    // The panel of another raster layer does not show the note.
    tap(&mut h, "Back to Layers");
    tap(&mut h, "Open Rain");
    assert!(!note(&h));
    // The note went away when its panel closed.
    assert_eq!(h.state().import_note, None);
    tap(&mut h, "Back to Layers");
    tap(&mut h, "Open Height");
    assert!(!note(&h));

    // A note with no warning goes away after a few seconds, and a warning
    // stays while its panel is open.
    for warning in [false, true] {
        let text = format!("note {warning}");
        let height = h.state().doc.project.rasters()[0].id;
        let mut made = vale_app::ui::Note::new(text.clone(), warning, Some(height));
        h.state_mut().import_note = Some(made.clone());
        h.run_steps(2);
        assert!(h.query_by_label(&text).is_some(), "{warning}");
        let (time, pass) = h.state().import_note.as_ref().unwrap().shown.unwrap();
        made.shown = Some((time - NOTE_TIME, pass));
        made.last_pass = h.state().import_note.as_ref().unwrap().last_pass;
        h.state_mut().import_note = Some(made);
        h.run_steps(2);
        assert_eq!(h.query_by_label(&text).is_some(), warning);
    }
}

/// The layout with the open panel of the Height layer of a small heightmap.
fn height_pad(size: (f32, f32)) -> Pad {
    let mut h = empty_pad(size);
    h.state_mut().globe.set_face_size(64);
    h.state_mut().add_height();
    h.state_mut()
        .globe
        .map
        .set(0, 0, 0, Elevation::default().level(100.0));
    h.run_steps(2);
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Height");
    scroll_to_control(&mut h, EXPORT_GEOTIFF);
    h
}

#[test]
fn the_height_panel_asks_for_the_file_of_an_export() {
    for size in BOARDS {
        let mut h = height_pad(size);
        check_controls(&h, &format!("{size:?}"));
        // The row is below the import row, and the two rows are in the panel.
        let import = control(&h, IMPORT_HEIGHTMAP).unwrap();
        let export = control(&h, EXPORT_GEOTIFF).unwrap();
        assert!(export.top() >= import.bottom(), "{size:?}");
        let card = panel(&h, Panel::Layers).unwrap();
        assert!(card.contains_rect(export), "{size:?}: {export:?}");
        assert!(h.state().actions.is_empty());
        tap(&mut h, EXPORT_GEOTIFF);
        let actions = &h.state().actions;
        assert_eq!(actions, &[Action::ExportHeightmapDialog], "{size:?}");
    }
}

#[test]
fn a_world_with_no_raster_layer_has_no_export_row() {
    for size in BOARDS {
        let mut h = empty_pad(size);
        open_panel(&mut h, "Layers");
        assert!(control(&h, IMPORT_HEIGHTMAP).is_none(), "{size:?}");
        assert!(control(&h, EXPORT_GEOTIFF).is_none(), "{size:?}");
        assert!(h.query_by_label(EXPORT_GEOTIFF).is_none(), "{size:?}");
    }
}

#[test]
fn the_height_panel_shows_the_note_of_an_export_below_the_row() {
    let dir = tempfile::tempdir().unwrap();
    for size in BOARDS {
        let mut h = height_pad(size);
        let path = dir.path().join("Terra.tif");
        h.state_mut().run_action(Action::ExportHeightmap(path));
        h.run_steps(3);
        assert!(!h.state().export_note.as_ref().unwrap().warning);
        let note = h.get_by_label("Exported Terra.tif (256 × 128)").rect();
        let row = control(&h, EXPORT_GEOTIFF).unwrap();
        assert!(note.top() >= row.bottom() - 0.5, "{size:?}: {note:?}");
        assert!(note.left() >= row.left() && note.right() <= row.right() + 0.5);
        check_controls(&h, &format!("{size:?} with the note"));

        // A folder is in the place of the file.
        let path = dir.path().to_path_buf();
        h.state_mut().run_action(Action::ExportHeightmap(path));
        h.run_steps(3);
        assert!(h.state().export_note.as_ref().unwrap().warning);
        assert!(h.query_by_label_contains("Exported").is_none());
        assert!(h.query_by_label_contains("cannot write").is_some());
        // The panel grows with the text, or it scrolls.
        let card = panel(&h, Panel::Layers).unwrap();
        let screen = h.state().pad.rects.unwrap().screen;
        assert!(screen.contains_rect(card), "{size:?}: {card:?}");
    }
}

/// A named pipe holds the worker until the test opens the pipe.
#[cfg(unix)]
#[test]
fn the_export_row_is_off_and_shows_the_progress_while_an_export_runs() {
    let dir = tempfile::tempdir().unwrap();
    let pipe = dir.path().join("Terra.tif");
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.unwrap().success());

    let mut h = height_pad(BOARDS[0]);
    h.state_mut().headless = false;
    h.state_mut()
        .run_action(Action::ExportHeightmap(pipe.clone()));
    h.run_steps(2);
    assert!(h.state().globe.exporting());
    assert!(control(&h, EXPORT_GEOTIFF).is_none());
    // The brush and the import stay on.
    assert!(control(&h, IMPORT_HEIGHTMAP).is_some());
    let progress = h.get_by_label("Exporting Terra.tif: 0%").rect();
    let import = control(&h, IMPORT_HEIGHTMAP).unwrap();
    assert!(progress.top() >= import.bottom() + 40.0, "{progress:?}");

    // The worker cannot write a GeoTIFF to a pipe, so the export fails.
    drop(std::fs::File::open(&pipe).unwrap());
    let start = std::time::Instant::now();
    while h.state().globe.exporting() {
        assert!(start.elapsed().as_secs() < 30, "the export did not end");
        h.step();
    }
    h.run_steps(2);
    assert!(control(&h, EXPORT_GEOTIFF).is_some());
    assert!(h.query_by_label_contains("Exporting").is_none());
    assert!(h.state().export_note.is_some());
}

#[test]
fn a_finger_hits_each_control_at_the_first_try() {
    let mut h = pad(BOARDS[0]);
    for (name, mode) in [
        ("Lower", Mode::Lower),
        ("Smooth", Mode::Smooth),
        ("Flatten", Mode::Flatten),
        ("Paint", Mode::Paint),
        ("Raise", Mode::Raise),
    ] {
        choose_mode(&mut h, name);
        assert_eq!(h.state().globe.tool, Tool::Brush);
        assert_eq!(h.state().globe.brush.mode, mode);
    }
    choose_mode(&mut h, "Carve");
    assert_eq!(h.state().globe.brush.mode, Mode::Carve);

    for (name, which) in [
        ("Layers", Panel::Layers),
        (select::ATTRIBUTES, Panel::Attributes),
        ("Brush settings", Panel::Brush),
    ] {
        if which == Panel::Brush {
            tap(&mut h, name);
        } else {
            open_panel(&mut h, name);
        }
        assert!(h.state().pad.is_open(which), "{name}");
    }
    // Each panel stays.
    assert!(h.state().pad.is_open(Panel::Layers));

    // A touch at the top of a slider sets its largest value.
    h.state_mut().globe.brush.strength_m = 3000.0;
    h.state_mut().globe.brush.hardness = 0.6;
    for (name, at) in [(STRIP_STRENGTH, 0.0), ("Brush hardness", 1.0)] {
        let rect = control(&h, name).unwrap();
        let (from, to) = if at == 0.0 {
            (rect.center(), rect.center_top())
        } else {
            (rect.center(), rect.right_center())
        };
        drag(&mut h, from, to, None);
    }
    let most = *h.state().globe.brush.strength_limits().end();
    assert_eq!(h.state().globe.brush.strength_m, most);
    assert_eq!(h.state().globe.brush.hardness, 1.0);
    let size = h.state().globe.brush.size_points;
    let rect = control(&h, STRIP_SIZE).unwrap();
    drag(&mut h, rect.center(), rect.center_bottom(), None);
    assert!(h.state().globe.brush.size_points < size);

    // The Move tool has no context strip, and the Brush panel stays.
    quick_tap(&mut h, "Pan");
    assert_eq!(h.state().globe.tool, Tool::Pan);
    assert!(control(&h, "Brush settings").is_none());
    assert!(h.state().pad.is_open(Panel::Brush));

    tap(&mut h, "Atlas");
    assert_eq!(h.state().workspace, Workspace::Atlas);
}

#[test]
fn the_brush_size_uses_the_radius_and_the_units_of_the_world() {
    let mut h = pad(BOARDS[0]);
    let km = |h: &Pad| {
        let globe = &h.state().globe;
        let world_km = h.state().doc.project.world.radius_km;
        globe.brush.radius_km(globe.radius(), world_km)
    };
    let earth = km(&h);
    assert_eq!(
        brush_size_text(h.state()),
        format!("{} km", three_significant(earth))
    );

    // The brush covers the same angle on a small world, and thus less ground.
    h.state_mut().doc.set_radius_km(200.0);
    h.run_steps(2);
    let small = km(&h);
    assert!((small - earth * 200.0 / 6371.0).abs() < 1e-9);
    assert_eq!(h.state().globe.world_km, 200.0);
    assert_eq!(
        brush_size_text(h.state()),
        format!("{} km", three_significant(small))
    );

    // The slider reaches the same angles on each world.
    let globe = &h.state().globe;
    let range = globe.brush.radius_km_range(globe.radius(), 200.0);
    let earth_range = globe.brush.radius_km_range(globe.radius(), 6371.0);
    assert!((range.end() / earth_range.end() - 200.0 / 6371.0).abs() < 1e-12);

    h.state_mut().doc.project.world.units = Units::Imperial;
    h.run_steps(2);
    let miles = small / 1.609_344;
    assert_eq!(
        brush_size_text(h.state()),
        format!("{} mi", three_significant(miles))
    );
}

/// The names of the tool cells of the tool strip that are on, from the
/// top. The tool column also holds the controls of the tool.
fn strip(h: &Pad) -> Vec<String> {
    use vale_app::ui::pad::atlas::{FRAME_TOOL, MOVE, VERTEX};
    let names = [
        SCULPT,
        TERRAIN,
        VECTOR,
        select::TOOL,
        "Pan",
        MEASURE,
        FRAME_TOOL,
        VERTEX,
        MOVE,
    ];
    let tools = h.state().pad.rects.unwrap().tools;
    let controls = h.state().pad.controls.iter();
    let cells =
        controls.filter(|c| tools.contains_rect(c.rect) && names.contains(&c.name.as_str()));
    cells.map(|c| c.name.clone()).collect()
}

#[test]
fn the_tool_strip_has_six_cells_on_each_screen() {
    for (size, safe) in measure_screens() {
        let what = format!("{size:?}");
        let mut h = safe_pad(size, safe);
        let rects = h.state().pad.rects.unwrap();
        // The landscape iPhone is too short for the column, so the column
        // scrolls.
        let full = size.1 > 400.0;
        assert_eq!(rects.tool_cells, TOOLS, "{what}");
        if rects.row {
            // On a compact screen, the strip is a row inside the margins,
            // with the cells on the columns of the grid.
            let width = size.0 - safe[1] - safe[3] - 32.0;
            assert_eq!(rects.tools.width(), width, "{what}");
            let grid = rects.grid.unwrap();
            assert_eq!(grid.columns, TOOLS, "{what}");
            let sculpt = control(&h, SCULPT).unwrap();
            assert_eq!(sculpt.left(), grid.cell_left(0), "{what}");
            assert_eq!(sculpt.size(), vec2(44.0, 44.0), "{what}");
        } else if rects.rail {
            // The rail stands at the right inset, with the six tools at
            // its bottom, on the line of the bottom band.
            let inset = rects.inset;
            assert_eq!(rects.tools.right(), size.0 - safe[1] - inset, "{what}");
            assert_eq!(rects.tools.bottom(), size.1 - inset, "{what}");
            let cells = (size.1 - safe[2].max(20.0)).min(size.1 - inset - 6.0);
            assert_eq!(rects.tools_content().bottom(), cells + 6.0, "{what}");
            let top = cells - 6.0 * 44.0;
            assert_eq!(control(&h, SCULPT).unwrap().top(), top, "{what}");
        } else {
            // The tool column has the six tools at its top, and below them
            // the controls of the tool.
            let top = rects.tools.top() + 6.0;
            assert_eq!(control(&h, SCULPT).unwrap().top(), top, "{what}");
            assert!(rects.column_content > 12.0 + 6.0 * 44.0, "{what}");
            let scrolls = rects.column_content > rects.tools.height() + 0.5;
            assert_eq!(scrolls, !full, "{what}");
        }
        let screen = Rect::from_min_size(Pos2::ZERO, size.into());
        assert!(screen.contains_rect(rects.tools), "{what}");
        // The cells that are on show in this order.
        let shows = |h: &Pad, cells: &[&str]| {
            let strip = strip(h);
            if full {
                assert_eq!(strip, cells, "{what}");
            } else {
                assert!(
                    cells.windows(strip.len()).any(|w| w == strip),
                    "{what}: {strip:?}"
                );
            }
        };
        // With a raster layer, the Vector cell is off.
        shows(&h, &[SCULPT, TERRAIN, select::TOOL, "Pan", MEASURE]);
        assert!(disabled(&h, VECTOR), "{what}");
        check_controls(&h, &what);
        check_safe(&h, size, safe, &what);
        // With a vector layer, the brush cells are off.
        let rivers = vector(&h, "Rivers");
        h.state_mut().select(Some(LayerRef::Vector(rivers)));
        h.run_steps(2);
        shows(&h, &[VECTOR, select::TOOL, "Pan", MEASURE]);
        assert!(disabled(&h, SCULPT) && disabled(&h, TERRAIN), "{what}");
        check_controls(&h, &format!("{what} with a line layer"));
        check_safe(&h, size, safe, &what);
        for card in cards(&h) {
            assert!(screen.contains_rect(card), "{what}: {card:?}");
        }
        scroll_strip_to(&mut h, MEASURE);
        assert!(strip(&h).contains(&MEASURE.to_string()), "{what}");
    }
}

#[test]
fn the_small_ipads_show_the_sliders_in_the_tool_column() {
    // The small iPads in landscape have less room for the sliders.
    for (size, track) in [
        ((1133.0, 744.0), 101.5),
        ((744.0, 1133.0), 120.0),
        ((1024.0, 768.0), 113.5),
        ((768.0, 1024.0), 120.0),
    ] {
        let what = format!("{size:?}");
        let h = pad(size);
        let rects = h.state().pad.rects.unwrap();
        assert_eq!(rects.brush_card, BrushCard::Full(track), "{what}");
        assert_eq!(rects.tools.height(), rects.column_content, "{what}");
        for name in [STRIP_SIZE, STRIP_STRENGTH, "Brush settings"] {
            let rect = control(&h, name).unwrap_or_else(|| panic!("{what}: {name}"));
            assert!(rects.tools.contains_rect(rect), "{what}: {name}");
        }
        // The value is above the track, and the name is below it.
        assert_eq!(
            control(&h, STRIP_SIZE).unwrap().height(),
            track + 44.0,
            "{what}"
        );
        check_controls(&h, &what);
    }
}

#[test]
fn a_tap_on_the_brush_cell_chooses_the_brush_in_its_mode() {
    let mut h = pad(BOARDS[0]);
    h.state_mut().globe.brush.mode = Mode::Erode;
    quick_tap(&mut h, "Pan");
    assert_eq!(h.state().globe.tool, Tool::Pan);
    assert_eq!(toggled(&h, TERRAIN), Some(false));
    assert_eq!(face(&h, ModeGroup::Terrain), "Erode");
    assert_eq!(face(&h, ModeGroup::Sculpt), "Raise");
    quick_tap(&mut h, TERRAIN);
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Erode)
    );
    assert_eq!(s.pad.flyouts.open, None);
    assert_eq!(toggled(&h, TERRAIN), Some(true));
    assert_eq!(toggled(&h, SCULPT), Some(false));
}

/// The label of the cell of a group.
fn face(h: &Pad, group: ModeGroup) -> &'static str {
    let i = ModeGroup::ALL.iter().position(|g| *g == group).unwrap();
    h.state().pad.brush_faces[i].unwrap().0
}

#[test]
fn each_brush_cell_remembers_the_last_mode_of_its_group() {
    let mut h = pad(BOARDS[0]);
    choose_mode(&mut h, "Push");
    choose_mode(&mut h, "Erode");
    assert_eq!(face(&h, ModeGroup::Sculpt), "Push");
    assert_eq!(face(&h, ModeGroup::Terrain), "Erode");
    assert_eq!(toggled(&h, TERRAIN), Some(true));
    assert_eq!(toggled(&h, SCULPT), Some(false));
    quick_tap(&mut h, SCULPT);
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Push)
    );
    assert_eq!(s.pad.flyouts.open, None);
    assert_eq!(toggled(&h, SCULPT), Some(true));
    assert_eq!(toggled(&h, TERRAIN), Some(false));
    quick_tap(&mut h, TERRAIN);
    assert_eq!(h.state().globe.brush.mode, Mode::Erode);
    assert_eq!(face(&h, ModeGroup::Sculpt), "Push");
    // After the Move tool, each cell keeps its mode.
    quick_tap(&mut h, "Pan");
    quick_tap(&mut h, SCULPT);
    assert_eq!(h.state().globe.brush.mode, Mode::Push);
}

#[test]
fn each_flyout_lists_the_modes_of_its_group_and_fits_on_each_screen() {
    for (size, safe) in measure_screens() {
        let mut h = safe_pad(size, safe);
        let screen = Rect::from_min_size(Pos2::ZERO, size.into());
        for group in ModeGroup::ALL {
            let what = format!("{size:?} {}", group.name());
            open_group(&mut h, group);
            let flyout = h.state().pad.flyouts.rect.unwrap();
            assert!(screen.contains_rect(flyout), "{what}: {flyout:?}");
            let cell = control(&h, group.name()).unwrap();
            let rects = h.state().pad.rects.unwrap();
            let tools = rects.tools;
            if rects.row {
                // In the row layout, the flyout is above the card of the
                // rows.
                let bar = rects.bar.unwrap();
                assert_eq!(flyout.bottom(), bar.top() - 12.0, "{what}");
                assert!(flyout.top() >= rects.column_top, "{what}");
            } else if rects.rail {
                // The flyout of a cell of the rail is at its left.
                assert_eq!(flyout.right(), tools.left() - 12.0, "{what}");
                assert!(flyout.top() <= cell.top(), "{what}");
            } else {
                assert_eq!(flyout.left(), tools.right() + 12.0, "{what}");
                assert!(flyout.top() <= cell.top(), "{what}");
            }
            for name in all_modes() {
                let mine = group.modes().iter().any(|(mode, ..)| *mode == name);
                assert!(mine || control(&h, name).is_none(), "{what}: {name}");
            }
            check_controls(&h, &what);
            check_safe(&h, size, safe, &what);
            // A flyout that is shorter than its rows scrolls to each row.
            for (name, ..) in group.modes() {
                for _ in 0..4 {
                    if control(&h, name).is_some() {
                        break;
                    }
                    let from = flyout.center();
                    drag(&mut h, from, from - vec2(0.0, 0.4 * flyout.height()), None);
                }
                let row = control(&h, name).unwrap_or_else(|| panic!("{what}: {name}"));
                assert!(flyout.contains_rect(row), "{what}: {name}");
            }
            quick_tap(&mut h, group.name());
            assert_eq!(h.state().pad.flyouts.open, None, "{what}");
        }
    }
}

/// Holds a finger on a control until a flyout opens, and lifts it.
fn hold_cell(h: &mut Pad, name: &str) {
    let pos = control(h, name).unwrap().center();
    touch(h, egui::TouchPhase::Start, pos, None);
    for _ in 0..200 {
        h.step();
        if h.state().pad.flyouts.open.is_some() {
            break;
        }
    }
    touch(h, egui::TouchPhase::End, pos, None);
    h.run_steps(3);
}

#[test]
fn a_hold_or_a_second_tap_on_the_brush_cell_opens_the_flyout() {
    let mut h = pad(BOARDS[0]);
    let tools = h.state().pad.rects.unwrap().tools;
    quick_tap(&mut h, "Pan");
    // A hold opens the flyout, and the end of the hold is not a tap.
    for group in ModeGroup::ALL {
        let name = group.name();
        hold_cell(&mut h, name);
        assert_eq!(
            h.state().pad.flyouts.open,
            Some(Flyout::Brush(group)),
            "{name}"
        );
        assert_eq!(h.state().globe.tool, Tool::Pan, "{name}");
        let flyout = h.state().pad.flyouts.rect.unwrap();
        let cell = control(&h, name).unwrap();
        // The list starts at the top of its cell. A list that would pass
        // the bottom of the screen moves up, and it stays beside its cell.
        assert_eq!(flyout.left(), tools.right() + 12.0);
        assert!(flyout.top() <= cell.top() && flyout.bottom() >= cell.bottom());
        if group == ModeGroup::Sculpt {
            assert_eq!(flyout.top(), cell.top());
        }
        // A list taller than the screen scrolls to its last rows.
        for (mode, ..) in group.modes() {
            scroll_flyout_to(&mut h, mode);
            let row = control(&h, mode).unwrap();
            assert!(flyout.contains_rect(row), "{mode}");
        }
        assert_eq!(strip(&h), [SCULPT, TERRAIN, select::TOOL, "Pan", MEASURE]);
        check_controls(&h, &format!("the flyout of {name}"));

        // A press outside closes the flyout and changes nothing.
        let outside = flyout.right_bottom() + vec2(40.0, 40.0);
        finger_tap(&mut h, outside);
        let s = h.state();
        assert!(s.pad.flyouts.open.is_none() && s.pad.flyouts.rect.is_none());
        assert!(control(&h, "Weather").is_none());
        assert_eq!(s.globe.tool, Tool::Pan);
    }

    // The first tap chooses the brush, the second tap opens the flyout,
    // and a third tap closes it.
    quick_tap(&mut h, SCULPT);
    assert!(h.state().globe.brushing() && h.state().pad.flyouts.open.is_none());
    quick_tap(&mut h, SCULPT);
    assert_eq!(
        h.state().pad.flyouts.open,
        Some(Flyout::Brush(ModeGroup::Sculpt))
    );
    quick_tap(&mut h, SCULPT);
    assert_eq!(h.state().pad.flyouts.open, None);

    // A tap on the other cell chooses its mode and closes the flyout.
    quick_tap(&mut h, SCULPT);
    quick_tap(&mut h, TERRAIN);
    assert_eq!(h.state().globe.brush.mode, Mode::Carve);
    assert_eq!(h.state().pad.flyouts.open, None);

    // A hold while the brush is the tool opens the flyout too.
    hold_cell(&mut h, TERRAIN);
    assert_eq!(
        h.state().pad.flyouts.open,
        Some(Flyout::Brush(ModeGroup::Terrain))
    );
    // A tap on another control closes it.
    open_panel(&mut h, "Layers");
    assert!(h.state().pad.flyouts.open.is_none() && h.state().pad.is_open(Panel::Layers));

    // The flyout opens while the Brush panel is open.
    tap(&mut h, "Brush settings");
    open_modes(&mut h);
    assert!(h.state().pad.flyouts.rect.is_some());
    assert!(h.state().pad.is_open(Panel::Brush));
}

#[test]
fn a_mode_of_the_flyout_sets_the_mode_and_the_face_of_the_cell() {
    let mut h = pad(BOARDS[0]);
    for group in ModeGroup::ALL {
        for &(name, icon, mode) in group.modes() {
            // A row of the flyout also chooses the brush.
            quick_tap(&mut h, "Pan");
            choose_mode(&mut h, name);
            let s = h.state();
            assert_eq!((s.globe.tool, s.globe.brush.mode), (Tool::Brush, mode));
            assert!(
                s.pad.flyouts.open.is_none() && s.pad.flyouts.rect.is_none(),
                "{name}"
            );
            let i = ModeGroup::ALL.iter().position(|g| *g == group).unwrap();
            assert_eq!(s.pad.brush_faces[i], Some((name, icon)), "{name}");
            assert_eq!(toggled(&h, group.name()), Some(true), "{name}");
        }
    }

    // The Brush panel has the angle in the Weather mode only.
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush angle value").is_none());
    choose_mode(&mut h, "Weather");
    assert_eq!(h.state().globe.brush.mode, Mode::Weather);
    assert!(h.state().pad.is_open(Panel::Brush));
    type_value(&mut h, "Brush angle", "30");
    assert!((h.state().globe.brush.talus_deg - 20.0).abs() < 1e-9);
    step(&mut h, "Brush angle", false);
    assert!((h.state().globe.brush.talus_deg - 10.0).abs() < 1e-9);
}

#[test]
fn the_terrace_mode_is_in_the_terrain_cell_and_has_a_step() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush step").is_none());
    choose_mode(&mut h, "Terrace");
    assert_eq!(h.state().globe.brush.mode, Mode::Terrace);
    assert!(control(&h, "Brush step").is_some());
    assert!(control(&h, "Brush strength").is_none());
}

#[test]
fn the_shape_mode_is_in_the_terrain_cell_and_has_a_shape() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush shape").is_none());
    open_group(&mut h, group_of("Shape"));
    screenshot::save(&mut h, "pad-terrain-modes");
    tap(&mut h, "Shape");
    assert_eq!(h.state().globe.brush.mode, Mode::Shape);
    assert!(control(&h, "Brush shape").is_some());
    assert!(control(&h, "Brush strength").is_none());
    check_controls(&h, "the Shape mode");
    screenshot::save(&mut h, "pad-shape");
}

#[test]
fn the_seamounts_mode_is_in_the_terrain_cell_and_has_its_sliders() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush density").is_none());
    choose_mode(&mut h, "Seamounts");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Seamounts)
    );
    assert_eq!(toggled(&h, TERRAIN), Some(true));
    let brush = s.globe.brush;
    assert_eq!(
        (
            brush.seamount_density,
            brush.seamount_height_m,
            brush.seamount_age_myr
        ),
        (50.0, 400.0, 60.0)
    );
    // The strip has Size and Density.
    assert!(control(&h, "Strip size").is_some());
    assert!(control(&h, "Strip density").is_some());
    assert!(control(&h, "Strip height").is_none());
    // The panel has the size, the hardness, the flow, the height, the
    // density, the age, and the seed.
    for row in [
        "Brush size",
        "Brush hardness",
        "Brush flow",
        "Brush strength",
        "Brush density",
        "Brush age",
    ] {
        assert!(control(&h, row).is_some(), "{row}");
    }
    let label = vale_app::ui::pad::slider_label(Mode::Seamounts, vale_app::strip::Slider::Strength);
    assert_eq!(label, "Height");
    let note = vale_app::ui::pad::SEAMOUNT_DENSITY_NOTE;
    assert!(h.query_by_label(note).is_some());
    // A typed value past an end gives the end.
    for (row, text, value) in [
        ("Brush density", "0", 1.0),
        ("Brush density", "9000", 500.0),
        ("Brush strength", "10", 50.0),
        ("Brush strength", "9000", 3000.0),
        ("Brush age", "-5", 0.0),
        ("Brush age", "120", 120.0),
        ("Brush age", "900", 200.0),
    ] {
        type_value(&mut h, row, text);
        let brush = h.state().globe.brush;
        let got = match row {
            "Brush density" => brush.seamount_density,
            "Brush age" => brush.seamount_age_myr,
            _ => brush.seamount_height_m,
        };
        assert!((got - value).abs() < 1e-6, "{row} {text}: {got}");
    }
    // The height and the age do not change the other modes.
    assert_eq!(h.state().globe.brush.strength_m, 1500.0);
    assert_eq!(
        h.state().globe.brush.basin_age,
        BrushSettings::default().basin_age
    );
    // The seed stepper sets the seed of the world.
    let seed = h.state().doc.project.world.seed;
    step(&mut h, "Brush seed", true);
    assert_eq!(h.state().doc.project.world.seed, seed + 1);
    check_controls(&h, "the Seamounts mode");
    screenshot::save(&mut h, "pad-seamounts");
}

#[test]
fn the_seamounts_mode_fits_on_the_smallest_ipad() {
    let mut h = pad((1133.0, 744.0));
    open_group(&mut h, ModeGroup::Terrain);
    let menu = h.state().pad.flyouts.rect.unwrap();
    let screen = h.state().pad.rects.unwrap().screen;
    assert!(screen.contains_rect(menu), "{menu:?}");
    // The flyout scrolls to its last row.
    let from = menu.center();
    drag(&mut h, from, from - vec2(0.0, menu.height()), None);
    let row = control(&h, "Seamounts").unwrap();
    assert!(menu.contains_rect(row), "{row:?}");
    screenshot::save(&mut h, "pad-seamounts-modes-744");
    tap(&mut h, "Seamounts");
    assert_eq!(h.state().globe.brush.mode, Mode::Seamounts);
    tap(&mut h, "Brush settings");
    let (_, panel) = h.state().pad.panels[0];
    assert!(screen.contains_rect(panel), "{panel:?}");
    check_controls(&h, "744 high with the Seamounts panel");
    screenshot::save(&mut h, "pad-seamounts-744");
}

#[test]
fn the_margin_mode_is_in_the_terrain_cell_and_has_its_settings() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush shelf depth value").is_none());
    choose_mode(&mut h, "Margin");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Margin)
    );
    assert_eq!(toggled(&h, TERRAIN), Some(true));
    let brush = s.globe.brush;
    assert_eq!(brush.margin_shelf_m, -130.0);
    // The strip has Size and Flow.
    assert!(control(&h, "Strip size").is_some());
    assert!(control(&h, "Strip flow").is_some());
    // The panel has the size, the hardness, the flow, the shelf depth, the
    // seed, the erosion, and the branching, and no shelf width, no
    // strength, no side, no wind, and no Apply.
    assert!(
        h.query_by_label(vale_app::ui::panels::MARGIN_HINT)
            .is_some()
    );
    for row in [
        "Brush size",
        "Brush hardness",
        "Brush flow",
        "Brush shelf depth value",
        "Brush seed value",
        "Brush erosion",
        "Brush branching",
    ] {
        assert!(control(&h, row).is_some(), "{row}");
    }
    for row in [
        "Brush shelf width value",
        "Brush strength",
        "Brush side left",
        "Brush side right",
        "Brush wind",
        "Brush rain shadow",
        "Apply",
        "Discard",
    ] {
        assert!(control(&h, row).is_none(), "{row}");
    }
    // A typed value past an end gives the end.
    for (text, value) in [("-9000", -1000.0), ("0", -20.0), ("-200", -200.0)] {
        type_value(&mut h, "Brush shelf depth", text);
        let got = h.state().globe.brush.margin_shelf_m;
        assert!((got - value).abs() < 1e-6, "{text}: {got}");
    }
    step(&mut h, "Brush shelf depth", true);
    assert_eq!(h.state().globe.brush.margin_shelf_m, -190.0);
    // The seed stepper sets the seed of the world.
    let seed = h.state().doc.project.world.seed;
    step(&mut h, "Brush seed", true);
    assert_eq!(h.state().doc.project.world.seed, seed + 1);
    check_controls(&h, "the Margin mode");
    screenshot::save(&mut h, "pad-margin");
}

#[test]
fn the_margin_mode_fits_on_the_smallest_ipad() {
    let mut h = pad((1133.0, 744.0));
    open_group(&mut h, ModeGroup::Terrain);
    let menu = h.state().pad.flyouts.rect.unwrap();
    let screen = h.state().pad.rects.unwrap().screen;
    assert!(screen.contains_rect(menu), "{menu:?}");
    // The flyout scrolls to its last row.
    let from = menu.center();
    drag(&mut h, from, from - vec2(0.0, menu.height()), None);
    let row = control(&h, "Margin").unwrap();
    assert!(menu.contains_rect(row), "{row:?}");
    tap(&mut h, "Margin");
    assert_eq!(h.state().globe.brush.mode, Mode::Margin);
    tap(&mut h, "Brush settings");
    let (_, panel) = h.state().pad.panels[0];
    assert!(screen.contains_rect(panel), "{panel:?}");
    for row in [
        "Brush hardness",
        "Brush shelf depth value",
        "Brush seed value",
        "Brush erosion",
        "Brush branching",
    ] {
        let rect = control(&h, row).unwrap_or_else(|| panic!("no control `{row}`"));
        assert!(panel.contains_rect(rect), "{row}: {rect:?} in {panel:?}");
    }
    check_controls(&h, "744 high with the Margin panel");
    screenshot::save(&mut h, "pad-margin-744");
}

#[test]
fn the_terrain_cell_has_the_hotspot_track_mode_and_its_settings() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush plate speed value").is_none());
    choose_mode(&mut h, "Hotspot track");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Hotspot)
    );
    assert_eq!(toggled(&h, TERRAIN), Some(true));
    let brush = s.globe.brush;
    assert_eq!(
        (
            brush.hotspot_speed_mm,
            brush.hotspot_height_m,
            brush.hotspot_reefs,
            brush.hotspot_age_progression
        ),
        (90.0, 4000.0, false, true)
    );
    // The strip has Size and Height.
    assert!(control(&h, "Strip size").is_some());
    assert!(control(&h, "Strip height").is_some());
    let label = vale_app::ui::pad::slider_label(Mode::Hotspot, vale_app::strip::Slider::Strength);
    assert_eq!(label, "Height");
    // The panel has the size, the flow, the height, the spacing, the age
    // progression, the plate speed, the reefs, the seed, the erosion, and
    // the branching, and no age, no hardness, no lock, no wind, and no
    // Apply before the stroke.
    let hint = vale_app::ui::panels::HOTSPOT_HINT;
    assert!(h.query_by_label(hint).is_some());
    assert!(h.query_by_label("11 Myr for each 1,000 km").is_some());
    for row in [
        "Brush size",
        "Brush flow",
        "Brush strength",
        "Brush spacing",
        "Brush age progression",
        "Brush plate speed value",
        "Brush reefs",
        "Brush seed value",
        "Brush erosion",
        "Brush branching",
    ] {
        assert!(control(&h, row).is_some(), "{row}");
    }
    for row in [
        "Brush age",
        "Brush hardness",
        "Lock size",
        "Brush wind",
        "Brush rain shadow",
        "Apply",
        "Discard",
    ] {
        assert!(control(&h, row).is_none(), "{row}");
    }
    // A typed value past an end gives the end. The height can be below sea
    // level.
    for (row, text, value) in [
        ("Brush plate speed", "1", 10.0),
        ("Brush plate speed", "900", 200.0),
        ("Brush plate speed", "50", 50.0),
        ("Brush strength", "-90000", -4000.0),
        ("Brush strength", "-1500", -1500.0),
        ("Brush strength", "90000", 9000.0),
        ("Brush spacing", "9", 3.0),
        ("Brush spacing", "0.1", 0.5),
        ("Brush spacing", "1.5", 1.5),
    ] {
        type_value(&mut h, row, text);
        let brush = h.state().globe.brush;
        let got = match row {
            "Brush plate speed" => brush.hotspot_speed_mm,
            "Brush spacing" => brush.hotspot_spacing,
            _ => brush.hotspot_height_m,
        };
        assert!((got - value).abs() < 1e-6, "{row} {text}: {got}");
    }
    step(&mut h, "Brush plate speed", true);
    assert_eq!(h.state().globe.brush.hotspot_speed_mm, 51.0);
    // The height does not change the strength of the other modes.
    let strength = vale_app::globe::brush::BrushSettings::default().strength_m;
    assert_eq!(h.state().globe.brush.strength_m, strength);
    // The age follows the plate speed.
    h.run_steps(2);
    assert!(h.query_by_label("20 Myr for each 1,000 km").is_some());
    tap(&mut h, "Brush reefs");
    assert!(h.state().globe.brush.hotspot_reefs);
    // The seed stepper sets the seed of the world.
    let seed = h.state().doc.project.world.seed;
    step(&mut h, "Brush seed", true);
    assert_eq!(h.state().doc.project.world.seed, seed + 1);
    check_controls(&h, "the Hotspot track mode");
    screenshot::save(&mut h, "pad-hotspot");
}

#[test]
fn age_progression_switches_the_plate_speed_and_the_age_of_the_hotspot_track_mode() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Hotspot track");
    let progression = "Brush age progression";
    assert_eq!(toggled(&h, progression), Some(true));
    assert!(control(&h, "Brush plate speed value").is_some());
    assert!(h.query_by_label("11 Myr for each 1,000 km").is_some());
    assert!(control(&h, "Brush chain age value").is_none());
    screenshot::save(&mut h, "pad-hotspot-age-progression-on");
    tap(&mut h, progression);
    h.run_steps(2);
    assert!(!h.state().globe.brush.hotspot_age_progression);
    assert_eq!(toggled(&h, progression), Some(false));
    assert!(control(&h, "Brush plate speed value").is_none());
    assert!(h.query_by_label("11 Myr for each 1,000 km").is_none());
    assert!(control(&h, "Brush chain age value").is_some());
    assert!(control(&h, "Brush spacing").is_some());
    assert!(control(&h, "Brush reefs").is_some());
    // The age stepper takes a typed age in its limits.
    for (text, value) in [("900", 50.0), ("-5", 0.0), ("12", 12.0)] {
        type_value(&mut h, "Brush chain age", text);
        let age = h.state().globe.brush.hotspot_chain_age_myr;
        assert!((age - value).abs() < 1e-6, "{text}: {age}");
    }
    screenshot::save(&mut h, "pad-hotspot-age-progression-off");
    tap(&mut h, progression);
    h.run_steps(2);
    assert!(h.state().globe.brush.hotspot_age_progression);
    assert!(control(&h, "Brush plate speed value").is_some());
    assert!(control(&h, "Brush chain age value").is_none());
}

#[test]
fn the_hotspot_track_mode_fits_on_the_smallest_ipad() {
    for board in [(1133.0, 744.0), (1194.0, 834.0)] {
        let mut h = pad(board);
        open_group(&mut h, ModeGroup::Terrain);
        let menu = h.state().pad.flyouts.rect.unwrap();
        let screen = h.state().pad.rects.unwrap().screen;
        assert!(screen.contains_rect(menu), "{menu:?}");
        // The flyout scrolls to its last row.
        let from = menu.center();
        drag(&mut h, from, from - vec2(0.0, menu.height()), None);
        let row = control(&h, "Hotspot track").unwrap();
        assert!(menu.contains_rect(row), "{row:?}");
        tap(&mut h, "Hotspot track");
        assert_eq!(h.state().globe.brush.mode, Mode::Hotspot);
        tap(&mut h, "Brush settings");
        let (_, panel) = h.state().pad.panels[0];
        assert!(screen.contains_rect(panel), "{panel:?}");
        for row in [
            "Brush strength",
            "Brush plate speed value",
            "Brush reefs",
            "Brush seed value",
            "Brush erosion",
            "Brush branching",
        ] {
            let rect = control(&h, row).unwrap_or_else(|| panic!("no control `{row}`"));
            assert!(panel.contains_rect(rect), "{row}: {rect:?} in {panel:?}");
        }
        let name = format!("{} high with the Hotspot track panel", board.1);
        check_controls(&h, &name);
        screenshot::save(&mut h, &format!("pad-hotspot-{}", board.1));
    }
}

#[test]
fn the_terrain_cell_has_the_island_chain_mode_and_its_settings() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush land").is_none());
    choose_mode(&mut h, "Island chain");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::IslandChain)
    );
    assert_eq!(toggled(&h, TERRAIN), Some(true));
    let brush = s.globe.brush;
    assert_eq!(
        (brush.islands_height_m, brush.islands_land),
        (vale_terrain::ISLANDS_HEIGHT_M, vale_terrain::ISLANDS_LAND)
    );
    // The strip has Size and Height.
    assert!(control(&h, "Strip size").is_some());
    assert!(control(&h, "Strip height").is_some());
    let label =
        vale_app::ui::pad::slider_label(Mode::IslandChain, vale_app::strip::Slider::Strength);
    assert_eq!(label, "Height");
    // The panel has the size, the flow, the height, the land, the seed, the
    // erosion, and the branching, and no hardness, no lock, no wind, and no
    // Apply.
    let hint = vale_app::ui::panels::ISLAND_CHAIN_HINT;
    assert!(h.query_by_label(hint).is_some());
    for row in [
        "Brush size",
        "Brush flow",
        "Brush strength",
        "Brush land",
        "Brush seed value",
        "Brush erosion",
        "Brush branching",
    ] {
        assert!(control(&h, row).is_some(), "{row}");
    }
    for row in [
        "Brush hardness",
        "Lock size",
        "Brush wind",
        "Brush rain shadow",
        "Apply",
        "Discard",
    ] {
        assert!(control(&h, row).is_none(), "{row}");
    }
    // A typed value past an end gives the end.
    for (row, text, value) in [
        ("Brush strength", "10", 200.0),
        ("Brush strength", "90000", 6000.0),
        ("Brush strength", "1800", 1800.0),
        ("Brush land", "150", 1.0),
        ("Brush land", "30", 0.3),
    ] {
        type_value(&mut h, row, text);
        let brush = h.state().globe.brush;
        let got = match row {
            "Brush land" => brush.islands_land,
            _ => brush.islands_height_m,
        };
        assert!((got - value).abs() < 1e-6, "{row} {text}: {got}");
    }
    // The height does not change the other modes.
    let defaults = vale_app::globe::brush::BrushSettings::default();
    assert_eq!(h.state().globe.brush.strength_m, defaults.strength_m);
    assert_eq!(
        h.state().globe.brush.hotspot_height_m,
        defaults.hotspot_height_m
    );
    // The seed stepper sets the seed of the world.
    let seed = h.state().doc.project.world.seed;
    step(&mut h, "Brush seed", true);
    assert_eq!(h.state().doc.project.world.seed, seed + 1);
    check_controls(&h, "the Island chain mode");
    screenshot::save(&mut h, "pad-island-chain");
}

#[test]
fn the_island_chain_mode_fits_on_the_smallest_ipad() {
    for board in [(1133.0, 744.0), (1194.0, 834.0)] {
        let mut h = pad(board);
        open_group(&mut h, ModeGroup::Terrain);
        let menu = h.state().pad.flyouts.rect.unwrap();
        let screen = h.state().pad.rects.unwrap().screen;
        assert!(screen.contains_rect(menu), "{menu:?}");
        // The flyout scrolls to its last row.
        let from = menu.center();
        drag(&mut h, from, from - vec2(0.0, menu.height()), None);
        let row = control(&h, "Island chain").unwrap();
        assert!(menu.contains_rect(row), "{row:?}");
        tap(&mut h, "Island chain");
        assert_eq!(h.state().globe.brush.mode, Mode::IslandChain);
        tap(&mut h, "Brush settings");
        let (_, panel) = h.state().pad.panels[0];
        assert!(screen.contains_rect(panel), "{panel:?}");
        for row in [
            "Brush strength",
            "Brush land",
            "Brush seed value",
            "Brush erosion",
            "Brush branching",
        ] {
            let rect = control(&h, row).unwrap_or_else(|| panic!("no control `{row}`"));
            assert!(panel.contains_rect(rect), "{row}: {rect:?} in {panel:?}");
        }
        let name = format!("{} high with the Island chain panel", board.1);
        check_controls(&h, &name);
        screenshot::save(&mut h, &format!("pad-island-chain-{}", board.1));
    }
}

#[test]
fn the_plateau_mode_is_in_the_terrain_cell_and_has_its_sliders() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Plateau");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Plateau)
    );
    assert_eq!(toggled(&h, TERRAIN), Some(true));
    let brush = s.globe.brush;
    assert_eq!(
        (brush.plateau_height_m, brush.plateau_age_myr),
        (4000.0, 120.0)
    );
    // The strip has Size and Height.
    assert!(control(&h, "Strip size").is_some());
    assert!(control(&h, "Strip height").is_some());
    let label = vale_app::ui::pad::slider_label(Mode::Plateau, vale_app::strip::Slider::Strength);
    assert_eq!(label, "Height");
    // The panel has the size, the hardness, the flow, the height, the age,
    // and the seed.
    for row in [
        "Brush size",
        "Brush hardness",
        "Brush flow",
        "Brush strength",
        "Brush age",
        "Brush seed value",
    ] {
        assert!(control(&h, row).is_some(), "{row}");
    }
    for row in ["Brush density", "Brush erosion", "Apply"] {
        assert!(control(&h, row).is_none(), "{row}");
    }
    // A typed value past an end gives the end.
    for (row, text, value) in [
        ("Brush strength", "10", 500.0),
        ("Brush strength", "90000", 8000.0),
        ("Brush strength", "2500", 2500.0),
        ("Brush age", "-5", 0.0),
        ("Brush age", "900", 200.0),
        ("Brush age", "40", 40.0),
    ] {
        type_value(&mut h, row, text);
        let brush = h.state().globe.brush;
        let got = match row {
            "Brush age" => brush.plateau_age_myr,
            _ => brush.plateau_height_m,
        };
        assert!((got - value).abs() < 1e-6, "{row} {text}: {got}");
    }
    // The height and the age do not change the other modes.
    let defaults = BrushSettings::default();
    let brush = h.state().globe.brush;
    assert_eq!(brush.strength_m, defaults.strength_m);
    assert_eq!(brush.seamount_height_m, defaults.seamount_height_m);
    assert_eq!(brush.seamount_age_myr, defaults.seamount_age_myr);
    // The seed stepper sets the seed of the world.
    let seed = h.state().doc.project.world.seed;
    step(&mut h, "Brush seed", true);
    assert_eq!(h.state().doc.project.world.seed, seed + 1);
    check_controls(&h, "the Plateau mode");
    screenshot::save(&mut h, "pad-plateau");
}

#[test]
fn the_plateau_mode_fits_on_the_smallest_ipad() {
    for board in [(1133.0, 744.0), (1194.0, 834.0)] {
        let mut h = pad(board);
        open_group(&mut h, ModeGroup::Terrain);
        let menu = h.state().pad.flyouts.rect.unwrap();
        let screen = h.state().pad.rects.unwrap().screen;
        assert!(screen.contains_rect(menu), "{menu:?}");
        // The flyout scrolls to its last row.
        let from = menu.center();
        drag(&mut h, from, from - vec2(0.0, menu.height()), None);
        let row = control(&h, "Plateau").unwrap();
        assert!(menu.contains_rect(row), "{row:?}");
        screenshot::save(&mut h, &format!("pad-plateau-modes-{}", board.1));
        tap(&mut h, "Plateau");
        assert_eq!(h.state().globe.brush.mode, Mode::Plateau);
        tap(&mut h, "Brush settings");
        let (_, panel) = h.state().pad.panels[0];
        assert!(screen.contains_rect(panel), "{panel:?}");
        for row in ["Brush strength", "Brush age", "Brush seed value"] {
            let rect = control(&h, row).unwrap_or_else(|| panic!("no control `{row}`"));
            assert!(panel.contains_rect(rect), "{row}: {rect:?} in {panel:?}");
        }
        let name = format!("{} high with the Plateau panel", board.1);
        check_controls(&h, &name);
        screenshot::save(&mut h, &format!("pad-plateau-{}", board.1));
    }
}

#[test]
fn the_trench_mode_is_in_the_terrain_cell_and_has_its_settings() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush margin eroding").is_none());
    choose_mode(&mut h, "Trench");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Trench)
    );
    assert_eq!(toggled(&h, TERRAIN), Some(true));
    let brush = s.globe.brush;
    assert_eq!(brush.trench_depth_m, 2000.0);
    assert_eq!(brush.trench_age_myr, 100.0);
    assert_eq!(brush.trench_side, TrenchSide::Left);
    assert_eq!(brush.trench_margin, TrenchMargin::Accretionary);
    assert!(!brush.trench_arc);
    assert_eq!(brush.trench_dip_deg, 30.0);
    assert!(!brush.trench_back_arc);
    assert_eq!(brush.trench_far_side, FarSide::RemnantArc);
    assert_eq!(brush.trench_bend, 1.0);
    // The strip has Size and Depth.
    assert!(control(&h, "Strip size").is_some());
    assert!(control(&h, "Strip depth").is_some());
    assert!(
        h.query_by_label(vale_app::ui::panels::TRENCH_HINT)
            .is_some()
    );
    for row in [
        "Brush size",
        "Brush flow",
        "Brush strength",
        "Flip side",
        "Brush margin accretionary",
        "Brush margin eroding",
        "Brush age",
        "Brush bend",
        "Brush arc",
        "Brush seed value",
    ] {
        assert!(control(&h, row).is_some(), "{row}");
    }
    assert!(h.query_by_label("Outer rise 118 km").is_some());
    // A typed bend past an end gives the end.
    for (text, value) in [("-10", 0.0), ("500", 2.0), ("150", 1.5)] {
        type_value(&mut h, "Brush bend", text);
        let got = h.state().globe.brush.trench_bend;
        assert!((got - value).abs() < 1e-6, "{text}: {got}");
    }
    for row in [
        "Brush hardness",
        "Brush shelf depth value",
        "Brush erosion",
        "Brush dip value",
        "Brush back-arc",
        "Brush far side continent",
    ] {
        assert!(control(&h, row).is_none(), "{row}");
    }
    // A typed depth past an end gives the end.
    for (text, value) in [("10", 500.0), ("9000", 4000.0), ("3000", 3000.0)] {
        type_value(&mut h, "Brush strength", text);
        let got = h.state().globe.brush.trench_depth_m;
        assert!((got - value).abs() < 1e-6, "{text}: {got}");
    }
    // A typed age past an end gives the end, and a smaller age gives a
    // narrower bend.
    for (text, value) in [("-5", 0.0), ("900", 200.0), ("50", 50.0)] {
        type_value(&mut h, "Brush age", text);
        let got = h.state().globe.brush.trench_age_myr;
        assert!((got - value).abs() < 1e-6, "{text}: {got}");
    }
    assert!(h.query_by_label("Outer rise 118 km").is_none());
    tap(&mut h, "Flip side");
    assert_eq!(h.state().globe.brush.trench_side, TrenchSide::Right);
    tap(&mut h, "Brush margin eroding");
    assert_eq!(h.state().globe.brush.trench_margin, TrenchMargin::Eroding);
    // The arc shows the dip and the back-arc.
    tap(&mut h, "Brush arc");
    assert!(h.state().globe.brush.trench_arc);
    assert!(control(&h, "Brush dip value").is_some());
    // A typed dip past an end gives the end.
    for (text, value) in [("5", 15.0), ("80", 60.0), ("40", 40.0)] {
        type_value(&mut h, "Brush dip", text);
        let got = h.state().globe.brush.trench_dip_deg;
        assert!((got - value).abs() < 1e-6, "{text}: {got}");
    }
    step(&mut h, "Brush dip", true);
    assert_eq!(h.state().globe.brush.trench_dip_deg, 45.0);
    assert!(control(&h, "Brush far side continent").is_none());
    tap(&mut h, "Brush back-arc");
    assert!(h.state().globe.brush.trench_back_arc);
    // The back-arc shows the far side and the gap.
    assert!(control(&h, "Brush far side remnant arc").is_some());
    tap(&mut h, "Brush far side continent");
    assert_eq!(h.state().globe.brush.trench_far_side, FarSide::Continent);
    assert_eq!(h.state().globe.brush.trench_gap_km, 60.0);
    // A typed gap past an end gives the end.
    for (text, value) in [("0", 10.0), ("900", 150.0), ("80", 80.0)] {
        type_value(&mut h, "Brush gap", text);
        let got = h.state().globe.brush.trench_gap_km;
        assert!((got - value).abs() < 1e-6, "{text}: {got}");
    }
    check_controls(&h, "the Trench mode");
    screenshot::save(&mut h, "pad-trench");
}

#[test]
fn the_trench_mode_fits_on_the_smallest_ipad() {
    let mut h = pad((1133.0, 744.0));
    open_group(&mut h, ModeGroup::Terrain);
    let menu = h.state().pad.flyouts.rect.unwrap();
    let screen = h.state().pad.rects.unwrap().screen;
    assert!(screen.contains_rect(menu), "{menu:?}");
    // The flyout scrolls to its last row.
    let from = menu.center();
    drag(&mut h, from, from - vec2(0.0, menu.height()), None);
    let row = control(&h, "Trench").unwrap();
    assert!(menu.contains_rect(row), "{row:?}");
    tap(&mut h, "Trench");
    assert_eq!(h.state().globe.brush.mode, Mode::Trench);
    tap(&mut h, "Brush settings");
    tap(&mut h, "Brush arc");
    assert!(h.state().globe.brush.trench_arc);
    tap(&mut h, "Brush back-arc");
    assert!(h.state().globe.brush.trench_back_arc);
    let (_, panel) = h.state().pad.panels[0];
    assert!(screen.contains_rect(panel), "{panel:?}");
    for row in [
        "Brush strength",
        "Flip side",
        "Brush margin eroding",
        "Brush age",
        "Brush arc",
        "Brush dip value",
        "Brush back-arc",
        "Brush far side remnant arc",
        "Brush far side continent",
    ] {
        let rect = control(&h, row).unwrap_or_else(|| panic!("no control `{row}`"));
        assert!(panel.contains_rect(rect), "{row}: {rect:?} in {panel:?}");
    }
    check_controls(&h, "744 high with the Trench panel");
    screenshot::save(&mut h, "pad-trench-744");
    // The panel scrolls to the bend and the seed.
    for row in ["Brush bend", "Brush seed value"] {
        scroll_brush_to(&mut h, row);
        let rect = control(&h, row).unwrap_or_else(|| panic!("no control `{row}`"));
        assert!(panel.contains_rect(rect), "{row}: {rect:?} in {panel:?}");
    }
}

#[test]
fn the_abyssal_hills_mode_is_in_the_terrain_cell_and_has_its_sliders() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Abyssal hills");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::AbyssalHills)
    );
    assert_eq!(toggled(&h, TERRAIN), Some(true));
    let brush = s.globe.brush;
    assert_eq!((brush.abyssal_rate_mm, brush.abyssal_hills), (60.0, 1.0));
    // The strip has Size and Hills.
    assert!(control(&h, "Strip size").is_some());
    assert!(control(&h, "Strip hills").is_some());
    assert!(control(&h, "Strip rate").is_none());
    for row in [
        "Brush size",
        "Brush hardness",
        "Brush flow",
        "Brush rate",
        "Brush hills",
    ] {
        assert!(control(&h, row).is_some(), "{row}");
    }
    assert!(control(&h, "Brush strength").is_none());
    // A typed value past an end gives the end.
    for (row, text, value) in [
        ("Brush rate", "1", 10.0),
        ("Brush rate", "900", 200.0),
        ("Brush hills", "0", 0.0),
        ("Brush hills", "900", 2.0),
    ] {
        type_value(&mut h, row, text);
        let brush = h.state().globe.brush;
        let got = match row {
            "Brush rate" => brush.abyssal_rate_mm,
            _ => brush.abyssal_hills,
        };
        assert!((got - value).abs() < 1e-6, "{row} {text}: {got}");
    }
    // The settings of the other modes stay.
    let brush = h.state().globe.brush;
    assert_eq!((brush.flatten_rate, brush.ridge_hills), (0.3, 1.0));
    let seed = h.state().doc.project.world.seed;
    step(&mut h, "Brush seed", true);
    assert_eq!(h.state().doc.project.world.seed, seed + 1);
    check_controls(&h, "the Abyssal hills mode");
}

#[test]
fn the_hill_modes_have_the_length_and_the_bend_with_settings_of_their_own() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    for (mode, length, bend) in [("Ocean ridge", 0.5, 1.5), ("Abyssal hills", 0.25, 2.0)] {
        choose_mode(&mut h, mode);
        let brush = h.state().globe.brush;
        assert_eq!((brush.ridge_length, brush.ridge_bend), (1.0, 0.0));
        assert_eq!((brush.abyssal_length, brush.abyssal_bend), (1.0, 0.0));
        // The Abyssal hills values are past the ends, so they give the ends.
        let (typed_length, typed_bend) = if mode == "Ocean ridge" {
            ("50", "150")
        } else {
            ("1", "900")
        };
        type_value(&mut h, "Brush length", typed_length);
        type_value(&mut h, "Brush bend", typed_bend);
        let brush = h.state().globe.brush;
        let got = if mode == "Ocean ridge" {
            (brush.ridge_length, brush.ridge_bend)
        } else {
            (brush.abyssal_length, brush.abyssal_bend)
        };
        assert!((got.0 - length).abs() < 1e-6, "{mode} length {}", got.0);
        assert!((got.1 - bend).abs() < 1e-6, "{mode} bend {}", got.1);
        check_controls(&h, mode);
        // Put back the start values, so the next mode starts from them.
        let brush = &mut h.state_mut().globe.brush;
        (brush.ridge_length, brush.ridge_bend) = (1.0, 0.0);
    }
}

#[test]
fn the_abyssal_hills_mode_fits_on_the_smallest_ipad() {
    let mut h = pad((1133.0, 744.0));
    open_group(&mut h, ModeGroup::Terrain);
    let menu = h.state().pad.flyouts.rect.unwrap();
    let screen = h.state().pad.rects.unwrap().screen;
    assert!(screen.contains_rect(menu), "{menu:?}");
    // The flyout scrolls to its last row.
    let from = menu.center();
    drag(&mut h, from, from - vec2(0.0, menu.height()), None);
    let row = control(&h, "Abyssal hills").unwrap();
    assert!(menu.contains_rect(row), "{row:?}");
    screenshot::save(&mut h, "pad-abyssal-modes-744");
    tap(&mut h, "Abyssal hills");
    assert_eq!(h.state().globe.brush.mode, Mode::AbyssalHills);
    tap(&mut h, "Brush settings");
    let (_, panel) = h.state().pad.panels[0];
    assert!(screen.contains_rect(panel), "{panel:?}");
    let rows = [
        "Brush rate value",
        "Brush hills value",
        "Brush scale value",
        "Brush length value",
        "Brush bend value",
    ];
    for row in rows
        .into_iter()
        .chain([vale_app::ui::pad::FIT_TO_MAP, "Brush seed value"])
    {
        let rect = control(&h, row).unwrap_or_else(|| panic!("no control `{row}`"));
        assert!(panel.contains_rect(rect), "{row}: {rect:?} in {panel:?}");
    }
    check_controls(&h, "744 high with the Abyssal hills panel");
    screenshot::save(&mut h, "pad-abyssal-744");
}

#[test]
fn the_brush_panel_of_the_push_mode_has_no_strength() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush strength").is_some());
    choose_mode(&mut h, "Push");
    assert_eq!(h.state().globe.brush.mode, Mode::Push);
    assert!(control(&h, "Brush strength").is_none());
    assert!(control(&h, "Brush flow").is_some());
    assert!(control(&h, "Brush hardness").is_some());
    check_controls(&h, "the Push mode");
}

#[test]
fn the_brush_panel_of_the_noise_mode_has_its_settings() {
    // The portrait iPad has the height for all the rows of the mode.
    let mut h = pad(BOARDS[1]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush ridged").is_none());
    choose_mode(&mut h, "Noise");
    assert_eq!(
        (h.state().globe.tool, h.state().globe.brush.mode),
        (Tool::Brush, Mode::Noise)
    );
    assert_eq!(toggled(&h, SCULPT), Some(true));
    // The Raise and Lower sliders take the place of the Strength slider.
    assert!(control(&h, "Brush strength").is_none());
    check_controls(&h, "the Noise mode");
    screenshot::save(&mut h, "pad-noise");
    slide_to_end(&mut h, "Brush scale", false);
    assert!((h.state().globe.brush.scale_km - 5.0).abs() < 1e-9);
    // The Invert switch shows with the ridged noise only.
    assert!(!switch_is_on(&h, "Brush ridged"));
    assert!(control(&h, "Brush invert").is_none());
    tap(&mut h, "Brush ridged");
    assert!(h.state().globe.brush.noise_ridged);
    assert!(switch_is_on(&h, "Brush ridged"));
    tap(&mut h, "Brush invert");
    assert!(h.state().globe.brush.noise_inverted);
    assert!(switch_is_on(&h, "Brush invert"));
    check_controls(&h, "the inverted ridged noise");
    assert_eq!(h.state().globe.brush.noise_relief, 0.5);
    slide_to_end(&mut h, "Brush relief", true);
    assert_eq!(h.state().globe.brush.noise_relief, 1.0);
    // The Grain slider goes from no grain to features 10 times longer along
    // the stroke.
    assert_eq!(h.state().globe.brush.noise_grain, 0.0);
    slide_to_end(&mut h, "Brush grain", true);
    assert_eq!(h.state().globe.brush.noise_grain, 9.0);
    slide_to_end(&mut h, "Brush grain", false);
    assert_eq!(h.state().globe.brush.noise_grain, 0.0);
    // Each of the two sliders goes to 0 apart from the other.
    slide_to_end(&mut h, "Brush lower", false);
    let brush = &h.state().globe.brush;
    assert_eq!((brush.noise_raise_m, brush.noise_lower_m), (1500.0, 0.0));
    slide_to_end(&mut h, "Brush raise", false);
    assert_eq!(h.state().globe.brush.noise_raise_m, 0.0);
    slide_to_end(&mut h, "Brush raise", true);
    // The rise goes up to the span of the range of the layer.
    assert_eq!(h.state().globe.brush.noise_raise_m, 12000.0);
    type_value(&mut h, "Brush seed", "999");
    assert_eq!(h.state().doc.project.world.seed, 999);
    step(&mut h, "Brush seed", false);
    assert_eq!(h.state().doc.project.world.seed, 998);
}

#[test]
fn the_vector_cell_is_off_with_no_vector_layer_and_follows_the_kind() {
    use vale_store::GeometryKind;
    let mut h = pad(BOARDS[0]);
    let draw = draw_cell(&h);
    h.state_mut().select(None);
    h.run_steps(2);
    assert!(disabled(&h, VECTOR));
    assert!(control(&h, VECTOR).is_none());
    assert_eq!(h.state().pad.vector_face, None);
    for (kind, name, tool) in [
        (GeometryKind::Line, LINE, Tool::Line),
        (GeometryKind::Polygon, POLYGON, Tool::Polygon),
        (GeometryKind::Point, vale_app::ui::pad::POINT, Tool::Point),
    ] {
        let id = h.state_mut().doc.add_layer(kind);
        h.state_mut().select(Some(LayerRef::Vector(id)));
        h.run_steps(2);
        assert_eq!(control(&h, VECTOR), Some(draw), "{name}");
        assert_eq!(h.state().pad.vector_face, Some(name));
        quick_tap(&mut h, VECTOR);
        assert_eq!(h.state().globe.tool, tool, "{name}");
        assert_eq!(toggled(&h, VECTOR), Some(true), "{name}");
    }
    h.state_mut().select(None);
    h.run_steps(2);
    assert!(disabled(&h, VECTOR));
}

#[test]
fn the_brush_panel_has_the_two_sliders_of_the_uplift_mode() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush erosion").is_none());
    choose_mode(&mut h, "Uplift");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Uplift)
    );
    assert_eq!(toggled(&h, TERRAIN), Some(true));
    // The strength slider sets the rate of the uplift.
    slide_to_end(&mut h, "Brush strength", true);
    assert!((h.state().globe.brush.strength_m - 12000.0).abs() < 1e-6);
    slide_to_end(&mut h, "Brush erosion", false);
    assert_eq!(h.state().globe.brush.erosion, 0.0);
    slide_to_end(&mut h, "Brush erosion", true);
    assert_eq!(h.state().globe.brush.erosion, 1.0);
    assert!(control(&h, "Brush angle value").is_some());
    check_controls(&h, "the Uplift mode");
}

#[test]
fn the_brush_panel_has_the_wind_and_the_rain_shadow_of_the_erode_and_uplift_modes() {
    const ROWS: [&str; 2] = ["Brush wind", "Brush rain shadow"];
    for mode in [None, Some("Erode"), Some("Uplift"), Some("Warp")] {
        let mut h = pad(BOARDS[0]);
        tap(&mut h, "Brush settings");
        if let Some(mode) = mode {
            choose_mode(&mut h, mode);
        }
        let shown = matches!(mode, Some("Erode" | "Uplift"));
        for name in ROWS {
            assert_eq!(control(&h, name).is_some(), shown, "{mode:?} {name}");
        }
        if !shown {
            continue;
        }
        // The rows set the wind and the rain shadow of the world.
        let world = &h.state().doc.project.world;
        assert_eq!((world.wind_deg, world.rain_shadow), (270.0, 0.0));
        let r = control(&h, ROWS[0]).unwrap();
        finger_tap(&mut h, pos2(r.right() - 4.0, r.center().y));
        slide_to_end(&mut h, ROWS[1], true);
        let world = &h.state().doc.project.world;
        assert_eq!((world.wind_deg, world.rain_shadow), (90.0, 1.0), "{mode:?}");
        let rain = Rain {
            wind: 90.0,
            shadow: 1.0,
        };
        assert_eq!(h.state().globe.world_rain, rain, "{mode:?}");
        check_controls(&h, "the wind and the rain shadow");
    }
}

/// Whether the switch with this name is on.
fn switch_is_on(h: &Pad, name: &str) -> bool {
    let switch = h.get_by_label(name);
    switch.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
}

#[test]
fn the_brush_panel_has_the_floor_and_the_ceiling() {
    const SWITCHES: [&str; 2] = ["Brush floor", "Brush ceiling"];
    const LEVELS: [&str; 2] = ["Brush floor level", "Brush ceiling level"];
    const FIELDS: [&str; 2] = ["Brush floor level value", "Brush ceiling level value"];
    for mode in [
        None,
        Some("Erode"),
        Some("Uplift"),
        Some("Warp"),
        Some("Push"),
    ] {
        // The portrait iPad has the height for all the rows of each mode.
        let mut h = pad(BOARDS[1]);
        tap(&mut h, "Brush settings");
        if let Some(mode) = mode {
            choose_mode(&mut h, mode);
        }
        let what = format!("{mode:?}");
        // Both switches are off at the start, and no level shows.
        let brush = h.state().globe.brush;
        assert!(!brush.floor_on && !brush.ceiling_on, "{what}");
        assert_eq!((brush.floor_m, brush.ceiling_m), (0.0, 1000.0), "{what}");
        for (switch, level) in SWITCHES.iter().zip(FIELDS) {
            assert!(!switch_is_on(&h, switch), "{what}: {switch}");
            assert!(control(&h, level).is_none(), "{what}: {level}");
        }
        check_controls(&h, &format!("{what} with the limits off"));

        // The floor goes on alone, and its level shows.
        tap(&mut h, SWITCHES[0]);
        let brush = h.state().globe.brush;
        assert!(brush.floor_on && !brush.ceiling_on, "{what}");
        assert!(switch_is_on(&h, SWITCHES[0]) && !switch_is_on(&h, SWITCHES[1]));
        assert!(control(&h, FIELDS[0]).is_some() && control(&h, FIELDS[1]).is_none());
        // The switch and its level are two rows of the panel, and the
        // value field of the level ends at the right of the row.
        let switch = control(&h, SWITCHES[0]).unwrap();
        let field = control(&h, FIELDS[0]).unwrap();
        let size = control(&h, "Brush size pin").unwrap();
        let below = field.center().y - switch.center().y;
        assert_eq!(below, switch.height(), "{what}");
        assert_eq!(switch.left(), size.left(), "{what}");
        assert_eq!(field.right(), switch.right(), "{what}");

        tap(&mut h, SWITCHES[1]);
        let brush = h.state().globe.brush;
        assert!(brush.floor_on && brush.ceiling_on, "{what}");
        check_controls(&h, &format!("{what} with the limits on"));

        // A level has the meters of the layer, in the range of the layer.
        type_value(&mut h, LEVELS[0], "-9000");
        assert_eq!(h.state().globe.brush.floor_m, -6000.0, "{what}");
        type_value(&mut h, LEVELS[0], "-1234");
        let floor = h.state().globe.brush.floor_m;
        assert_eq!(floor, -1234.0, "{what}");
        type_value(&mut h, LEVELS[1], "6000");
        assert_eq!(h.state().globe.brush.ceiling_m, 6000.0, "{what}");
        // The floor can be above the ceiling.
        type_value(&mut h, LEVELS[1], "-6000");
        let brush = h.state().globe.brush;
        assert_eq!(brush.ceiling_m, -6000.0, "{what}");
        assert!(brush.floor_m > brush.ceiling_m, "{what}");
        let limits = brush.limits();
        assert_eq!(limits.floor, Elevation::default().level(floor), "{what}");
        assert_eq!(limits.ceiling, 0, "{what}");

        // A tap turns a limit off, and its level keeps its meters.
        tap(&mut h, SWITCHES[0]);
        let brush = h.state().globe.brush;
        assert!(!brush.floor_on && brush.ceiling_on, "{what}");
        assert_eq!(brush.floor_m, floor, "{what}");
        assert!(control(&h, FIELDS[0]).is_none() && control(&h, FIELDS[1]).is_some());
        assert_eq!(brush.limits().floor, 0, "{what}");
    }

    // The mode with the most rows, with both levels, on each board.
    for size in BOARDS {
        let mut h = pad(size);
        let brush = &mut h.state_mut().globe.brush;
        (brush.mode, brush.floor_on, brush.ceiling_on) = (Mode::Uplift, true, true);
        tap(&mut h, "Brush settings");
        h.run_steps(2);
        check_controls(&h, &format!("{size:?} with the limits on"));
        let shown = |h: &Pad| {
            let names = SWITCHES.iter().chain(&FIELDS);
            names.filter(|name| control(h, name).is_some()).count()
        };
        // A sheet goes up to its full height.
        sheet_up(&mut h);
        // The sheet above the rows of a phone is too short for the rows of
        // the limits. The taller sheet beside the rail shows some of them.
        let r = h.state().pad.rects.unwrap();
        if r.sheet.is_some() && r.row {
            assert_eq!(shown(&h), 0, "{size:?}");
        } else if r.rail {
            assert!(shown(&h) < 4, "{size:?}: {}", shown(&h));
        }
        // The card is too short for the rows. A finger that moves up on a
        // slider scrolls the rows and does not move the slider.
        const SLIDERS: [&str; 3] = ["Brush rain shadow", "Brush erosion", "Brush strength"];
        for _ in 0..3 {
            if shown(&h) == 4 {
                break;
            }
            let brush = h.state().globe.brush;
            let slider = SLIDERS.iter().find_map(|name| control(&h, name));
            let from = slider.unwrap().center();
            drag(&mut h, from, from - vec2(4.0, 260.0), None);
            assert_eq!(h.state().globe.brush, brush, "{size:?}");
            check_controls(&h, &format!("{size:?} after the scroll"));
        }
        assert_eq!(shown(&h), 4, "{size:?}");
        tap(&mut h, SWITCHES[1]);
        assert!(!h.state().globe.brush.ceiling_on, "{size:?}");
    }
}

/// The brush size of the brush that follows the zoom, in points, after a
/// touch on `path`, at each place of the path.
fn sizes_along(h: &mut Pad, path: &[Pos2]) -> Vec<f32> {
    let mut sizes = Vec::new();
    for (i, at) in path.iter().enumerate() {
        let phase = if i == 0 {
            egui::TouchPhase::Start
        } else {
            egui::TouchPhase::Move
        };
        touch(h, phase, *at, None);
        h.step();
        sizes.push(h.state().globe.brush.size_points);
    }
    touch(h, egui::TouchPhase::End, *path.last().unwrap(), None);
    h.run_steps(3);
    sizes
}

/// The distance on the track that moves the size of the Brush panel from
/// `from` to `to`, in points.
fn size_distance(h: &Pad, from: f32, to: f32) -> f32 {
    // The track has a log scale. It starts 4 points right of the control
    // of the slider, which starts at the end of the label and its pin, and
    // it ends 8 points from the value field. The handle stays TRACK_INSET
    // from each end.
    let globe = &h.state().globe;
    let world_km = h.state().doc.project.world.radius_km;
    let range = globe.brush.radius_km_range(globe.radius(), world_km);
    let span = (range.end() / range.start()).ln() as f32;
    let body = control(h, "Brush size").unwrap();
    let length = body.width() - 4.0 - 8.0 - 2.0 * TRACK_INSET;
    (to / from).ln() / span * length
}

#[test]
fn a_drag_on_the_size_moves_it_by_the_distance_of_the_drag() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    h.state_mut().globe.brush.size_points = 20.0;
    h.run_steps(2);
    let c = control(&h, "Brush size").unwrap().center();

    // A touch with no drag changes nothing.
    let sizes = sizes_along(&mut h, &[c]);
    assert_eq!(sizes, [20.0]);
    assert_eq!(h.state().globe.brush.size_points, 20.0);

    // A drag of 30 points moves the thumb by 30 points, from where it was.
    let to = c + vec2(30.0, 0.0);
    let path: Vec<_> = (0..=6).map(|i| c.lerp(to, i as f32 / 6.0)).collect();
    sizes_along(&mut h, &path);
    let size = h.state().globe.brush.size_points;
    let moved = size_distance(&h, 20.0, size);
    assert!((moved - 30.0).abs() < 1.0, "{size} {moved}");
}

#[test]
fn a_drag_far_from_the_track_moves_the_size_8_times_less() {
    // The change of a 24 point move, on the track or 200 points below it.
    let moved = |below: f32| {
        let mut h = pad(BOARDS[0]);
        tap(&mut h, "Brush settings");
        // Far from the default size, where the thumb stops.
        h.state_mut().globe.brush.size_points = 8.0;
        h.run_steps(2);
        let c = control(&h, "Brush size").unwrap().center();
        let start = c + vec2(10.0, 0.0);
        let down = start + vec2(0.0, below);
        let path = [
            c,
            start,
            down,
            down + vec2(12.0, 0.0),
            down + vec2(24.0, 0.0),
        ];
        let sizes = sizes_along(&mut h, &path);
        size_distance(&h, sizes[2], sizes[4])
    };
    let (near, far) = (moved(0.0), moved(200.0));
    assert!((near - 24.0).abs() < 1.0, "{near}");
    assert!((far - 3.0).abs() < 0.5, "{far}");
}

#[test]
fn a_tap_on_the_size_value_opens_the_keypad_and_a_typed_size_sets_it() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    let km = |h: &Pad| {
        let globe = &h.state().globe;
        let world_km = h.state().doc.project.world.radius_km;
        globe.brush.radius_km(globe.radius(), world_km)
    };
    let range = {
        let globe = &h.state().globe;
        let world_km = h.state().doc.project.world.radius_km;
        globe.brush.radius_km_range(globe.radius(), world_km)
    };
    assert!(range.contains(&1000.0), "{range:?}");
    assert!(control(&h, "Brush size value 1").is_none());
    tap(&mut h, "Brush size value");
    assert!(control(&h, "Brush size value 1").is_some());
    for c in ["1", "0", "0", "0", "Done"] {
        tap(&mut h, &format!("Brush size value {c}"));
    }
    assert!(control(&h, "Brush size value 1").is_none());
    assert!((km(&h) - 1000.0).abs() < 0.01, "{}", km(&h));
}

#[test]
fn a_tap_outside_the_keypad_closes_it_and_keeps_the_typed_value() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    tap(&mut h, "Brush ceiling");
    let name = "Brush ceiling level value";
    tap(&mut h, name);
    for c in ["1", "2", "0", "0"] {
        tap(&mut h, &format!("{name} {c}"));
    }
    // A tap on the keypad keeps it open, and a drag on the globe does too.
    assert!(control(&h, &format!("{name} 1")).is_some());
    let at = h.state().pad.rects.unwrap().screen.center() + vec2(250.0, 150.0);
    drag(&mut h, at, at + vec2(60.0, 0.0), None);
    assert!(control(&h, &format!("{name} 1")).is_some());
    // A tap on the globe closes it.
    let at = h.state().pad.rects.unwrap().screen.center() + vec2(250.0, 150.0);
    touch(&mut h, egui::TouchPhase::Start, at, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, at, None);
    h.run_steps(3);
    assert!(control(&h, &format!("{name} 1")).is_none());
    assert_eq!(h.state().globe.brush.ceiling_m, 1200.0);
}

#[test]
fn the_ceiling_level_is_a_slider_of_whole_meters_with_a_stop_at_sea_level() {
    const LEVEL: &str = "Brush ceiling level";
    let mut h = pad(BOARDS[1]);
    tap(&mut h, "Brush settings");
    tap(&mut h, "Brush ceiling");
    let ceiling = |h: &Pad| h.state().globe.brush.ceiling_m;
    assert_eq!(ceiling(&h), 1000.0);

    // A typed level keeps its meters.
    type_value(&mut h, LEVEL, "1237");
    assert_eq!(ceiling(&h), 1237.0);

    // A drag moves the level by whole meters, not by steps of the range.
    let at = control(&h, LEVEL).unwrap().center();
    drag(&mut h, at, at + vec2(13.0, 0.0), None);
    let moved = ceiling(&h);
    assert!(moved > 1237.0, "{moved}");
    assert_eq!(moved, moved.round());
    // The place of a level on the track, from 0 to 1. The levels near sea
    // level get more of the track, with the square of the place on each
    // side of sea level.
    let place = |m: f64| 0.5 + 0.5 * m.signum() * (m.abs() / 6000.0).sqrt();
    let length = 13.0 / (place(moved) - place(1237.0)) as f32;

    // A drag that goes a little past sea level stops at sea level.
    let to_sea = place(moved) as f32 * length - length / 2.0 + 2.0;
    drag(&mut h, at, at - vec2(to_sea, 0.0), None);
    assert_eq!(ceiling(&h), 0.0);

    // A drag from sea level does not stop at sea level until it leaves the
    // band of the stop, and a drag of 4 points goes less than 50 m.
    touch(&mut h, egui::TouchPhase::Start, at, None);
    h.step();
    for x in [-1.0, -2.0, -3.0, -4.0] {
        touch(&mut h, egui::TouchPhase::Move, at + vec2(x, 0.0), None);
        h.step();
    }
    touch(&mut h, egui::TouchPhase::End, at - vec2(4.0, 0.0), None);
    h.run_steps(3);
    let near = ceiling(&h);
    assert!(near < 0.0 && near > -50.0, "{near}");

    // The level goes to the ends of the range of the layer.
    slide_to_end(&mut h, LEVEL, true);
    assert_eq!(ceiling(&h), 6000.0);
    slide_to_end(&mut h, LEVEL, false);
    assert_eq!(ceiling(&h), -6000.0);
}

#[test]
fn the_brush_panel_locks_the_size_and_sets_the_flatten_level() {
    use vale_app::ui::pad::{FLATTEN_LEVEL, LOCK_SIZE, PICK_LEVEL, STROKE_START};
    let mut h = pad(BOARDS[1]);
    tap(&mut h, "Brush settings");
    assert!(h.state().globe.brush.lock.is_none());
    tap(&mut h, LOCK_SIZE);
    assert!(h.state().globe.brush.lock.is_some());
    assert!(control(&h, PICK_LEVEL).is_none());

    choose_mode(&mut h, "Flatten");
    assert_eq!(h.state().globe.brush.flatten_level, None);
    assert!(h.query_by_label("Level at stroke start").is_some());
    tap(&mut h, PICK_LEVEL);
    assert!(h.state().globe.pick_level);
    let brush = &mut h.state_mut().globe.brush;
    brush.flatten_level = Some(brush.level(1000.0));
    h.run_steps(2);
    type_value(&mut h, FLATTEN_LEVEL, "1200");
    let brush = h.state().globe.brush;
    let level = brush.value(brush.flatten_level.unwrap());
    assert!((level - 1200.0).abs() < 0.2, "{level}");
    tap(&mut h, STROKE_START);
    assert_eq!(h.state().globe.brush.flatten_level, None);
    check_controls(&h, "the Flatten mode");
}

#[test]
fn the_brush_panel_sets_the_paint_value_its_opacity_and_the_flatten_rate() {
    use vale_app::ui::pad::{FLATTEN_LEVEL, PAINT_VALUE, PICK_LEVEL, STROKE_START};
    let mut h = pad(BOARDS[1]);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Flatten");
    assert!(control(&h, "Brush strength").is_none());
    assert!(control(&h, "Brush opacity").is_none());
    assert!(control(&h, PAINT_VALUE).is_none());
    type_value(&mut h, "Brush rate", "60");
    assert!((h.state().globe.brush.flatten_rate - 0.6).abs() < 1e-9);
    h.state_mut().globe.brush.flatten_level = Some(100);

    open_group(&mut h, group_of("Paint"));
    screenshot::save(&mut h, "pad-sculpt-modes");
    tap(&mut h, "Paint");
    assert_eq!(h.state().globe.brush.mode, Mode::Paint);
    assert_eq!(toggled(&h, SCULPT), Some(true));
    assert!(control(&h, "Brush strength").is_none());
    assert!(control(&h, "Brush rate").is_none());
    assert_eq!(h.state().globe.brush.opacity, 1.0);
    type_value(&mut h, "Brush opacity", "40");
    assert!((h.state().globe.brush.opacity - 0.4).abs() < 1e-9);

    // The paint mode has a Value slider and no level controls.
    for name in [FLATTEN_LEVEL, STROKE_START, PICK_LEVEL] {
        assert!(control(&h, name).is_none(), "{name}");
    }
    assert!(h.query_by_label("Level at stroke start").is_none());
    type_value(&mut h, PAINT_VALUE, "1200");
    let brush = h.state().globe.brush;
    let level = brush.value(brush.paint_level);
    assert!((level - 1200.0).abs() < 0.2, "{level}");
    assert_eq!(brush.flatten_level, Some(100));
    check_controls(&h, "the Paint mode");
    screenshot::save(&mut h, "pad-paint");
}

#[test]
fn the_brush_panel_has_the_two_sliders_of_the_warp_mode() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush scale").is_none());
    choose_mode(&mut h, "Warp");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Warp)
    );
    assert_eq!(toggled(&h, SCULPT), Some(true));
    assert_eq!(
        (s.globe.brush.warp_km, s.globe.brush.scale_km),
        (50.0, 200.0)
    );
    // The strength slider sets the offset in kilometers.
    let meters = s.globe.brush.strength_m;
    slide_to_end(&mut h, "Brush strength", true);
    assert!((h.state().globe.brush.warp_km - 500.0).abs() < 1e-6);
    assert_eq!(h.state().globe.brush.strength_m, meters);
    slide_to_end(&mut h, "Brush scale", false);
    assert!((h.state().globe.brush.scale_km - 5.0).abs() < 1e-9);
    slide_to_end(&mut h, "Brush scale", true);
    assert!((h.state().globe.brush.scale_km - 2000.0).abs() < 1e-6);
    // The seed stepper sets the seed of the world.
    assert_eq!(h.state().doc.project.world.seed, 0);
    // The minus button is off at the lowest seed.
    assert!(control(&h, "Decrease Brush seed").is_none());
    step(&mut h, "Brush seed", true);
    assert_eq!(h.state().doc.project.world.seed, 1);
    type_value(&mut h, "Brush seed", "999");
    assert_eq!(h.state().doc.project.world.seed, 999);
    assert_eq!(h.state().globe.world_seed, 999);
    assert!(control(&h, "Brush angle value").is_none());
    check_controls(&h, "the Warp mode");
}

/// The rows of the ocean ridge mode in the brush panel.
const RIDGE_ROWS: [&str; 5] = [
    "Brush crest",
    "Brush spreading",
    "Brush magma",
    "Brush segment",
    "Brush offset",
];

/// The values of the ocean ridge sliders, in the order of `RIDGE_ROWS`.
fn ridge_values(h: &Pad) -> [f64; 5] {
    let b = h.state().globe.brush;
    [
        b.ridge_crest_m,
        b.ridge_spread_mm,
        b.ridge_magma,
        b.ridge_segment_km,
        b.ridge_offset_km,
    ]
}

/// The line with the age of the crust at the edge of the brush.
fn edge_age_line(h: &Pad) -> String {
    let s = h.state();
    let km = s
        .globe
        .brush
        .radius_km(s.globe.radius(), s.doc.project.world.radius_km);
    let age = km / (0.5 * s.globe.brush.ridge_spread_mm);
    assert!(age >= 10.0, "{age}");
    format!("Edge age {age:.0} Myr")
}

#[test]
fn the_brush_panel_has_the_five_sliders_of_the_ocean_ridge_mode() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    let field = |h: &Pad, row: &str| control(h, &format!("{row} value"));
    for row in RIDGE_ROWS {
        assert!(field(&h, row).is_none(), "{row}");
    }
    assert!(control(&h, "Brush hardness").is_some());
    choose_mode(&mut h, "Ocean ridge");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::OceanRidge)
    );
    assert_eq!(ridge_values(&h), [-1500.0, 25.0, 0.0, 400.0, 100.0]);
    for row in RIDGE_ROWS {
        assert!(field(&h, row).is_some(), "{row}");
    }
    assert!(h.query_by_label(&edge_age_line(&h)).is_some());
    // The size and the flow stay. The mode has no hardness and no strength.
    for row in ["Brush size", "Brush flow"] {
        assert!(control(&h, row).is_some(), "{row}");
    }
    for row in ["Brush hardness", "Brush strength", "Brush seed"] {
        assert!(field(&h, row).is_none(), "{row}");
    }
    // Each row takes the values from one end of its range to the other, and
    // a typed value past an end gives the end.
    let ends = [
        (("-9000", -6000.0), ("9000", 6000.0)),
        (("0", 10.0), ("900", 150.0)),
        (("-90", -0.25), ("90", 0.15)),
        (("0", 100.0), ("9000", 1500.0)),
        (("-5", 0.0), ("900", 500.0)),
    ];
    for (i, (row, ends)) in RIDGE_ROWS.into_iter().zip(ends).enumerate() {
        for (text, value) in [ends.0, ends.1] {
            type_value(&mut h, row, text);
            assert!((ridge_values(&h)[i] - value).abs() < 1e-6, "{row} {text}");
        }
    }
    // The edge age follows the spreading, in steps of 1 mm/yr.
    type_value(&mut h, "Brush spreading", "60");
    step(&mut h, "Brush spreading", false);
    assert_eq!(h.state().globe.brush.ridge_spread_mm, 59.0);
    assert!(h.query_by_label(&edge_age_line(&h)).is_some());
    // The crest moves in steps of 50 m.
    step(&mut h, "Brush crest", false);
    assert_eq!(h.state().globe.brush.ridge_crest_m, 5950.0);
    type_value(&mut h, "Brush crest", "1234");
    assert_eq!(h.state().globe.brush.ridge_crest_m, 1250.0);
    check_controls(&h, "the Ocean ridge mode");
}

/// The scale and the fit of the hills of the brush mode.
fn hill_scale(h: &Pad, mode: Mode) -> (f64, bool) {
    let b = h.state().globe.brush;
    match mode {
        Mode::OceanRidge => (b.ridge_scale, b.ridge_fit),
        _ => (b.abyssal_scale, b.abyssal_fit),
    }
}

#[test]
fn the_sea_modes_have_a_scale_and_a_fit_of_their_own() {
    use vale_app::ui::pad::FIT_TO_MAP;
    // The portrait iPad has the height for all the rows of the modes.
    let mut h = pad(BOARDS[1]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, FIT_TO_MAP).is_none());
    for (name, mode, scale) in [
        ("Ocean ridge", Mode::OceanRidge, 3.0),
        ("Abyssal hills", Mode::AbyssalHills, 6.0),
    ] {
        choose_mode(&mut h, name);
        assert_eq!(h.state().globe.brush.mode, mode);
        assert_eq!(hill_scale(&h, mode), (1.0, true), "{name}");
        let (hills, fit) = (control(&h, "Brush hills").unwrap(), control(&h, FIT_TO_MAP));
        let row = control(&h, "Brush scale").unwrap();
        assert!(hills.top() < row.top() && row.top() < fit.unwrap().top());
        assert!(control(&h, "Strip scale").is_none());
        // A typed value past an end gives the end.
        for (text, value) in [("0", 1.0), ("9000", 10.0)] {
            type_value(&mut h, "Brush scale", text);
            assert_eq!(hill_scale(&h, mode).0, value, "{name} {text}");
        }
        type_value(&mut h, "Brush scale", &format!("{}", scale * 100.0));
        tap(&mut h, FIT_TO_MAP);
        assert_eq!(hill_scale(&h, mode), (scale, false), "{name}");
        check_controls(&h, &format!("the scale of {name}"));
    }
    // Each mode keeps its own values.
    assert_eq!(hill_scale(&h, Mode::OceanRidge), (3.0, false));
    choose_mode(&mut h, "Ocean ridge");
    tap(&mut h, FIT_TO_MAP);
    assert_eq!(hill_scale(&h, Mode::OceanRidge), (3.0, true));
    assert_eq!(hill_scale(&h, Mode::AbyssalHills), (6.0, false));
    assert_eq!(h.state().globe.brush.scale_km, 200.0);
}

#[test]
fn the_ocean_ridge_panel_has_a_hills_slider() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush hills").is_none());
    choose_mode(&mut h, "Ocean ridge");
    assert!(control(&h, "Brush hills").is_some());
    assert_eq!(h.state().globe.brush.ridge_hills, 1.0);
    // The strip keeps Size and Magma.
    assert!(control(&h, "Strip magma").is_some());
    assert!(control(&h, "Strip hills").is_none());
    for (text, value) in [("0", 0.0), ("900", 2.0), ("150", 1.5)] {
        type_value(&mut h, "Brush hills", text);
        let hills = h.state().globe.brush.ridge_hills;
        assert!((hills - value).abs() < 1e-6, "{text}: {hills}");
    }
    check_controls(&h, "the Hills slider");
}

#[test]
fn the_ocean_ridge_mode_fits_on_the_smallest_ipad() {
    let mut h = pad((1133.0, 744.0));
    open_group(&mut h, ModeGroup::Terrain);
    let menu = h.state().pad.flyouts.rect.unwrap();
    let screen = h.state().pad.rects.unwrap().screen;
    assert!(screen.contains_rect(menu), "{menu:?}");
    // The flyout scrolls to its last row.
    let from = menu.center();
    drag(&mut h, from, from - vec2(0.0, 0.4 * menu.height()), None);
    let row = control(&h, "Ocean ridge").unwrap();
    assert!(menu.contains_rect(row), "{row:?}");
    check_controls(&h, "744 high with the brush modes");
    tap(&mut h, "Ocean ridge");
    tap(&mut h, "Brush settings");
    // The rows of the settings of the ridge show down to the Fit to map
    // switch. The panel scrolls to the other rows, the edge age line, and
    // the limits.
    let (_, panel) = h.state().pad.panels[0];
    assert!(screen.contains_rect(panel), "{panel:?}");
    let shown = |h: &Pad, row: &str| {
        let rect = control(h, row).unwrap_or_else(|| panic!("no control `{row}`"));
        assert!(panel.contains_rect(rect), "{row}: {rect:?} in {panel:?}");
    };
    let top = [
        "Brush size",
        "Brush flow",
        "Brush crest",
        "Brush spreading",
        "Brush magma",
        "Brush hills",
        "Brush scale",
    ];
    for row in top.map(|row| format!("{row} value")) {
        shown(&h, &row);
    }
    check_controls(&h, "744 high with the Ocean ridge panel");
    screenshot::save(&mut h, "pad-ocean-ridge-744");
    let from = control(&h, "Brush magma").unwrap().center();
    drag(&mut h, from, from - vec2(4.0, 200.0), None);
    let lower = [
        "Brush length",
        "Brush bend",
        "Brush segment",
        "Brush offset",
    ];
    for row in lower.map(|row| format!("{row} value")) {
        shown(&h, &row);
    }
    shown(&h, vale_app::ui::pad::FIT_TO_MAP);
    let line = h.get_by_label(&edge_age_line(&h)).rect();
    assert!(panel.contains_rect(line), "{line:?} in {panel:?}");
    // With the two limits on, the panel stays on the screen, and the rows
    // scroll to the level of the ceiling. The ceiling goes first, because
    // the level of the floor pushes it below the panel.
    shown(&h, "Brush ceiling");
    tap(&mut h, "Brush ceiling");
    shown(&h, "Brush floor");
    tap(&mut h, "Brush floor");
    let brush = h.state().globe.brush;
    assert!(brush.floor_on && brush.ceiling_on);
    let (_, panel) = h.state().pad.panels[0];
    assert!(screen.contains_rect(panel), "{panel:?}");
    let from = control(&h, "Brush offset value").unwrap().center();
    drag(&mut h, from, from - vec2(4.0, 300.0), None);
    assert_eq!(h.state().globe.brush, brush);
    for row in ["Brush floor level value", "Brush ceiling level value"] {
        shown(&h, row);
    }
    screenshot::save(&mut h, "pad-ocean-ridge-744-limits");
    check_controls(&h, "744 high with the Ocean ridge limits");
}

#[test]
fn the_tool_strip_has_the_range_mode() {
    use vale_app::ui::pad::icons::Icon;
    let range = (panels::RANGE, Icon::Range, Mode::Range);
    assert!(ModeGroup::Terrain.modes().contains(&range));
    for size in [BOARDS[0], (1133.0, 744.0)] {
        let mut h = pad(size);
        open_group(&mut h, ModeGroup::Terrain);
        let flyout = h.state().pad.flyouts.rect.unwrap();
        // The flyout scrolls to its last row.
        let from = flyout.center();
        drag(&mut h, from, from - vec2(0.0, 0.4 * flyout.height()), None);
        let row = control(&h, "Range").unwrap();
        assert!(flyout.contains_rect(row), "{size:?}: {row:?}");
        tap(&mut h, "Range");
        let s = h.state();
        assert_eq!(
            (s.globe.tool, s.globe.brush.mode),
            (Tool::Brush, Mode::Range)
        );
        assert_eq!(s.pad.brush_faces[1], Some(("Range", Icon::Range)));
        assert_eq!(toggled(&h, TERRAIN), Some(true));
        check_controls(&h, &format!("{size:?} with the Range mode"));
    }
}

/// The rows of the range mode in the brush panel.
const RANGE_ROWS: [&str; 6] = [
    "Brush strength",
    "Brush spacing",
    "Brush seed",
    "Brush erosion",
    "Brush wind",
    "Brush rain shadow",
];

#[test]
fn the_brush_panel_has_the_branching_of_the_erode_and_uplift_modes() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    for (mode, shown) in [
        ("Raise", false),
        ("Range", false),
        ("Erode", true),
        ("Uplift", true),
    ] {
        choose_mode(&mut h, mode);
        assert_eq!(row_of(&h, "Brush branching").is_some(), shown, "{mode}");
    }
    // The setting goes from 0 to 100 percent, and the two modes share it.
    assert_eq!(h.state().globe.brush.branching, 0.5);
    slide_to_end(&mut h, "Brush branching", false);
    assert_eq!(h.state().globe.brush.branching, 0.0);
    choose_mode(&mut h, "Erode");
    assert_eq!(h.state().globe.brush.branching, 0.0);
    slide_to_end(&mut h, "Brush branching", true);
    assert_eq!(h.state().globe.brush.branching, 1.0);
    check_controls(&h, "the Erode mode");
}

#[test]
fn the_brush_panel_has_the_sliders_of_the_range_mode() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    for row in ["Brush spacing", "Brush seed", "Brush erosion"] {
        assert!(row_of(&h, row).is_none(), "{row}");
    }
    choose_mode(&mut h, "Range");
    assert_eq!(h.state().globe.brush.mode, Mode::Range);
    for row in ["Brush size", "Brush flow"].into_iter().chain(RANGE_ROWS) {
        assert!(row_of(&h, row).is_some(), "{row}");
    }
    for row in [
        "Brush hardness",
        "Brush angle",
        "Brush crest",
        "Brush scale",
    ] {
        assert!(row_of(&h, row).is_none(), "{row}");
    }
    // The spacing goes from one end of its range to the other.
    assert_eq!(h.state().globe.brush.range_spacing_km, 30.0);
    slide_to_end(&mut h, "Brush spacing", false);
    assert!((h.state().globe.brush.range_spacing_km - 5.0).abs() < 1e-9);
    slide_to_end(&mut h, "Brush spacing", true);
    assert!((h.state().globe.brush.range_spacing_km - 300.0).abs() < 1e-6);
    // The seed stepper sets the seed of the world, as in the Warp mode.
    type_value(&mut h, "Brush seed", "999");
    assert_eq!(h.state().doc.project.world.seed, 999);
    assert_eq!(h.state().globe.world_seed, 999);
    // The erosion is the erosion of the Uplift mode.
    slide_to_end(&mut h, "Brush erosion", false);
    assert_eq!(h.state().globe.brush.erosion, 0.0);
    choose_mode(&mut h, "Uplift");
    assert_eq!(h.state().globe.brush.erosion, 0.0);
    check_controls(&h, "the Range mode");
}

#[test]
fn the_tool_strip_has_the_basin_mode() {
    use vale_app::ui::pad::icons::Icon;
    let basin = (panels::BASIN, Icon::Basin, Mode::Basin);
    assert!(ModeGroup::Terrain.modes().contains(&basin));
    assert_eq!(ModeGroup::of(Mode::Basin), ModeGroup::Terrain);
    for size in [BOARDS[0], (1133.0, 744.0)] {
        let mut h = pad(size);
        open_group(&mut h, ModeGroup::Terrain);
        let flyout = h.state().pad.flyouts.rect.unwrap();
        // The flyout scrolls to its last row.
        let from = flyout.center();
        drag(&mut h, from, from - vec2(0.0, 0.4 * flyout.height()), None);
        let row = control(&h, "Basin").unwrap();
        assert!(flyout.contains_rect(row), "{size:?}: {row:?}");
        tap(&mut h, "Basin");
        let s = h.state();
        assert_eq!(
            (s.globe.tool, s.globe.brush.mode),
            (Tool::Brush, Mode::Basin)
        );
        assert_eq!(s.pad.brush_faces[1], Some(("Basin", Icon::Basin)));
        assert_eq!(toggled(&h, TERRAIN), Some(true));
        check_controls(&h, &format!("{size:?} with the Basin mode"));
    }
}

/// The rows of the basin mode in the brush panel.
const BASIN_ROWS: [&str; 10] = [
    "Brush strength",
    "Brush density",
    "Brush age",
    "Brush lakes",
    "Brush river cut",
    "Brush uplift",
    "Brush erosion",
    "Brush seed",
    "Brush wind",
    "Brush rain shadow",
];

#[test]
fn the_brush_panel_has_the_sliders_of_the_basin_mode() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush density").is_none());
    choose_mode(&mut h, "Basin");
    assert_eq!(h.state().globe.brush.mode, Mode::Basin);
    // The rows show as the panel scrolls down.
    let rows: Vec<&str> = BASIN_ROWS.iter().copied().chain(["Brush size"]).collect();
    let mut seen = vec![false; rows.len()];
    for _ in 0..8 {
        for (row, seen) in rows.iter().zip(&mut seen) {
            *seen |= row_of(&h, row).is_some();
        }
        scroll_brush_to(&mut h, "Brush rain shadow");
    }
    for (row, seen) in rows.iter().zip(&seen) {
        assert!(seen, "{row}");
    }
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Basin");
    // The pressure sets the radius of the band, so the mode has no flow.
    for row in [
        "Brush hardness",
        "Brush flow",
        "Brush spacing",
        "Brush channel width",
        "Brush floodplain",
        "Brush angle",
    ] {
        assert!(row_of(&h, row).is_none(), "{row}");
    }
    // The density goes from one end of its range to the other.
    assert_eq!(h.state().globe.brush.basin_density_km, 40.0);
    slide_to_end(&mut h, "Brush density", false);
    assert!((h.state().globe.brush.basin_density_km - 10.0).abs() < 1e-9);
    slide_to_end(&mut h, "Brush density", true);
    assert!((h.state().globe.brush.basin_density_km - 500.0).abs() < 1e-6);
    // The river cut goes from 0 to 1, and the switch turns off the uplift.
    assert_eq!(h.state().globe.brush.basin_river_cut, 0.3);
    scroll_brush_to(&mut h, "Brush uplift");
    slide_to_end(&mut h, "Brush river cut", false);
    assert_eq!(h.state().globe.brush.basin_river_cut, 0.0);
    slide_to_end(&mut h, "Brush river cut", true);
    assert_eq!(h.state().globe.brush.basin_river_cut, 1.0);
    assert!(h.state().globe.brush.basin_uplift);
    tap(&mut h, "Brush uplift");
    assert!(!h.state().globe.brush.basin_uplift);
    // The seed stepper sets the seed of the world.
    scroll_brush_to(&mut h, "Brush seed");
    type_value(&mut h, "Brush seed", "999");
    assert_eq!(h.state().globe.world_seed, 999);
    check_controls(&h, "the Basin mode");
}

#[test]
fn the_ocean_ridge_panel_has_no_buttons_before_a_stroke() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Ocean ridge");
    // The hint and the buttons show only while a ridge is held.
    assert!(h.query_by_label(panels::HELD_HINT).is_none());
    assert!(control(&h, panels::APPLY).is_none());
    assert!(control(&h, panels::DISCARD).is_none());
    check_controls(&h, "the Ocean ridge mode");
}

#[test]
fn the_basin_panel_has_no_held_buttons_before_a_stroke() {
    for size in [BOARDS[0], BOARDS[1]] {
        let mut h = pad(size);
        tap(&mut h, "Brush settings");
        choose_mode(&mut h, "Basin");
        // The card of a held basin shows only after the first stroke.
        for name in [panels::DISCARD, panels::APPLY] {
            assert!(control(&h, name).is_none(), "{size:?}: {name}");
        }
        // The size sets the radius of the band of the area.
        assert!(control(&h, STRIP_SIZE).is_some(), "{size:?}");
        check_controls(&h, &format!("{size:?} before a stroke"));
    }
}

#[test]
fn the_range_mode_fits_on_the_smallest_ipad() {
    let mut h = pad((1133.0, 744.0));
    let screen = h.state().pad.rects.unwrap().screen;
    open_group(&mut h, ModeGroup::Terrain);
    let menu = h.state().pad.flyouts.rect.unwrap();
    let from = menu.center();
    drag(&mut h, from, from - vec2(0.0, 0.4 * menu.height()), None);
    tap(&mut h, "Range");
    tap(&mut h, "Brush settings");
    // Each row of the panel shows, and the rows below the first ones scroll
    // up. A scroll changes no value.
    let brush = h.state().globe.brush;
    let (_, panel) = h.state().pad.panels[0];
    assert!(screen.contains_rect(panel), "{panel:?}");
    let rows = ["Brush size", "Brush flow"].into_iter().chain(RANGE_ROWS);
    for row in rows.chain(["Brush floor", "Brush ceiling"]) {
        for _ in 0..4 {
            if row_of(&h, row).is_some_and(|rect| panel.contains_rect(rect)) {
                break;
            }
            let from = control(&h, "Brush flow")
                .or_else(|| control(&h, "Brush rain shadow"))
                .unwrap()
                .center();
            drag(&mut h, from, from - vec2(4.0, 120.0), None);
        }
        let rect = row_of(&h, row).unwrap_or_else(|| panic!("no control `{row}`"));
        assert!(panel.contains_rect(rect), "{row}: {rect:?} in {panel:?}");
        check_controls(&h, &format!("744 high with the Range panel at {row}"));
    }
    assert_eq!(h.state().globe.brush, brush);
}

#[test]
fn the_brush_panel_has_the_channel_rows_of_the_carve_and_erode_modes() {
    let (width, plain) = ("Brush channel width", "Brush floodplain");
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    for (mode, rows) in [
        ("Lower", [false, false]),
        ("Carve", [true, true]),
        ("Erode", [true, false]),
        ("Range", [false, false]),
        ("Basin", [false, false]),
        ("Noise", [false, false]),
        ("Push", [false, false]),
    ] {
        choose_mode(&mut h, mode);
        let shown = [row_of(&h, width).is_some(), row_of(&h, plain).is_some()];
        assert_eq!(shown, rows, "{mode}");
    }
    choose_mode(&mut h, "Carve");
    assert_eq!(h.state().globe.brush.mode, Mode::Carve);
    check_controls(&h, "the Carve mode");
    // The channel width goes from one end of its range to the other, and
    // its buttons go through 1, 2, 5, 10.
    let brush = h.state().globe.brush;
    assert_eq!((brush.channel_km, brush.floodplain_km), (0.6, 10.0));
    step(&mut h, width, true);
    assert!((h.state().globe.brush.channel_km - 1.0).abs() < 1e-9);
    type_value(&mut h, width, "0");
    assert!((h.state().globe.brush.channel_km - 0.05).abs() < 1e-9);
    type_value(&mut h, width, "99");
    assert!((h.state().globe.brush.channel_km - 10.0).abs() < 1e-6);
    // The floodplain has steps of 1 km.
    type_value(&mut h, plain, "999");
    assert_eq!(h.state().globe.brush.floodplain_km, 100.0);
    step(&mut h, plain, false);
    assert_eq!(h.state().globe.brush.floodplain_km, 99.0);
    type_value(&mut h, plain, "12.4");
    assert_eq!(h.state().globe.brush.floodplain_km, 12.0);
    // The Erode mode has the same channel width.
    choose_mode(&mut h, "Erode");
    assert!((h.state().globe.brush.channel_km - 10.0).abs() < 1e-6);
    check_controls(&h, "the Erode mode");
}

/// Writes an image of the brush panel in the ocean ridge mode, for a person
/// to look at.
#[test]
#[ignore]
fn screenshot_of_the_ocean_ridge_panel() {
    let mut state = state();
    state.add_height();
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = vale_app::headless::ui_harness(state, (1194.0, 834.0), 2.0, setup);
    h.run_steps(3);
    open_group(&mut h, ModeGroup::Terrain);
    h.render()
        .unwrap()
        .save("../../target/app/ocean-ridge-more.png")
        .unwrap();
    tap(&mut h, "Ocean ridge");
    tap(&mut h, "Brush settings");
    h.render()
        .unwrap()
        .save("../../target/app/ocean-ridge-panel.png")
        .unwrap();
}

#[test]
fn the_globe_does_not_move_when_you_touch_a_card() {
    for size in BOARDS {
        let mut h = pad(size);
        open_panel(&mut h, "Layers");
        let before = h.state().globe.view;
        let screen = h.state().globe.rect;
        if control(&h, "Workspace").is_some() {
            tap(&mut h, "Workspace");
            let menu = h.state().pad.menu_rect.unwrap();
            drag(
                &mut h,
                menu.left_top() + vec2(3.0, 3.0),
                screen.center(),
                None,
            );
            assert_eq!(h.state().globe.view, before, "{size:?}: the menu");
            // A touch outside the menu closes it.
            assert!(h.state().pad.menu);
            tap(&mut h, "Close Layers");
            assert!(!h.state().pad.menu);
            open_panel(&mut h, "Layers");
        }
        // The Move tool has no context strip.
        h.state_mut().globe.tool = Tool::Pan;
        h.run_steps(2);
        for card in cards(&h) {
            for from in [card.center(), card.left_top() + vec2(3.0, 3.0)] {
                let to = screen.center();
                // A finger, and then a pen in the Move tool. Each one turns the globe on the canvas.
                h.state_mut().globe.tool = Tool::Pan;
                drag(&mut h, from, to, None);
                drag(&mut h, from, to, Some(0.5));
                assert_eq!(
                    h.state().globe.view,
                    before,
                    "{size:?}: {card:?} from {from:?}"
                );
            }
        }
        // The same touch on the canvas turns the globe.
        let from = pos2(screen.center().x + 20.0, 250.0);
        drag(&mut h, from, from + vec2(40.0, 30.0), None);
        assert_ne!(h.state().globe.view, before, "{size:?}");
    }
}

#[test]
fn one_finger_turns_the_globe_and_two_fingers_zoom_it() {
    let mut h = pad(BOARDS[0]);
    assert_eq!(h.state().globe.tool, Tool::Brush);
    let c = h.state().globe.rect.center();
    let before = h.state().globe.view;
    drag(&mut h, c, c + vec2(60.0, 0.0), None);
    let turned = h.state().globe.view;
    assert_ne!(turned.rot, before.rot);
    assert_eq!(turned.zoom, before.zoom);

    let finger = |h: &mut Pad, id: u64, phase: egui::TouchPhase, pos: Pos2| {
        h.event(egui::Event::Touch {
            device_id: egui::TouchDeviceId(0),
            id: egui::TouchId(id),
            phase,
            pos,
            force: None,
        });
    };
    let (a, b) = (c - vec2(50.0, 0.0), c + vec2(50.0, 0.0));
    finger(&mut h, 1, egui::TouchPhase::Start, a);
    finger(&mut h, 2, egui::TouchPhase::Start, b);
    h.step();
    finger(&mut h, 1, egui::TouchPhase::Move, a - vec2(50.0, 0.0));
    finger(&mut h, 2, egui::TouchPhase::Move, b + vec2(50.0, 0.0));
    h.step();
    finger(&mut h, 1, egui::TouchPhase::End, a - vec2(50.0, 0.0));
    finger(&mut h, 2, egui::TouchPhase::End, b + vec2(50.0, 0.0));
    h.step();
    assert!(h.state().globe.view.zoom > turned.zoom * 1.5);
}

/// One test at a time makes a wgpu device.
fn one_gpu_test() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The layout on the wgpu renderer, with a height layer that the pen paints.
fn gpu_pad(size: (f32, f32)) -> Pad {
    let mut state = state();
    state.globe.set_face_size(256);
    state.add_height();
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let size = (f64::from(size.0), f64::from(size.1));
    let mut h = headless::ui_harness(state, size, 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(3);
    h
}

fn settle(h: &mut Pad) {
    for _ in 0..400 {
        h.step();
        if !h.state().globe.busy() {
            return;
        }
    }
    panic!("the stroke did not end");
}

/// A harness with the Brush and Layers panels open, in greyscale, and with a
/// globe that covers the screen. `level` gives the level at a longitude in
/// degrees.
fn glass_pad(level: impl Fn(f64) -> u16) -> Pad {
    glass_pad_on(BOARDS[0], level)
}

/// `glass_pad` on a screen of `size`.
fn glass_pad_on(size: (f32, f32), level: impl Fn(f64) -> u16) -> Pad {
    let mut h = gpu_pad(size);
    let state = h.state_mut();
    // The vector layers of the sample world are hidden.
    let layers: Vec<_> = state.doc.project.layers().iter().map(|l| l.id).collect();
    for id in layers {
        let raster = matches!(
            state.doc.project.layer(id).unwrap().kind,
            LayerKind::Raster(_)
        );
        state.set_layer_visible(id, raster);
    }
    state.pad.docks.world.open_new(Panel::Brush);
    state.pad.docks.world.open_new(Panel::Layers);
    show_as(state, RasterDisplay::Grey);
    let globe = &mut state.globe;
    globe.preview.graticule = false;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.view.zoom = 3.0;
    let n = globe.map.face_size();
    for face in 0..6 {
        for (x, y) in (0..n).flat_map(|y| (0..n).map(move |x| (x, y))) {
            let d = globe.map.texel_dir(face, x, y);
            let level = level(d[1].atan2(d[0]).to_degrees());
            globe.map.set(face, x, y, level);
        }
    }
    h.run_steps(3);
    h
}

/// The red values of a row of pixels near the bottom of a card, inside its
/// round corners. No control is there.
fn card_row(image: &image::RgbaImage, card: Rect) -> Vec<i32> {
    let y = card.bottom() as u32 - 3;
    let (left, right) = (card.left() as u32 + 16, card.right() as u32 - 16);
    let red = |x| i32::from(image.get_pixel(x, y).0[0]);
    (left..right).map(red).collect()
}

fn difference(a: &[i32], b: &[i32]) -> i32 {
    a.iter().zip(b).map(|(a, b)| (a - b).abs()).sum()
}

#[test]
#[ignore = "gpu"]
fn each_card_shows_the_canvas_through_its_glass_and_follows_the_globe() {
    let _gpu = one_gpu_test();
    // Light and dark stripes along the meridians, each 6 degrees wide, so
    // that the edge of a stripe is below each card.
    let mut h = glass_pad(|lon| match (lon / 6.0).floor().rem_euclid(2.0) {
        0.0 => u16::MAX,
        _ => 0,
    });
    let cards = cards(&h);
    assert!(cards.len() >= 6);
    let glass = h.render().unwrap();
    std::fs::create_dir_all("../../target/app").unwrap();
    glass.save("../../target/app/test-pad-glass.png").unwrap();
    h.state_mut().globe.glass = false;
    h.run_steps(2);
    let plain = h.render().unwrap();
    h.state_mut().globe.glass = true;
    h.state_mut().globe.view = GlobeView::centered(3.0, 0.0);
    h.state_mut().globe.view.zoom = 3.0;
    h.run_steps(2);
    let turned = h.render().unwrap();

    for card in cards {
        let row = card_row(&glass, card);
        let width = row.len() as i32;
        assert!(
            difference(&row, &card_row(&plain, card)) > width * 2,
            "{card:?}"
        );
        // A turn of half a stripe moves the stripes below the card.
        assert!(
            difference(&row, &card_row(&turned, card)) > width * 2,
            "{card:?}"
        );
    }
}

#[test]
#[ignore = "gpu"]
fn a_form_and_the_banner_show_the_canvas_through_their_glass() {
    let _gpu = one_gpu_test();
    let mut h = glass_pad(|lon| match (lon / 6.0).floor().rem_euclid(2.0) {
        0.0 => u16::MAX,
        _ => 0,
    });
    let text = "Not enough memory to paint Height".to_string();
    h.state_mut().memory_note = Some((RasterId(0), text));
    h.run_steps(2);
    let banner = h.state().pad.banner.expect("a banner");
    let glass = h.render().unwrap();
    h.state_mut().world_form = Some(WorldForm::properties(&World::default()));
    h.run_steps(3);
    let form = h.ctx.memory(|m| m.area_rect(egui::Id::new("world-form")));
    let form = form.expect("the form");
    let form_glass = h.render().unwrap();
    h.state_mut().globe.glass = false;
    h.run_steps(2);
    let form_plain = h.render().unwrap();
    h.state_mut().world_form = None;
    h.run_steps(3);
    let plain = h.render().unwrap();
    h.state_mut().globe.glass = true;
    h.state_mut().globe.view = GlobeView::centered(3.0, 0.0);
    h.state_mut().globe.view.zoom = 3.0;
    h.run_steps(2);
    let turned = h.render().unwrap();

    let row = card_row(&glass, banner);
    let width = row.len() as i32;
    assert!(difference(&row, &card_row(&plain, banner)) > width * 2);
    assert!(difference(&row, &card_row(&turned, banner)) > width * 2);
    let row = card_row(&form_glass, form);
    let width = row.len() as i32;
    assert!(difference(&row, &card_row(&form_plain, form)) > width * 2);
}

/// The count of the paint callbacks in the last frame. Each glass card has
/// two: its marker and its glass.
fn glass_shapes(h: &Pad) -> usize {
    let shapes = &h.output().shapes;
    let callback = |s: &&egui::epaint::ClippedShape| matches!(s.shape, egui::Shape::Callback(_));
    shapes.iter().filter(callback).count()
}

#[test]
#[ignore = "gpu"]
fn a_lifted_row_is_glass() {
    let _gpu = one_gpu_test();
    let mut h = glass_pad(|_| u16::MAX);
    h.run_steps(30);
    let still = glass_shapes(&h);
    let at = hold(&mut h, "Layer Land");
    assert!(layer_list(&h).lift.is_some());
    h.step();
    // The lifted row adds a marker and its glass.
    assert_eq!(glass_shapes(&h), still + 2);
    touch(&mut h, egui::TouchPhase::End, at, None);
    h.run_steps(3);
}

/// The red values of the bottom row of each card, over a canvas of
/// `level`. `glass`: the cards are glass, else they have a plain fill.
fn glass_rows(glass: bool, level: impl Fn(f64) -> u16) -> (Pad, Vec<Vec<i32>>) {
    let mut h = glass_pad(level);
    h.state_mut().globe.glass = glass;
    h.run_steps(2);
    let image = h.render().unwrap();
    let rows = cards(&h).iter().map(|&c| card_row(&image, c)).collect();
    (h, rows)
}

fn mean(row: &[i32]) -> i32 {
    row.iter().sum::<i32>() / row.len() as i32
}

#[test]
#[ignore = "gpu"]
fn on_glass_the_handle_of_the_dock_joins_the_dock_with_a_smooth_outline() {
    let _gpu = one_gpu_test();
    let mut h = glass_pad(|_| u16::MAX);
    let image = h.render().unwrap();
    std::fs::create_dir_all("../../target/app").unwrap();
    image
        .save("../../target/app/test-pad-glass-handle.png")
        .unwrap();
    let dock = h.state().pad.dock_ui.rect.unwrap();
    let red = |x: f32, y: f32| image.get_pixel(x as u32, y as u32).0[0];
    let (left, middle) = (dock.left(), dock.center().y);
    // The white canvas is grey below the glass.
    assert!(red(left - 40.0, middle) > 240);
    // The capsule of the handle stands out of the left edge of the dock.
    assert!(red(left - 6.0, middle - 20.0) < 160);
    // Past the end of the capsule, the outline curves into the dock.
    assert!(red(left - 1.0, middle + 41.0) < 160);
    // The shadow of the dock darkens the canvas a little there.
    assert!(red(left - 6.0, middle + 60.0) > 200);
}

#[test]
#[ignore = "gpu"]
fn a_glass_card_maps_the_canvas_into_a_band_of_grey() {
    let _gpu = one_gpu_test();
    let (_, plain_black) = glass_rows(false, |_| 0);
    let (_, glass_black) = glass_rows(true, |_| 0);
    let (_, glass_white) = glass_rows(true, |_| u16::MAX);
    for i in 0..glass_black.len() {
        let (plain_black, black, white) = (
            mean(&plain_black[i]),
            mean(&glass_black[i]),
            mean(&glass_white[i]),
        );
        // A dark canvas gets lighter, as the glass has no dark fill. A
        // white canvas stays a mid grey.
        assert!(black > plain_black + 10, "{black} over {plain_black}");
        assert!(white > black + 40 && white < 140, "{white} over {black}");
    }
}

#[test]
#[ignore = "gpu"]
fn a_glass_card_shows_the_canvas_with_a_light_blur() {
    let _gpu = one_gpu_test();
    let stripes = |lon: f64| match (lon / 6.0).floor().rem_euclid(2.0) {
        0.0 => u16::MAX,
        _ => 0,
    };
    let (_, glass) = glass_rows(true, stripes);
    // The stripes show below a card, and the largest step between two
    // pixels is a large part of the range of the row, as the blur is light.
    let sharp = glass
        .iter()
        .filter(|row| {
            let step = row.windows(2).map(|w| (w[0] - w[1]).abs()).max().unwrap();
            let range = row.iter().max().unwrap() - row.iter().min().unwrap();
            range > 30 && step as f32 > 0.08 * range as f32
        })
        .count();
    // A card can be too small for an edge of a stripe below its rim.
    assert!(sharp * 2 > glass.len(), "{sharp} of {}", glass.len());
}

#[test]
#[ignore = "gpu"]
fn the_glass_of_a_card_shows_the_visible_vector_layers_in_the_draw_order() {
    use vale_store::{Feature, Geometry};
    let _gpu = one_gpu_test();
    let mut h = glass_pad(|_| 0);
    // A red polygon covers the side of the globe that faces the view.
    let state = h.state_mut();
    let polygon = state.doc.add_layer(GeometryKind::Polygon);
    let ring = vec![[-80.0, -70.0], [80.0, -70.0], [80.0, 70.0], [-80.0, 70.0]];
    let feature = Feature::new(Geometry::Polygons(vec![vec![ring]]), Default::default());
    assert!(state.doc.project.add_feature(polygon, feature));
    let style = &mut state.doc.entry_mut(polygon).unwrap().style;
    style.set_fill(Some(vale_style::Color::rgb(255, 0, 0)));
    state.touch();
    h.run_steps(2);
    let cards = cards(&h);
    // The red values below the cards, with the polygon shown and hidden.
    let reds = |h: &mut Pad, shown: bool| {
        h.state_mut().set_layer_visible(polygon, shown);
        h.run_steps(2);
        let image = h.render().unwrap();
        let rows: Vec<_> = cards.iter().map(|card| card_row(&image, *card)).collect();
        rows.concat()
    };
    let (red, plain) = (reds(&mut h, true), reds(&mut h, false));
    let width = red.len() as i32;
    assert!(difference(&red, &plain) > width * 20);
    assert!(red.iter().zip(&plain).all(|(r, p)| r >= p));

    // The flat view has the polygon in the glass too. A close view puts
    // the polygon below the cards.
    h.state_mut().globe.world_view = WorldView::Flat;
    h.state_mut().globe.flat.zoom = 3.0;
    let (red, plain) = (reds(&mut h, true), reds(&mut h, false));
    assert!(difference(&red, &plain) > width * 2);
    h.state_mut().globe.flat.zoom = 1.0;
    h.state_mut().globe.world_view = WorldView::Globe;

    // A raster mask cuts the polygon in the glass too. The whole world is
    // below sea level, so a mask of the sea keeps the polygon, and a mask
    // of the land leaves nothing.
    let raster = (h.state().doc.project.layers().iter())
        .find(|l| matches!(l.kind, LayerKind::Raster(_)))
        .unwrap()
        .id;
    let mask = |h: &mut Pad, min, max| {
        let state = h.state_mut();
        let style = &mut state.doc.entry_mut(polygon).unwrap().style.style;
        style.mask = Some(vale_style::Mask::Raster {
            layer: raster,
            min,
            max,
            offset: 0.0,
        });
        state.sync_globe();
    };
    let (red, plain) = (reds(&mut h, true), reds(&mut h, false));
    mask(&mut h, None, Some(0.0));
    let sea = reds(&mut h, true);
    assert!(difference(&sea, &plain) > width * 20);
    assert!(difference(&sea, &red) <= width * 2);
    mask(&mut h, Some(0.0), None);
    assert!(difference(&reds(&mut h, true), &plain) <= width);
    let state = h.state_mut();
    state.doc.entry_mut(polygon).unwrap().style.style.mask = None;
    state.sync_globe();

    // A raster layer above the polygon hides it.
    let world = h.state().doc.project.world_collection();
    let top = h.state().doc.project.layers().len() - 1;
    assert!(h.state_mut().move_in_collection(world, raster, top));
    let (red, plain) = (reds(&mut h, true), reds(&mut h, false));
    assert!(difference(&red, &plain) <= width);
}

#[test]
fn the_keypad_of_the_brush_size_stays_clear_of_the_dock() {
    let mut h = docked(BOARDS[1], &[&[Panel::Brush], &[Panel::Layers]]);
    for width in [340.0, 520.0] {
        h.state_mut().pad.docks.world.width = width;
        h.run_steps(2);
        tap(&mut h, "Brush size value");
        let keypad = h
            .ctx
            .memory(|m| m.area_rect(egui::Id::new("Brush size keypad")))
            .unwrap();
        let dock = h.state().pad.dock_ui.rect.unwrap();
        assert!(!keypad.intersects(dock), "{width}: {keypad:?} {dock:?}");
        tap(&mut h, "Brush size value Done");
    }
}

/// The contrast ratio of two colors, as WCAG defines it.
fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let luminance = |c: [u8; 3]| {
        let linear = c.map(|v| {
            let v = f64::from(v) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
#[ignore = "gpu"]
fn text_on_a_card_is_easy_to_read_over_a_white_canvas() {
    let _gpu = one_gpu_test();
    let mut h = glass_pad(|_| u16::MAX);
    let image = h.render().unwrap();
    let c = h.state().globe.rect.center();
    let canvas = image.get_pixel(c.x as u32, c.y as u32).0;
    assert!(canvas[..3].iter().all(|v| *v > 240), "{canvas:?}");
    for card in cards(&h) {
        // The glass behind the text: the median of the row through the
        // middle of the card, where the text is. Text is a small part of
        // the row.
        let y = card.center().y as u32;
        let mut row: Vec<[u8; 3]> = (card.left() as u32 + 16..card.right() as u32 - 16)
            .map(|x| {
                let p = image.get_pixel(x, y).0;
                [p[0], p[1], p[2]]
            })
            .collect();
        row.sort_by_key(|p| p[0]);
        let fill = row[row.len() / 2];
        // The canvas shows through the card.
        assert!(fill[0] > 55, "{card:?}: {fill:?}");
        for text in [theme::TEXT, theme::MUTE, theme::WARN] {
            let ratio = contrast([text.r(), text.g(), text.b()], fill);
            assert!(ratio >= 4.5, "{card:?}: {ratio:.2} for {text:?}");
        }
    }
}

#[test]
#[ignore = "gpu"]
fn the_pen_paints_on_the_canvas_and_a_panel_stays_open() {
    let _gpu = one_gpu_test();
    let mut h = gpu_pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    tap(&mut h, "Brush settings");
    let c = h.state().globe.rect.center();

    // A pen that starts on a card paints nothing.
    for card in cards(&h) {
        drag(&mut h, card.center(), c, Some(0.5));
        settle(&mut h);
        assert!(!h.state().globe.can_undo(), "{card:?}");
    }
    assert!(control(&h, "Undo").is_none());

    let before = h.state().globe.view;
    drag(&mut h, c - vec2(40.0, 0.0), c + vec2(40.0, 0.0), Some(0.5));
    settle(&mut h);
    assert!(h.state().globe.can_undo());
    assert_eq!(h.state().globe.view, before);
    assert!(h.state().pad.is_open(Panel::Layers));
    assert!(h.state().pad.is_open(Panel::Brush));

    tap(&mut h, "Undo");
    settle(&mut h);
    assert!(!h.state().globe.can_undo());

    // A panel closes with the menu of its tab and with the button that
    // opened it.
    close_panel(&mut h, "Layers");
    assert!(!h.state().pad.is_open(Panel::Layers));
    tap(&mut h, "Brush settings");
    assert!(!h.state().pad.is_open(Panel::Brush));
    toolbox(&mut h);
    toolbox(&mut h);
    assert!(h.state().pad.dock().panes.is_empty());
}

/// A tap of `count` fingers near the middle of the canvas. The first finger
/// is also the pointer. All fingers come down in one frame and go up in the
/// next frame, so the tap is short.
fn tap_fingers(h: &mut Pad, count: u64) {
    let c = h.state().globe.rect.center();
    for phase in [egui::TouchPhase::Start, egui::TouchPhase::End] {
        let events = &mut h.input_mut().events;
        for id in 1..=count {
            let pos = c + vec2(60.0 * id as f32, 0.0);
            events.push(egui::Event::Touch {
                device_id: egui::TouchDeviceId(0),
                id: egui::TouchId(id),
                phase,
                pos,
                force: None,
            });
            if id == 1 {
                events.push(egui::Event::PointerMoved(pos));
                events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: phase == egui::TouchPhase::Start,
                    modifiers: egui::Modifiers::NONE,
                });
            }
        }
        if phase == egui::TouchPhase::End {
            events.push(egui::Event::PointerGone);
        }
        h.step();
    }
    // A tap of two fingers waits until it cannot be the first tap of a
    // double tap.
    let end = h.ctx.input(|i| i.time) + vale_app::globe::nav::DOUBLE_TAP + 0.05;
    while h.ctx.input(|i| i.time) < end {
        h.step();
    }
}

/// Paints three pen strokes over the middle of the canvas. Returns the level
/// of the middle before the first stroke and after each stroke.
fn three_strokes(h: &mut Pad) -> [u16; 4] {
    let c = h.state().globe.rect.center();
    let mut levels = [middle_level(h); 4];
    for i in 1..4 {
        drag(h, c - vec2(40.0, 0.0), c + vec2(40.0, 0.0), Some(0.5));
        settle(h);
        levels[i] = middle_level(h);
        assert!(levels[i] > levels[i - 1], "{levels:?}");
    }
    levels
}

fn middle_level(h: &Pad) -> u16 {
    let globe = &h.state().globe;
    // The first raster layer of the world, or the empty heightmap of a
    // world with no raster layer.
    let first = h.state().doc.project.rasters().first();
    let map = first.and_then(|raster| globe.raster_map(raster.id));
    map.unwrap_or(&globe.map)
        .sample(globe.unproject(globe.rect.center()).unwrap())
}

#[test]
#[ignore = "gpu"]
fn a_new_world_has_an_empty_heightmap_on_the_gpu() {
    let _gpu = one_gpu_test();
    let mut h = gpu_pad(BOARDS[0]);
    let levels = three_strokes(&mut h);
    assert!(h.state().has_raster() && h.state().globe.can_undo());

    h.state_mut().run_action(Action::NewWorld(World::default()));
    h.run_steps(3);
    assert!(!h.state().has_raster() && !h.state().globe.can_undo());
    assert_eq!(middle_level(&h), levels[0]);
    // A stroke on a height layer of the new world starts from the base
    // level and not from the old ground.
    h.state_mut().add_height();
    h.run_steps(2);
    let c = h.state().globe.rect.center();
    drag(&mut h, c - vec2(40.0, 0.0), c + vec2(40.0, 0.0), Some(0.5));
    settle(&mut h);
    let level = middle_level(&h);
    assert!(
        levels[0] < level && level < levels[2],
        "{level} of {levels:?}"
    );
}

#[test]
#[ignore = "gpu"]
fn a_tap_of_two_fingers_is_undo_and_a_tap_of_three_fingers_is_redo() {
    let _gpu = one_gpu_test();
    let mut h = gpu_pad(BOARDS[0]);
    let levels = three_strokes(&mut h);
    let view = h.state().globe.view;
    for level in levels[..3].iter().rev() {
        tap_fingers(&mut h, 2);
        settle(&mut h);
        assert_eq!(middle_level(&h), *level, "undo");
    }
    assert!(!h.state().globe.can_undo());
    // One more tap does nothing.
    tap_fingers(&mut h, 2);
    assert_eq!(middle_level(&h), levels[0]);
    for level in &levels[1..] {
        tap_fingers(&mut h, 3);
        settle(&mut h);
        assert_eq!(middle_level(&h), *level, "redo");
    }
    assert!(!h.state().globe.can_redo());
    // A tap of one finger does nothing, and no tap moves the globe.
    tap_fingers(&mut h, 1);
    assert_eq!(middle_level(&h), levels[3]);
    assert_eq!(h.state().globe.view, view);
}

#[test]
#[ignore = "gpu"]
fn the_undo_button_and_the_redo_button_work() {
    let _gpu = one_gpu_test();
    let mut h = gpu_pad(BOARDS[0]);
    assert!(control(&h, "Undo").is_none() && control(&h, "Redo").is_none());
    let levels = three_strokes(&mut h);
    assert!(control(&h, "Redo").is_none());
    for level in levels[..3].iter().rev() {
        tap(&mut h, "Undo");
        settle(&mut h);
        assert_eq!(middle_level(&h), *level, "undo");
    }
    assert!(control(&h, "Undo").is_none());
    for level in &levels[1..] {
        tap(&mut h, "Redo");
        settle(&mut h);
        assert_eq!(middle_level(&h), *level, "redo");
    }
    assert!(control(&h, "Redo").is_none());
    // A new stroke removes the redo steps.
    tap(&mut h, "Undo");
    settle(&mut h);
    assert!(control(&h, "Redo").is_some());
    let c = h.state().globe.rect.center();
    drag(&mut h, c - vec2(40.0, 0.0), c + vec2(40.0, 0.0), Some(0.5));
    settle(&mut h);
    assert!(control(&h, "Redo").is_none());
}

/// A start of the app with a project file. The heightmap comes from the
/// file, if the file has one.
fn file_pad(path: &std::path::Path) -> Pad {
    let mut state = state();
    let session = Session::open(path, &mut state.doc).unwrap();
    state.globe.set_face_size(256);
    state.open_rasters(session.load_maps().unwrap());
    state.session = Some(session);
    // The pen paints the height layer.
    state.select_height();
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let size = (f64::from(BOARDS[0].0), f64::from(BOARDS[0].1));
    let mut h = headless::ui_harness(state, size, 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(3);
    h.state_mut().save_tick(false, std::time::Instant::now());
    h
}

/// Runs frames with the save of the app until the brush is idle.
fn settle_and_save(h: &mut Pad) {
    for _ in 0..400 {
        h.step();
        h.state_mut().save_tick(false, std::time::Instant::now());
        if !h.state().globe.busy() {
            return;
        }
    }
    panic!("the brush did not become idle");
}

/// The iPad test of the undo log: paint, stop the app with no exit call,
/// start it, and undo.
#[test]
#[ignore = "gpu"]
fn the_undo_button_works_after_the_app_stops_and_starts() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut h = file_pad(&path);
    assert!(control(&h, "Undo").is_none());
    let c = h.state().globe.rect.center();
    let mut levels = [middle_level(&h); 3];
    for i in 1..3 {
        drag(&mut h, c - vec2(40.0, 0.0), c + vec2(40.0, 0.0), Some(0.5));
        settle_and_save(&mut h);
        levels[i] = middle_level(&h);
        assert!(levels[i] > levels[i - 1], "{levels:?}");
    }
    // The file has the steps, and the heightmap has none in memory.
    assert!(!h.state().globe.can_undo() && h.state().can_undo());
    drop(h);

    let mut h = file_pad(&path);
    assert_eq!(middle_level(&h), levels[2]);
    assert!(control(&h, "Redo").is_none());
    // Each stroke is one step.
    for level in levels[..2].iter().rev() {
        tap(&mut h, "Undo");
        settle_and_save(&mut h);
        assert_eq!(middle_level(&h), *level, "undo");
    }
    assert!(control(&h, "Undo").is_none());
    tap(&mut h, "Redo");
    settle_and_save(&mut h);
    assert_eq!(middle_level(&h), levels[1]);
    drop(h);

    let mut h = file_pad(&path);
    assert_eq!(middle_level(&h), levels[1]);
    tap(&mut h, "Redo");
    settle_and_save(&mut h);
    assert_eq!(middle_level(&h), levels[2]);
    assert!(control(&h, "Redo").is_none());
}

/// While an undo runs on the thread of the file, the pen does not paint.
/// A test frame does not call `save_tick`, so the undo runs until the test
/// calls it.
#[test]
#[ignore = "gpu"]
fn the_pen_does_not_paint_while_an_undo_runs() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let mut h = file_pad(&dir.path().join("project.gpkg"));
    h.state_mut().wait_steps = false;
    let level_at = |h: &Pad, pos: Pos2| {
        let globe = &h.state().globe;
        let first = h.state().doc.project.rasters().first();
        let map = first.and_then(|raster| globe.raster_map(raster.id));
        map.unwrap_or(&globe.map)
            .sample(globe.unproject(pos).unwrap())
    };
    let c = h.state().globe.rect.center();
    // The first stroke makes the height layer.
    let first = c - vec2(0.0, 120.0);
    drag(
        &mut h,
        first - vec2(40.0, 0.0),
        first + vec2(40.0, 0.0),
        Some(0.5),
    );
    settle_and_save(&mut h);
    let level = middle_level(&h);
    drag(&mut h, c - vec2(40.0, 0.0), c + vec2(40.0, 0.0), Some(0.5));
    settle_and_save(&mut h);
    assert!(middle_level(&h) > level);
    let away = c + vec2(0.0, 120.0);
    let level_away = level_at(&h, away);
    h.state_mut().undo();
    assert!(h.state().stepping());
    drag(
        &mut h,
        away - vec2(40.0, 0.0),
        away + vec2(40.0, 0.0),
        Some(0.5),
    );
    for _ in 0..20 {
        h.step();
    }
    assert!(!h.state().globe.busy());
    assert_eq!(level_at(&h, away), level_away);
    while h.state().stepping() {
        h.state_mut().save_tick(false, std::time::Instant::now());
        std::thread::sleep(vale_app::session::STEP_POLL);
    }
    settle_and_save(&mut h);
    assert_eq!(middle_level(&h), level);
    assert_eq!(level_at(&h, away), level_away);
    assert!(h.state().can_redo());
}

#[test]
fn the_view_popover_switches_the_view_and_the_tool_and_the_panels_stay() {
    let mut h = pad(BOARDS[0]);
    choose_mode(&mut h, "Lower");
    open_panel(&mut h, "Layers");
    tap(&mut h, "Brush settings");
    let panels = h.state().pad.panels.clone();
    assert_eq!(panels.len(), 2);
    for (name, view) in [("Flat", WorldView::Flat), ("Globe", WorldView::Globe)] {
        tap_in_view(&mut h, name);
        let s = h.state();
        assert_eq!(s.globe.world_view, view);
        assert_eq!(toggled(&h, name), Some(true));
        assert_eq!(s.workspace, Workspace::Globe);
        assert_eq!(
            (s.globe.tool, s.globe.brush.mode),
            (Tool::Brush, Mode::Lower)
        );
        assert_eq!(s.pad.panels, panels);
        // The popover stays open.
        assert!(s.pad.view_menu);
    }
}

#[test]
fn the_view_popover_opens_the_list_of_the_projections_of_the_flat_view() {
    use vale_sphere::ProjectionKind;
    let mut h = pad(BOARDS[0]);
    assert!(control(&h, PROJECTION).is_none());
    choose_mode(&mut h, "Lower");
    tap(&mut h, VIEW);
    assert!(control(&h, PROJECTION).is_none());
    tap(&mut h, "Flat");
    // The popover is above the card of the readout, at its left edge.
    let menu = h.state().pad.view_menu_rect.unwrap();
    let card = h.state().pad.view_rect.unwrap();
    assert_eq!(menu.left(), card.left());
    assert!(menu.bottom() < card.top());
    assert!(menu.contains_rect(control(&h, PROJECTION).unwrap()));

    tap(&mut h, PROJECTION);
    // On a wide screen, the list is at the right of the popover.
    let list = h.state().pad.projections_rect.unwrap();
    assert!(list.left() > menu.right());
    assert_eq!(list.bottom(), menu.bottom());
    for kind in ProjectionKind::ALL {
        assert!(list.contains_rect(control(&h, kind.name()).unwrap()));
    }
    check_controls(&h, "with the projections");
    tap(&mut h, "Equal Earth");
    let s = h.state();
    assert_eq!(s.globe.flat.spec().kind, ProjectionKind::EqualEarth);
    assert!(!s.pad.projections && s.pad.projections_rect.is_none());
    assert!(s.pad.view_menu);
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Lower)
    );

    // A touch off the list closes it, and the popover stays. The globe
    // has no list.
    tap(&mut h, PROJECTION);
    tap(&mut h, GRATICULE);
    assert!(!h.state().pad.projections && h.state().pad.view_menu);
    tap(&mut h, PROJECTION);
    tap(&mut h, "Globe");
    assert!(!h.state().pad.projections && control(&h, PROJECTION).is_none());
}

#[test]
fn the_view_popover_has_the_views_and_the_graticule_switch() {
    use vale_app::ui::pad::raster::{self, RIVERS};
    for size in BOARDS {
        let mut h = painted_pad(size);
        for view in WORLD_VIEWS {
            let what = format!("{size:?} {view:?}");
            h.state_mut().globe.world_view = view;
            h.run_steps(2);
            let rects = h.state().pad.rects.unwrap();
            let card = h.state().pad.view_rect.unwrap();
            // A compact screen has the View button in the actions card, and
            // no readout card.
            match rects.top_overlay() {
                true => assert!(rects.actions.contains_rect(card), "{what}"),
                false => assert!(rects.readout.unwrap().contains_rect(card), "{what}"),
            }
            // At rest, the card has the View button and no rows.
            assert!(card.contains_rect(control(&h, VIEW).unwrap()), "{what}");
            for name in view_rows() {
                assert!(control(&h, name).is_none(), "{what}: {name}");
            }
            tap(&mut h, VIEW);
            assert_eq!(toggled(&h, VIEW), Some(true), "{what}");
            let menu = h.state().pad.view_menu_rect.unwrap();
            assert!(rects.screen.contains_rect(menu), "{what}");
            // The rows of the flat view show in the flat view only.
            let flat = view == WorldView::Flat;
            for name in view_rows() {
                let shows = !matches!(name, PROJECTION | RECENTER | RESET) || flat;
                if let Some(row) = control(&h, name) {
                    assert!(menu.contains_rect(row), "{what}: {name}");
                } else if name != RECENTER && name != RESET {
                    // Recenter and Reset view are off until the view moves.
                    assert!(!shows, "{what}: no {name}");
                }
                if !shows {
                    assert!(control(&h, name).is_none(), "{what}: {name}");
                }
            }
            check_controls(&h, &format!("{what} with the View popover"));
            let before = h.state().globe.preview.graticule;
            tap(&mut h, GRATICULE);
            assert_eq!(h.state().globe.preview.graticule, !before, "{what}");
            assert_eq!(toggled(&h, GRATICULE), Some(!before), "{what}");
            tap(&mut h, GRATICULE);
            assert_eq!(h.state().globe.preview.graticule, before, "{what}");
            // The segments change the view.
            let other = if flat { "Globe" } else { "Flat" };
            tap(&mut h, other);
            assert_ne!(h.state().globe.world_view, view, "{what}");
            assert_eq!(toggled(&h, other), Some(true), "{what}");
            // A second tap on the View button closes the popover.
            tap(&mut h, VIEW);
            assert!(!h.state().pad.view_menu, "{what}");
            assert!(h.state().pad.view_menu_rect.is_none(), "{what}");
            h.state_mut().globe.world_view = view;
            h.run_steps(2);
        }

        // The panel of the height layer has the rivers and no graticule.
        open_height(&mut h);
        sheet_up(&mut h);
        let mut rivers = control(&h, RIVERS).is_some();
        for _ in 0..8 {
            if rivers {
                break;
            }
            let card = scroll_part(&h, panel(&h, Panel::Layers).unwrap());
            // A drag up on a row or on the gradient scrolls.
            let inside = |p: &Pos2| p.y > card.top() + 60.0 && p.y < card.bottom() - 10.0;
            let rows = [IMPORT_HEIGHTMAP, EXPORT_GEOTIFF, raster::COLOR_STOPS];
            let points: Vec<Pos2> = rows
                .into_iter()
                .filter_map(|name| control(&h, name))
                .map(|rect| rect.center())
                .collect();
            let from = points
                .into_iter()
                .filter(inside)
                .max_by(|a, b| a.y.total_cmp(&b.y))
                // The margin at the left of the rows scrolls too.
                .unwrap_or(pos2(card.left() + 6.0, card.bottom() - 60.0));
            let to = pos2(from.x, (from.y - 400.0).max(40.0));
            drag(&mut h, from, to, None);
            rivers = control(&h, RIVERS).is_some();
        }
        assert!(rivers, "{size:?}: the panel has no rivers");
    }
}

#[test]
fn the_flat_view_has_rows_that_move_the_center_of_the_projection_and_reset_it() {
    for size in BOARDS {
        let mut h = pad(size);
        h.state_mut().globe.world_view = WorldView::Flat;
        h.run_steps(2);
        let rects = h.state().pad.rects.unwrap();
        // The card of the readout is at the lower left of the canvas. A
        // compact screen has the View button in the top row.
        let card = h.state().pad.view_rect.unwrap();
        match rects.readout {
            Some(readout) => assert_eq!(card.left_bottom(), readout.left_bottom(), "{size:?}"),
            None => assert!(
                rects.top_overlay() && rects.actions.contains_rect(card),
                "{size:?}"
            ),
        }
        assert!(!card.intersects(rects.tools), "{size:?}");
        // The middle of the view is the center of the projection, and the
        // view shows the whole map, so the two actions are off.
        tap(&mut h, VIEW);
        assert!(control(&h, PROJECTION).is_some(), "{size:?}");
        assert!(control(&h, RECENTER).is_none() && control(&h, RESET).is_none());

        // A drag moves the map at the first zoom, with no zoom before it.
        tap(&mut h, VIEW);
        let canvas = h.state().globe.rect;
        let from = canvas.center();
        drag(&mut h, from, from + vec2(-60.0, 0.0), None);
        tap(&mut h, VIEW);
        let menu = h.state().pad.view_menu_rect.unwrap();
        let (recenter, reset) = (control(&h, RECENTER).unwrap(), control(&h, RESET).unwrap());
        assert!(menu.contains_rect(recenter) && menu.contains_rect(reset));
        assert_eq!(recenter.top(), control(&h, PROJECTION).unwrap().bottom());
        assert_eq!(reset.top(), recenter.bottom());
        check_controls(&h, &format!("{size:?} with the center rows"));
        tap(&mut h, RECENTER);
        let flat = &h.state().globe.flat;
        assert!(flat.spec().lon0 > 1.0, "{size:?}: {:?}", flat.spec());
        assert!(control(&h, RECENTER).is_none());

        tap(&mut h, RESET);
        let flat = &h.state().globe.flat;
        assert_eq!((flat.spec().lon0, flat.zoom), (0.0, 1.0));
        assert!(control(&h, RESET).is_none());

        // The globe has no such rows.
        h.state_mut().globe.world_view = WorldView::Globe;
        h.run_steps(2);
        assert!(h.state().pad.view_menu, "{size:?}");
        assert!(control(&h, RECENTER).is_none() && control(&h, RESET).is_none());
        assert!(control(&h, PROJECTION).is_none());
    }
}

#[test]
fn the_readout_at_rest_has_the_view_button_and_the_scale_bar_and_no_place() {
    for size in BOARDS {
        for view in WORLD_VIEWS {
            let what = format!("{size:?} {view:?}");
            let mut h = pad(size);
            h.state_mut().globe.world_view = view;
            h.run_steps(2);
            let rects = h.state().pad.rects.unwrap();
            if rects.top_overlay() {
                // A compact screen has no readout card. The View button is
                // in the actions card, and the scale bar is on the canvas.
                assert_eq!(rects.readout, None, "{what}");
                let view = h.state().pad.view_rect.unwrap();
                assert!(rects.actions.contains_rect(view), "{what}");
                assert_eq!(control(&h, VIEW).unwrap().size(), vec2(44.0, 44.0));
                let scale = h.state().pad.readout_scale.clone();
                assert!(scale.is_some_and(|s| s.ends_with("km")), "{what}");
                assert_eq!(h.state().pad.place_rect, None, "{what}");
                continue;
            }
            let band = rects.readout.unwrap();
            let card = h.state().pad.view_rect.unwrap();
            // One row at the bottom of the band.
            assert_eq!(card.height(), 52.0, "{what}");
            assert_eq!(card.left_bottom(), band.left_bottom(), "{what}");
            let button = control(&h, VIEW).unwrap();
            assert_eq!(button.size(), vec2(44.0, 44.0), "{what}");
            assert!(card.contains_rect(button), "{what}");
            let scale = h.state().pad.readout_scale.clone();
            assert!(scale.is_some_and(|s| s.ends_with("km")), "{what}");
            assert_eq!(h.state().pad.place_rect, None, "{what}");

            // While a finger is down on the canvas, the place shows above
            // the card. A test has no clock, so the place goes when the
            // finger lifts.
            let at = h.state().globe.rect.center() + vec2(30.0, 0.0);
            touch(&mut h, egui::TouchPhase::Start, at, None);
            h.run_steps(2);
            let place = h.state().pad.place_rect.unwrap();
            assert_eq!(place.height(), 34.0, "{what}");
            assert_eq!(place.left(), card.left(), "{what}");
            assert!(
                place.bottom() < card.top() && place.top() >= band.top(),
                "{what}"
            );
            assert!(place.width() < band.width(), "{what}");
            touch(&mut h, egui::TouchPhase::End, at, None);
            h.run_steps(2);
            assert_eq!(h.state().pad.place_rect, None, "{what}");
        }
    }
}

#[test]
fn the_place_shows_while_the_measure_tool_has_a_result() {
    let mut h = pad(BOARDS[0]);
    h.state_mut().globe.tool = Tool::Measure;
    h.run_steps(2);
    assert_eq!(h.state().pad.place_rect, None);
    let measure = &mut h.state_mut().measure;
    measure.add([0.0, 0.0], true);
    measure.add([10.0, 0.0], true);
    h.run_steps(2);
    assert!(h.state().measure_readout().is_some());
    assert!(h.state().pad.place_rect.is_some());
}

#[test]
fn the_place_shows_the_point_under_a_hovering_pen() {
    let mut h = pad(BOARDS[0]);
    let queue = PenQueue::default();
    h.state_mut().globe.pen.queue = Some(queue.clone());
    h.run_steps(2);
    assert_eq!(h.state().pad.place_rect, None);
    let hover = |phase, pos: Pos2| PenEvent {
        phase,
        pos: [pos.x, pos.y],
        force: 0.0,
        altitude: None,
        azimuth: None,
        height: Some(0.4),
        time: 0.0,
        touch: 0,
    };
    let center = h.state().globe.rect.center();
    queue.push([hover(PenPhase::Hover, center)]);
    h.run_steps(2);
    assert!(h.state().pad.place_rect.is_some());
    let [lon, lat] = h.state().cursor_lonlat.unwrap();
    let first = (lon, lat);
    queue.push([hover(PenPhase::Hover, center + vec2(60.0, 0.0))]);
    h.run_steps(2);
    let [lon, _] = h.state().cursor_lonlat.unwrap();
    assert!(lon > first.0, "{lon} {first:?}");
    // A test has no clock, so the place goes when the hover ends.
    queue.push([hover(PenPhase::HoverEnd, center)]);
    h.run_steps(2);
    assert_eq!(h.state().pad.place_rect, None);
}

#[test]
fn a_tap_outside_the_view_popover_closes_it() {
    for size in [BOARDS[0], BOARDS[3]] {
        let mut h = pad(size);
        tap(&mut h, VIEW);
        assert!(h.state().pad.view_menu, "{size:?}");
        // A tap on the canvas closes it.
        let at = h.state().globe.rect.center() + vec2(0.0, -200.0);
        finger_tap_at(&mut h, at);
        assert!(!h.state().pad.view_menu, "{size:?}");
        assert!(control(&h, GRATICULE).is_none(), "{size:?}");
        // A tap on another card closes it.
        tap(&mut h, VIEW);
        tap(&mut h, PANELS);
        assert!(!h.state().pad.view_menu, "{size:?}");
        h.state_mut().pad.panels_menu = false;
        h.run_steps(2);
        // The Atlas workspace has no popover.
        tap(&mut h, VIEW);
        h.state_mut().workspace = Workspace::Atlas;
        h.run_steps(3);
        assert!(!h.state().pad.view_menu, "{size:?}");
        assert!(h.state().pad.view_menu_rect.is_none(), "{size:?}");
        h.state_mut().workspace = Workspace::Globe;
        h.run_steps(3);
        assert!(control(&h, GRATICULE).is_none(), "{size:?}");
    }
}

/// There is no card at the top center: the World view switch and the page
/// card of the Atlas are gone from the top row.
#[test]
fn the_top_row_has_no_center_card() {
    for size in BOARDS {
        for atlas in [false, true] {
            let mut h = pad(size);
            if atlas {
                h.state_mut().workspace = Workspace::Atlas;
                h.run_steps(3);
            }
            let r = h.state().pad.rects.unwrap();
            let what = format!("{size:?} atlas {atlas}");
            let top = Rect::from_min_max(
                pos2(r.workspace.right() + 1.0, r.workspace.top()),
                pos2(r.actions.left() - 1.0, r.workspace.bottom()),
            );
            for c in &h.state().pad.controls {
                assert!(!top.intersects(c.rect), "{what}: {}", c.name);
            }
            use vale_app::ui::pad::atlas::{NEXT_PAGE, PREVIOUS_PAGE};
            // The page card is below the top row. A compact screen has the
            // View button in the actions card, and a larger screen has it in
            // the readout card.
            for name in [PREVIOUS_PAGE, NEXT_PAGE] {
                if let Some(rect) = control(&h, name) {
                    assert!(rect.top() >= r.column_top, "{what}: {name}");
                }
            }
            if let Some(rect) = control(&h, VIEW) {
                match r.top_overlay() {
                    true => assert!(r.actions.contains_rect(rect), "{what}"),
                    false => assert!(rect.top() > r.column_top, "{what}"),
                }
            }
        }
    }
}

#[test]
fn the_top_row_and_the_panels_match_the_landscape_board() {
    let mut h = pad(BOARDS[0]);
    let r = h.state().pad.rects.unwrap();
    assert_eq!(r.class, WidthClass::Wide);
    assert_eq!(r.workspace.min, pos2(0.0, 28.0));
    assert_eq!(r.workspace.height(), 52.0);
    // The Worlds button and a line are at the left of the workspaces.
    assert_eq!(control(&h, WORLDS).unwrap().min, pos2(4.0, 32.0));
    assert_eq!(control(&h, "World").unwrap().min, pos2(57.0, 32.0));
    assert_eq!(control(&h, "Atlas").unwrap().min, pos2(101.0, 32.0));
    assert_eq!(r.workspace.width(), 149.0);
    assert!(control(&h, "Workspace").is_none());
    // The View button is at the lower left of the canvas.
    let view = h.state().pad.view_rect.unwrap();
    assert_eq!(view.min, pos2(72.0, 754.0));
    assert_eq!(control(&h, VIEW).unwrap().min, pos2(76.0, 758.0));
    assert_eq!(
        r.actions,
        Rect::from_min_size(pos2(985.0, 28.0), vec2(209.0, 52.0))
    );
    // Undo, Redo, a line, the Panels button, and the Dock button.
    assert_eq!(control(&h, PANELS).unwrap().min, pos2(1098.0, 32.0));
    for name in ["Layers", "Toolbox", select::ATTRIBUTES] {
        assert!(control(&h, name).is_none(), "{name}");
    }
    // The tool column: six tools, a divider, two sliders, and the Brush
    // button.
    assert_eq!(
        r.tools,
        Rect::from_min_size(pos2(0.0, 92.0), vec2(56.0, 661.0))
    );
    assert_eq!(r.brush, None);
    assert_eq!(
        control(&h, SCULPT).unwrap(),
        Rect::from_min_size(pos2(6.0, 98.0), vec2(44.0, 44.0))
    );
    assert_eq!(
        control(&h, TERRAIN).unwrap(),
        Rect::from_min_size(pos2(6.0, 142.0), vec2(44.0, 44.0))
    );
    assert_eq!(control(&h, "Brush settings").unwrap().min, pos2(6.0, 703.0));

    open_panel(&mut h, "Layers");
    tap(&mut h, "Brush settings");
    // The dock is on the right edge, below the top row.
    let layers = panel(&h, Panel::Layers).unwrap();
    assert_eq!((layers.min, layers.width()), (pos2(854.0, 92.0), 340.0));
    // The header, and the header row and the layer rows of World.
    assert_eq!(layers.height(), 52.0 + 5.0 * 48.0 + 10.0);
    // The action button is at the right end of the header.
    assert_eq!(control(&h, ADD_LAYER).unwrap().min, pos2(1146.0, 96.0));
    // The Brush panel is a pane below a bar.
    let brush = panel(&h, Panel::Brush).unwrap();
    assert_eq!(
        brush.min,
        pos2(854.0, layers.bottom() + vale_app::ui::pad::panes::BAR)
    );
    assert_eq!(brush.width(), 340.0);
    // Toolbox opens below the Brush pane, which gets shorter.
    toolbox(&mut h);
    let layers = panel(&h, Panel::Layers).unwrap();
    let brush = panel(&h, Panel::Brush).unwrap();
    assert_eq!(brush.top(), layers.bottom() + vale_app::ui::pad::panes::BAR);
    let toolbox = panel(&h, Panel::Toolbox).unwrap();
    assert_eq!(
        toolbox.top(),
        panel(&h, Panel::Brush).unwrap().bottom() + vale_app::ui::pad::panes::BAR
    );
    assert!(panel(&h, Panel::Layers).is_some());
}

#[test]
fn the_top_row_and_the_panels_match_the_portrait_board() {
    let mut h = pad(BOARDS[1]);
    let r = h.state().pad.rects.unwrap();
    assert_eq!(r.class, WidthClass::Medium);
    // The workspace buttons are icons, as in the landscape board.
    assert_eq!(control(&h, WORLDS).unwrap().min, pos2(4.0, 32.0));
    assert_eq!(control(&h, "World").unwrap().min, pos2(57.0, 32.0));
    assert!(control(&h, "Workspace").is_none());
    assert_eq!(
        (r.workspace.min, r.workspace.height()),
        (pos2(0.0, 28.0), 52.0)
    );
    assert!(control(&h, VIEW).is_some());
    assert_eq!(r.actions.right(), 834.0);

    toolbox(&mut h);
    let toolbox = panel(&h, Panel::Toolbox).unwrap();
    assert_eq!((toolbox.min, toolbox.width()), (pos2(494.0, 92.0), 340.0));
    tap(&mut h, "Brush settings");
    assert!(h.state().pad.is_open(Panel::Toolbox) && h.state().pad.is_open(Panel::Brush));

    // The workspace buttons change the workspace.
    tap(&mut h, "Atlas");
    assert_eq!(h.state().workspace, Workspace::Atlas);
    tap(&mut h, "World");
    assert_eq!(h.state().workspace, Workspace::Globe);
}

#[test]
fn the_top_row_and_the_panels_match_the_split_view_boards() {
    for size in [BOARDS[2], BOARDS[3]] {
        let mut h = pad(size);
        let r = h.state().pad.rects.unwrap();
        assert_eq!(r.class, WidthClass::Compact);
        assert_eq!(r.workspace.min, pos2(0.0, 28.0));
        assert!(r.workspace.right() < r.actions.left());
        // From 450 points, the tools are a rail at the right margin, 16
        // points from the bottom edge, and the actions card ends 8 points
        // at its left. Below, the control row and the strip are one card
        // at the margins, 16 points from the bottom edge. There is no readout card, and the
        // View button is in the actions card.
        assert_eq!(r.rail, size.0 >= 450.0);
        if r.rail {
            let rail = r.tools;
            assert_eq!(rail.x_range(), (size.0 - 72.0)..=(size.0 - 16.0));
            assert_eq!(rail.bottom(), 818.0);
            assert_eq!(r.actions.right(), rail.left() - 8.0);
            assert!(rail.contains_rect(control(&h, "Brush settings").unwrap()));
            assert!(rail.contains_rect(control(&h, SCULPT).unwrap()));
            assert_eq!(r.bar, None);
        } else {
            assert_eq!(r.actions.right(), size.0);
            let bar = r.bar.unwrap();
            assert_eq!(
                bar,
                Rect::from_min_max(pos2(16.0, bar.top()), pos2(size.0 - 16.0, 818.0))
            );
            assert!(bar.contains_rect(control(&h, "Brush settings").unwrap()));
            assert!(bar.contains_rect(control(&h, SCULPT).unwrap()));
            assert!(r.brush.unwrap().bottom() <= r.tools.top() + 8.0);
        }
        assert_eq!(r.readout, None);
        let view = h.state().pad.view_rect.unwrap();
        assert!(r.actions.contains_rect(view));

        // The menu holds the workspaces, the Worlds row, and the Export row.
        tap(&mut h, "Workspace");
        let menu = h.state().pad.menu_rect.unwrap();
        assert_eq!(
            menu,
            Rect::from_min_size(pos2(16.0, 84.0), vec2(240.0, 243.0))
        );
        let rows = ["World", "Atlas", WORLDS_ROW, EXPORT];
        let tops = rows.map(|name| control(&h, name).unwrap().top());
        assert_eq!(tops, [90.0, 151.0, 212.0, 273.0]);
        assert!(control(&h, "Toolbox").is_none());
        h.state_mut().pad.menu = false;
        h.run_steps(2);
        // The View popover has the views and the list of the projections.
        // The list has no room at the right of the popover, so it takes
        // its place.
        tap_in_view(&mut h, "Flat");
        assert_eq!(h.state().globe.world_view, WorldView::Flat);
        tap(&mut h, PROJECTION);
        let list = h.state().pad.projections_rect.unwrap();
        assert!(Rect::from_min_size(Pos2::ZERO, size.into()).contains_rect(list));
        assert!(list.left() >= 16.0);
        assert!(h.state().pad.view_menu_rect.is_none());
        check_controls(&h, &format!("{size:?} with the projections"));
        tap(&mut h, "Mercator");
        let kind = h.state().globe.flat.spec().kind;
        assert_eq!(kind, vale_sphere::ProjectionKind::Mercator);
        tap(&mut h, "Globe");
        assert_eq!(h.state().globe.world_view, WorldView::Globe);

        // A panel is a sheet, and one sheet shows at a time. It opens 452
        // points above the bottom, and the tools keep their place. On a
        // phone, the sheet grows up from the card of the rows, and the rows
        // are its footer. Beside the rail, the sheet ends 8 points at the
        // left of the rail, and its panel 8 points above its bottom.
        let rows = r;
        open_panel(&mut h, "Layers");
        let r = h.state().pad.rects.unwrap();
        assert_eq!(
            (r.tools, r.brush, r.bar),
            (rows.tools, rows.brush, rows.bar)
        );
        let sheet = match r.rail {
            true => Rect::from_min_max(
                pos2(16.0, 834.0 - 452.0),
                pos2(r.tools.left() - 8.0, 814.0 - 8.0),
            ),
            false => {
                let footer = r.footer.unwrap();
                assert_eq!(Some(footer), rows.bar);
                Rect::from_min_max(
                    pos2(16.0, 834.0 - 452.0),
                    pos2(size.0 - 16.0, footer.top() - 1.0),
                )
            }
        };
        assert_eq!(panel(&h, Panel::Layers), Some(sheet));
        assert_eq!(r.sheet.unwrap().bottom(), 818.0);
        assert_eq!(r.readout, None);
        toolbox(&mut h);
        assert_eq!(h.state().pad.panels, vec![(Panel::Toolbox, sheet)]);
    }
}

#[test]
fn beside_the_rail_the_tool_cells_keep_their_place_in_each_place_of_the_sheet() {
    let mut h = pad(BOARDS[2]);
    let cells = |h: &Pad| [SCULPT, "Pan"].map(|name| control(h, name).unwrap());
    let r = h.state().pad.rects.unwrap();
    assert!(r.rail, "{r:?}");
    let (rail, before) = (r.tools, cells(&h));
    open_panel(&mut h, "Layers");
    for offset in [0.0, -1.0e4, 1.0e4] {
        h.state_mut().pad.sheet.offset = offset;
        h.run_steps(30);
        let r = h.state().pad.rects.unwrap();
        let sheet = r.sheet.unwrap();
        // The sheet is 8 points at the left of the rail, on its bottom
        // line, and the cells of the rail do not move.
        assert_eq!(sheet.right(), rail.left() - 8.0, "{offset}");
        assert_eq!(sheet.bottom(), rail.bottom(), "{offset}");
        assert_eq!(r.tools.bottom(), rail.bottom(), "{offset}");
        assert_eq!(cells(&h), before, "{offset}");
        check_controls(&h, &format!("sheet at {offset}"));
    }
    // At its title row, the sheet is its title row, 8 points above the
    // bottom band. A test has no glass, so the sheet has no grabber space.
    let r = h.state().pad.rects.unwrap();
    let band = r.screen.bottom() - r.bands.bottom;
    let sheet = r.sheet.unwrap();
    assert_eq!(sheet.top(), sheet.bottom().min(band) - 8.0 - 52.0);
    toolbox(&mut h);
    h.state_mut().pad.close(Panel::Toolbox);
    h.state_mut().pad.close(Panel::Layers);
    h.run_steps(30);
    assert_eq!(h.state().pad.rects.unwrap().sheet, None);
    assert_eq!(cells(&h), before);
}

#[test]
fn you_pull_the_sheet_down_to_its_title_row() {
    let mut h = painted_pad(BOARDS[3]);
    open_panel(&mut h, "Layers");
    // The sheet opens 452 points above the bottom, and the rows of the
    // tools are its footer, below its panel.
    let floor = h.state().pad.rects.unwrap().footer.unwrap().top() - 1.0;
    let open = 834.0 - 452.0;
    let sheet = panel(&h, Panel::Layers).unwrap();
    assert_eq!((sheet.top(), sheet.bottom()), (open, floor));
    assert!(control(&h, "Layer Places").is_some());
    assert!(control(&h, "Brush settings").is_some());
    let bar = pos2(150.0, open + 26.0);
    drag(&mut h, bar, bar + vec2(0.0, 250.0), None);
    let sheet = panel(&h, Panel::Layers).unwrap();
    assert_eq!(sheet.top(), floor + 1.0 - 52.0);
    // The title row shows, above the rows of the tools.
    assert!(control(&h, "Layer Places").is_none());
    assert_eq!(control(&h, "Close Layers").unwrap().bottom(), floor - 3.0);
    assert!(control(&h, "Brush settings").is_some());

    // A short pull does not close the sheet, and a pull up opens it.
    let bar = pos2(150.0, sheet.top() + 28.0);
    drag(
        &mut h,
        bar,
        bar - vec2(0.0, sheet.top() - open - 50.0),
        None,
    );
    assert_eq!(panel(&h, Panel::Layers).unwrap().top(), open);
    let bar = pos2(150.0, open + 26.0);
    drag(&mut h, bar, bar + vec2(0.0, 60.0), None);
    assert_eq!(panel(&h, Panel::Layers).unwrap().top(), open);
    // A pull up gives the sheet the full height, below the top row.
    drag(&mut h, bar, bar - vec2(0.0, 300.0), None);
    assert_eq!(panel(&h, Panel::Layers).unwrap().top(), 92.0);
    let bar = pos2(150.0, 118.0);
    drag(&mut h, bar, bar + vec2(0.0, 200.0), None);
    assert_eq!(panel(&h, Panel::Layers).unwrap().top(), open);

    tap(&mut h, "Close Layers");
    assert!(h.state().pad.panels.is_empty());
}

#[test]
fn the_layout_follows_the_turn_of_the_ipad() {
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    tap(&mut h, "Brush settings");
    h.state_mut().pad.dock_mut().panes[0].height = Some(320.0);
    h.state_mut().pad.dock_mut().panes[1].folded = true;
    h.run_steps(3);
    let panes = h.state().pad.dock().panes.clone();
    assert_eq!(panes.len(), 2);
    for size in [BOARDS[1], BOARDS[3], BOARDS[2], BOARDS[0]] {
        h.set_size(size.into());
        h.run_steps(3);
        let screen = Rect::from_min_size(Pos2::ZERO, size.into());
        assert_eq!(h.state().globe.rect, screen);
        check_controls(&h, &format!("turned to {size:?}"));
        // A compact screen does not change the panes: their order, their
        // tabs, their heights, and their folds.
        assert_eq!(h.state().pad.dock().panes, panes, "{size:?}");
        if size.0 < 600.0 {
            let sheet = h.state().pad.dock().sheet().unwrap();
            assert_eq!(sheet.tabs, [Panel::Layers, Panel::Brush], "{size:?}");
            assert_eq!(h.state().pad.panels.len(), 1, "{size:?}");
        }
    }
}

#[test]
fn a_short_window_makes_the_sliders_short_and_then_leaves_them_out() {
    let column = |h: &Pad| h.state().pad.rects.unwrap();
    // The sliders have their full length with room.
    let h = pad((1024.0, 784.0));
    assert_eq!(column(&h).brush_card, BrushCard::Full(120.0));
    check_controls(&h, "784 high");

    // At 744 points high, the sliders are shorter, and they work.
    let mut h = pad((1133.0, 744.0));
    let r = column(&h);
    assert_eq!(r.brush_card, BrushCard::Full(101.5));
    assert_eq!(r.tools.height(), r.column_content);
    let slider = control(&h, STRIP_SIZE).unwrap();
    assert!(slider.height() > slider.width());
    assert!(r.tools.contains_rect(slider));
    let size = h.state().globe.brush.size_points;
    drag(&mut h, slider.center(), slider.center_bottom(), None);
    assert!(h.state().globe.brush.size_points < size);
    slide_to_end(&mut h, STRIP_STRENGTH, false);
    let flow = h.state().globe.brush.strength_m;
    slide_to_end(&mut h, STRIP_STRENGTH, true);
    assert!(h.state().globe.brush.strength_m > flow);
    check_controls(&h, "744 high");

    // With less room, the Brush panel holds the two sliders.
    let mut h = pad((1024.0, 600.0));
    assert_eq!(column(&h).brush_card, BrushCard::Button);
    assert!(control(&h, STRIP_SIZE).is_none() && control(&h, STRIP_STRENGTH).is_none());
    check_controls(&h, "600 high");
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush size").is_some() && control(&h, "Brush flow").is_some());
    check_controls(&h, "600 high with the Brush panel");

    // Then the column scrolls.
    let h = pad((1024.0, 360.0));
    let r = column(&h);
    assert!(r.column_content > r.tools.height());
    assert_eq!(r.tools.bottom(), 360.0 - 20.0 - 8.0);
    check_controls(&h, "360 high");
}

#[test]
fn the_cards_stay_out_of_the_safe_area_of_the_device() {
    let mut h = pad(BOARDS[0]);
    let insets = egui::epaint::MarginF32 {
        left: 0.0,
        right: 0.0,
        top: 40.0,
        bottom: 34.0,
    };
    h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(insets));
    h.run_steps(3);
    let screen = Rect::from_min_size(Pos2::ZERO, BOARDS[0].into());
    assert_eq!(h.state().globe.rect, screen);
    for c in &h.state().pad.controls {
        assert!(
            c.rect.top() >= 40.0 && c.rect.bottom() <= 834.0 - 34.0,
            "{}",
            c.name
        );
    }
}

/// The size of an iPhone 16 in portrait and in landscape, and its safe area:
/// the bands at the top, the right, the bottom, and the left.
const IPHONES: [((f64, f64), [f32; 4]); 2] = [
    ((393.0, 852.0), [59.0, 0.0, 34.0, 0.0]),
    ((852.0, 393.0), [0.0, 59.0, 21.0, 59.0]),
];

#[test]
#[ignore = "gpu"]
fn the_screenshot_of_an_iphone_keeps_the_controls_in_the_safe_area() {
    let _gpu = one_gpu_test();
    std::fs::create_dir_all("../../target/app").unwrap();
    for ((size, [top, right, bottom, left]), name) in
        IPHONES.into_iter().zip(["portrait", "landscape"])
    {
        for panel in [None, Some(Panel::Layers)] {
            let mut state = state();
            state.globe.set_face_size(64);
            state.add_height();
            if let Some(panel) = panel {
                state.pad.open(panel);
            }
            let insets = egui::epaint::MarginF32 {
                left,
                right,
                top,
                bottom,
            };
            let safe = Some(egui::SafeAreaInsets(insets));
            let (image, state) = headless::ui_png_safe(state, size, 1.0, safe, |_| Ok(())).unwrap();
            let what = format!("{name}, {panel:?}");
            assert_eq!(image.dimensions(), (size.0 as u32, size.1 as u32), "{what}");
            let file = match panel {
                None => format!("../../target/app/test-pad-iphone-{name}.png"),
                Some(_) => format!("../../target/app/test-pad-iphone-{name}-layers.png"),
            };
            image.save(file).unwrap();
            let (width, height) = (size.0 as f32, size.1 as f32);
            let controls = &state.pad.controls;
            assert!(controls.len() >= 7, "{what}: {} controls", controls.len());
            for c in controls {
                let r = c.rect;
                assert!(
                    r.top() >= top
                        && r.bottom() <= height - bottom
                        && r.left() >= left
                        && r.right() <= width - right,
                    "{what}: {} is {r:?}",
                    c.name
                );
            }
        }
    }
}

/// The screens of iPhone Duo in each pose, and their safe areas: the bands at
/// the top, the right, the bottom, and the left. The app hides the status
/// bar, so only the home indicator has a band.
const DUO: [(&str, (f64, f64), [f32; 4]); 4] = [
    ("outer-portrait", (466.0, 678.0), [0.0, 0.0, 34.0, 0.0]),
    ("outer-landscape", (678.0, 466.0), [0.0, 0.0, 34.0, 0.0]),
    ("inner-portrait", (669.0, 951.0), [0.0, 0.0, 34.0, 0.0]),
    ("inner-landscape", (951.0, 669.0), [0.0, 0.0, 34.0, 0.0]),
];

#[test]
#[ignore = "gpu"]
fn the_screenshots_of_iphone_duo_keep_the_controls_in_the_safe_area() {
    let _gpu = one_gpu_test();
    std::fs::create_dir_all("../../target/app").unwrap();
    for (name, size, [top, right, bottom, left]) in DUO {
        let mut state = state();
        state.globe.set_face_size(64);
        state.add_height();
        state.pad.open(Panel::Layers);
        let insets = egui::epaint::MarginF32 {
            left,
            right,
            top,
            bottom,
        };
        let safe = Some(egui::SafeAreaInsets(insets));
        let (image, state) = headless::ui_png_safe(state, size, 1.0, safe, |_| Ok(())).unwrap();
        assert_eq!(image.dimensions(), (size.0 as u32, size.1 as u32), "{name}");
        image
            .save(format!("../../target/app/test-pad-duo-{name}.png"))
            .unwrap();
        let (width, height) = (size.0 as f32, size.1 as f32);
        let controls = &state.pad.controls;
        assert!(controls.len() >= 7, "{name}: {} controls", controls.len());
        for c in controls {
            let r = c.rect;
            assert!(
                r.top() >= top
                    && r.bottom() <= height - bottom
                    && r.left() >= left
                    && r.right() <= width - right,
                "{name}: {} is {r:?}",
                c.name
            );
        }
    }
}

/// The screens of the iPhone mockups in portrait, and the change from the
/// drawing screen that each one has.
type PhoneScreen = (&'static str, fn(&mut AppState));

const PHONE_SCREENS: [PhoneScreen; 5] = [
    ("PhoneDraw", |_| {}),
    ("PhoneDrawMenu", |s| s.pad.menu = true),
    ("PhoneDrawLayers", |s| s.pad.open(Panel::Layers)),
    ("PhoneDrawBrush", |s| s.pad.open(Panel::Brush)),
    ("PhoneDrawStyle", |s| {
        let layers = s.doc.project.layers();
        let rivers = layers.iter().find(|l| l.name == "Rivers").unwrap().id;
        s.select(Some(LayerRef::Vector(rivers)));
        s.globe.tool = Tool::Line;
        s.pad.open(Panel::Layers);
        s.pad.layer = Some(LayerRef::Vector(rivers));
        // The style is at the full height.
        s.pad.sheet.offset = -1000.0;
    }),
];

#[test]
#[ignore = "gpu"]
fn the_five_iphone_screens_render_at_393_by_852() {
    let _gpu = one_gpu_test();
    std::fs::create_dir_all("../../target/app").unwrap();
    let (size, [top, right, bottom, left]) = IPHONES[0];
    for (name, change) in PHONE_SCREENS {
        let mut state = state();
        state.globe.set_face_size(64);
        state.add_height();
        state.globe.tool = Tool::Brush;
        state.globe.brush.mode = Mode::Raise;
        let insets = egui::epaint::MarginF32 {
            left,
            right,
            top,
            bottom,
        };
        let safe = Some(egui::SafeAreaInsets(insets));
        let prepare = |s: &mut AppState| {
            change(s);
            Ok(())
        };
        let (image, state) = headless::ui_png_safe(state, size, 1.0, safe, prepare).unwrap();
        assert_eq!(image.dimensions(), (393, 852), "{name}");
        image
            .save(format!("../../target/app/test-{name}.png"))
            .unwrap();
        // An open sheet goes to the bottom of the screen, below the safe
        // area.
        if state.pad.rects.unwrap().sheet.is_some() {
            let x = 196;
            let above = image.get_pixel(x, 852 - bottom as u32 - 6);
            let below = image.get_pixel(x, 851);
            assert_eq!(
                above, below,
                "{name}: the sheet stops above the bottom band"
            );
        }
        let (width, height) = (size.0 as f32, size.1 as f32);
        for c in &state.pad.controls {
            let r = c.rect;
            let inside = r.top() >= top
                && r.bottom() <= height - bottom
                && r.left() >= left
                && r.right() <= width - right;
            assert!(inside, "{name}: {} is {r:?}", c.name);
        }
    }
}

/// The phone with the screen of a mockup of the atlas, the attribute
/// table, the form of a new point, or the start screen.
fn phone_screen(name: &str, dir: &std::path::Path) -> Pad {
    let ((width, height), [top, right, bottom, left]) = IPHONES[0];
    let mut state = state();
    state.globe.set_face_size(64);
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (width, height), 1.0, setup);
    let insets = egui::epaint::MarginF32 {
        left,
        right,
        top,
        bottom,
    };
    h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(insets));
    h.run_steps(3);
    h.state_mut().add_height();
    h.run_steps(2);
    match name {
        "PhoneAtlas" | "PhoneAtlasFrame" => {
            let state = h.state_mut();
            state.workspace = Workspace::Atlas;
            vale_app::ui::atlas::add_frame(state).unwrap();
            if name == "PhoneAtlas" {
                vale_app::ui::atlas::clear_selection(state);
            }
        }
        "PhoneData" => {
            let places = vector(&h, "Places");
            h.state_mut().open_table(places);
        }
        "PhonePoint" => {
            let places = vector(&h, "Places");
            h.state_mut().select(Some(LayerRef::Vector(places)));
            h.run_steps(2);
            quick_tap(&mut h, VECTOR);
            h.state_mut().globe.snap.on = false;
            open_panel(&mut h, select::ATTRIBUTES);
            h.state_mut().pad.sheet.offset = h.state().pad.rects.unwrap().sheet_travel;
            h.run_steps(2);
            let screen = h.state().pad.rects.unwrap().screen;
            pen_tap_at(&mut h, screen.center());
            let fields = h.state().doc.project.layer(places).unwrap().field_names();
            tap(&mut h, &fields[0]);
        }
        "PhoneStart" => {
            for world in ["Kareth", "Isles of Morrow", "The Sundering", "Tidewater"] {
                let path = vale_app::session::new_project_path(dir, world);
                let world = World {
                    name: world.to_string(),
                    ..World::default()
                };
                let project = vale_store::Project::new(world);
                vale_store::ProjectFile::create(&path, &project).unwrap();
            }
            let state = h.state_mut();
            state.projects = Locations::single(dir);
            state.show_projects();
        }
        _ => unreachable!("{name}"),
    }
    h.run_steps(3);
    h
}

#[test]
#[ignore = "gpu"]
fn the_atlas_the_table_the_point_card_and_the_start_screen_render_at_393_by_852() {
    let _gpu = one_gpu_test();
    std::fs::create_dir_all("../../target/app").unwrap();
    let (_, [top, right, bottom, left]) = IPHONES[0];
    for name in [
        "PhoneAtlas",
        "PhoneAtlasFrame",
        "PhoneData",
        "PhonePoint",
        "PhoneStart",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut h = phone_screen(name, dir.path());
        // The globe goes to the GPU in parts. Each render sends one part.
        let mut image = h.render().unwrap();
        for _ in 0..10_000 {
            let globe = &h.state().globe;
            if !globe.busy() && !globe.loading() {
                break;
            }
            h.step();
            image = h.render().unwrap();
        }
        assert_eq!(image.dimensions(), (393, 852), "{name}");
        image
            .save(format!("../../target/app/test-{name}.png"))
            .unwrap();
        if name == "PhoneStart" {
            continue;
        }
        for c in &h.state().pad.controls {
            let r = c.rect;
            let inside = r.top() >= top
                && r.bottom() <= 852.0 - bottom
                && r.left() >= left
                && r.right() <= 393.0 - right;
            assert!(inside, "{name}: {} is {r:?}", c.name);
        }
    }
}

#[test]
fn the_readout_shows_the_place_and_the_elevation() {
    assert_eq!(
        readout_text(Some([24.6, 31.2]), Some("640 m")),
        "24.6°E 31.2°N · 640 m"
    );
    assert_eq!(
        readout_text(Some([-70.04, -8.0]), Some("-120 m")),
        "70.0°W 8.0°S · -120 m"
    );
    assert_eq!(readout_text(None, None), "–");
}

#[test]
#[ignore = "gpu"]
fn the_screenshots_show_the_export_row() {
    let _gpu = one_gpu_test();
    std::fs::create_dir_all("../../target/app").unwrap();
    let dir = tempfile::tempdir().unwrap();
    for (name, size) in [("landscape", (1194.0, 834.0)), ("third", (375.0, 834.0))] {
        let mut state = state();
        state.globe.set_face_size(64);
        state.pad.open(Panel::Layers);
        let height = state.add_height();
        state.pad.layer = Some(LayerRef::Raster(height));
        let paint = |state: &mut AppState| {
            state
                .globe
                .map
                .set(0, 0, 0, Elevation::default().level(100.0));
            let path = dir.path().join("Terra.tif");
            state.run_action(Action::ExportHeightmap(path));
            Ok(())
        };
        let (image, state) = headless::ui_png_with(state, size, 1.0, paint).unwrap();
        image
            .save(format!("../../target/app/test-pad-export-{name}.png"))
            .unwrap();
        let note = state.export_note.unwrap();
        assert!(note.text.starts_with("Exported Terra.tif"), "{}", note.text);
        let rows = &state.pad.controls;
        assert!(rows.iter().any(|c| c.name == EXPORT_GEOTIFF), "{name}");
    }
}

#[test]
#[ignore = "gpu"]
fn the_screenshots_show_the_boards() {
    let _gpu = one_gpu_test();
    std::fs::create_dir_all("../../target/app").unwrap();
    // The name, the size, the open panels, and the state of the menu. The
    // shot "more" has the menu of the More cell in the Weather mode.
    type Shot = (&'static str, (f64, f64), &'static [Panel], bool);
    let shots: [Shot; 6] = [
        ("landscape", (1194.0, 834.0), &[], false),
        ("more", (1194.0, 834.0), &[Panel::Brush], false),
        (
            "open",
            (1194.0, 834.0),
            &[Panel::Brush, Panel::Layers],
            false,
        ),
        ("portrait", (834.0, 1194.0), &[Panel::Toolbox], false),
        ("half", (597.0, 834.0), &[], true),
        ("third", (375.0, 834.0), &[Panel::Layers], false),
    ];
    for (name, size, panels, menu) in shots {
        let mut state = state();
        state.add_height();
        for panel in panels {
            state.pad.docks.world.open_new(*panel);
        }
        state.pad.menu = menu;
        if name == "more" {
            state.pad.flyouts.open = Some(Flyout::Brush(ModeGroup::Terrain));
            state.globe.tool = Tool::Brush;
            state.globe.brush.mode = Mode::Weather;
        }
        let (image, state) = headless::ui_png(state, size, 1.0).unwrap();
        image
            .save(format!("../../target/app/test-pad-{name}.png"))
            .unwrap();
        // The canvas is behind the cards, and a card is not as dark as the canvas.
        let r = state.pad.rects.unwrap();
        let card = image.get_pixel(r.tools.center().x as u32, r.tools.bottom() as u32 - 3);
        // The dock is on the right edge, above the bottom band.
        let y = if r.sheet.is_some() {
            300
        } else {
            size.1 as u32 - 3
        };
        let canvas = image.get_pixel(size.0 as u32 - 3, y);
        assert_eq!(canvas.0, [15, 17, 19, 255], "{name}");
        assert_ne!(card.0, canvas.0, "{name}");
        assert_eq!(state.pad.flyouts.rect.is_some(), name == "more", "{name}");
    }
    // The menu of the new layers, and the panel of a vector layer.
    for (name, size) in [
        ("add", (1194.0, 834.0)),
        ("add-third", (375.0, 834.0)),
        ("layer", (1194.0, 834.0)),
    ] {
        let mut state = state();
        state.pad.open(Panel::Layers);
        if name == "layer" {
            let layers = state.doc.project.layers();
            let rivers = layers.iter().find(|l| l.name == "Rivers").unwrap().id;
            state.pad.layer = Some(LayerRef::Vector(rivers));
        } else {
            state.pad.add = true;
        }
        let (image, state) = headless::ui_png(state, size, 1.0).unwrap();
        image
            .save(format!("../../target/app/test-pad-{name}.png"))
            .unwrap();
        assert_eq!(state.pad.add_rect.is_some(), name != "layer", "{name}");
    }
    // The page of a new field, and the page of a field.
    for (name, page) in [("new-field", Page::NewField), ("field", Page::Field(0))] {
        let mut state = state();
        state.pad.open(Panel::Layers);
        let layers = state.doc.project.layers();
        let rivers = layers.iter().find(|l| l.name == "Rivers").unwrap().id;
        state.pad.layer = Some(LayerRef::Vector(rivers));
        state.pad.page = Some(page);
        let (image, state) = headless::ui_png(state, (1194.0, 834.0), 1.0).unwrap();
        image
            .save(format!("../../target/app/test-pad-{name}.png"))
            .unwrap();
        assert_eq!(state.pad.page, Some(page), "{name}");
    }
}

/// Types text into the field that has the focus, in place of its text.
fn type_text(h: &mut Pad, name: &str, text: &str) {
    tap(h, name);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.event(egui::Event::Text(text.to_owned()));
    h.run_steps(2);
}

/// Opens the menu of the worlds.
fn open_worlds(h: &mut Pad) {
    if h.state().pad.rects.unwrap().class == WidthClass::Compact {
        tap(h, "Workspace");
        tap(h, WORLDS_ROW);
    } else {
        tap(h, WORLDS);
    }
    assert!(h.state().pad.worlds.is_some() && !h.state().pad.menu);
}

#[test]
fn the_menu_of_the_worlds_opens_another_world() {
    for size in BOARDS {
        let dir = tempfile::tempdir().unwrap();
        let earth = dir.path().join("Earth.gpkg");
        let mut h = painted_pad(size);
        let state = h.state_mut();
        state.projects = Locations::single(dir.path());
        state.session = Some(Session::open(&earth, &mut state.doc).unwrap());
        let layers = state.doc.project.layers().len();
        let world = World {
            name: "Pebble".to_string(),
            radius_km: 200.0,
            units: Units::Metric,
            ..World::default()
        };
        state.run_action(Action::NewWorld(world));
        assert!(!state.has_raster());
        h.run_steps(2);

        // The menu lists the two worlds, and the open world is not a new row.
        open_worlds(&mut h);
        let menu = h.state().pad.worlds_rect.unwrap();
        let screen = h.state().pad.rects.unwrap().screen;
        assert!(
            screen.shrink(16.0).contains_rect(menu),
            "{size:?}: {menu:?}"
        );
        let rows = ["Earth (sample)", "Pebble", NEW_WORLD, WORLD_PROPERTIES];
        let tops = rows.map(|name| {
            let row = control(&h, name).unwrap_or_else(|| panic!("{size:?}: no {name}"));
            assert!(menu.contains_rect(row) && row.height() >= 44.0, "{name}");
            row.top()
        });
        assert!(tops.is_sorted(), "{size:?}: {tops:?}");

        tap(&mut h, "Earth (sample)");
        assert!(h.state().pad.worlds.is_none());
        let actions = std::mem::take(&mut h.state_mut().actions);
        assert_eq!(actions, [Action::OpenWorld(earth.clone())]);
        h.state_mut().run_action(actions[0].clone());
        h.run_steps(2);
        let state = h.state();
        assert_eq!(state.doc.project.world.name, "Earth (sample)");
        assert_eq!(state.doc.project.layers().len(), layers);
        assert!(state.has_raster(), "{size:?}");
        assert_eq!(state.session.as_ref().unwrap().path(), earth);

        // A touch off the menu closes it.
        open_worlds(&mut h);
        let off = h.state().globe.rect.right_bottom() - vec2(30.0, 120.0);
        touch(&mut h, egui::TouchPhase::Start, off, None);
        h.step();
        touch(&mut h, egui::TouchPhase::End, off, None);
        h.run_steps(2);
        assert!(h.state().pad.worlds.is_none(), "{size:?}");
    }
}

#[test]
fn the_world_menu_ends_with_export_in_both_workspaces() {
    for size in BOARDS {
        for workspace in [Workspace::Globe, Workspace::Atlas] {
            let mut h = pad(size);
            h.state_mut().workspace = workspace;
            h.run_steps(3);
            let compact = h.state().pad.rects.unwrap().class == WidthClass::Compact;
            if compact {
                // The workspace menu holds the row, after the Worlds row.
                tap(&mut h, "Workspace");
                let menu = h.state().pad.menu_rect.unwrap();
                let rows = ["World", "Atlas", WORLDS_ROW, EXPORT];
                let tops = rows.map(|name| {
                    let row = control(&h, name)
                        .unwrap_or_else(|| panic!("{size:?} {workspace:?}: no {name}"));
                    assert!(menu.contains_rect(row) && row.height() >= 44.0, "{name}");
                    row.top()
                });
                assert!(tops.is_sorted(), "{size:?} {workspace:?}: {tops:?}");
                tap(&mut h, WORLDS_ROW);
                assert!(control(&h, EXPORT).is_none(), "{size:?} {workspace:?}");
                continue;
            }
            open_worlds(&mut h);
            let menu = h.state().pad.worlds_rect.unwrap();
            let export =
                control(&h, EXPORT).unwrap_or_else(|| panic!("{size:?} {workspace:?}: no Export"));
            assert!(menu.contains_rect(export), "{size:?} {workspace:?}");
            let rows = h
                .state()
                .pad
                .controls
                .iter()
                .filter(|c| menu.contains_rect(c.rect));
            let last = rows.map(|c| c.rect.top()).fold(0.0, f32::max);
            assert_eq!(export.top(), last, "{size:?} {workspace:?}");
            assert!(export.top() > control(&h, WORLD_PROPERTIES).unwrap().bottom());
            tap(&mut h, EXPORT);
            assert!(h.state().export_form.is_some(), "{size:?} {workspace:?}");
        }
    }
}

#[test]
fn the_dark_fill_of_a_form_covers_the_chrome() {
    type Open = fn(&mut AppState);
    let forms: [(&str, Open); 3] = [
        ("export-form", |s| s.export_form = Some(ExportForm::new(s))),
        ("world-form", |s| {
            s.world_form = Some(WorldForm::new_world())
        }),
        ("raster-form", |s| s.raster_form = Some(RasterForm::open(s))),
    ];
    for size in BOARDS {
        for workspace in [Workspace::Globe, Workspace::Atlas] {
            for (card, open) in forms {
                // The raster form opens from the Layers panel of the World
                // workspace.
                if card == "raster-form" && workspace == Workspace::Atlas {
                    continue;
                }
                let mut h = pad(size);
                h.state_mut().workspace = workspace;
                h.run_steps(3);
                open(h.state_mut());
                h.run_steps(3);
                let card = egui::Id::new(card);
                let scrim = card.with("scrim");
                let what = format!("{size:?} {workspace:?} {card:?}");
                let shown: Vec<egui::LayerId> = h.ctx.memory(|m| {
                    m.layer_ids()
                        .filter(|l| l.order == egui::Order::Foreground)
                        .filter(|l| m.areas().is_visible(l))
                        .collect()
                });
                let n = shown.len();
                assert!(n >= 2, "{what}");
                assert_eq!(shown[n - 1].id, card, "{what}");
                assert_eq!(shown[n - 2].id, scrim, "{what}");
            }
        }
    }
}

/// True if `r` is the dark fill of a form: black, see-through, and at
/// least as wide as the screen in the safe area.
fn is_fill(r: &egui::epaint::RectShape) -> bool {
    let black = r.fill.r() == 0 && r.fill.g() == 0 && r.fill.b() == 0;
    black && r.fill.a() > 0 && r.fill.a() < 255 && r.rect.width() >= BOARDS[0].0
}

/// The layers of the middle and the foreground that the last frame
/// painted above the dark fill of the export form, and the rect of the
/// fill with its clip.
fn above_the_fill(h: &Pad) -> (Vec<egui::Id>, Option<Rect>) {
    let card = egui::Id::new(export_form::CARD);
    let scrim = card.with("scrim");
    let above = h.ctx.memory(|m| {
        let shown: Vec<egui::LayerId> = (m.layer_ids())
            .filter(|l| matches!(l.order, egui::Order::Middle | egui::Order::Foreground))
            .filter(|l| m.areas().is_visible(l))
            .collect();
        let at = shown.iter().position(|l| l.id == scrim);
        at.map_or_else(Vec::new, |at| {
            shown[at + 1..].iter().map(|l| l.id).collect()
        })
    });
    let fill = (h.output().shapes.iter()).find_map(|c| match &c.shape {
        egui::Shape::Rect(r) if is_fill(r) => Some(r.rect.intersect(c.clip_rect)),
        _ => None,
    });
    (above, fill)
}

#[test]
fn the_dark_fill_covers_the_screen_while_the_menu_closes_and_the_form_opens() {
    let size = BOARDS[0];
    let mut h = pad(size);
    let insets = egui::epaint::MarginF32 {
        left: 0.0,
        right: 0.0,
        top: BANDS.0,
        bottom: BANDS.1,
    };
    h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(insets));
    h.state_mut().workspace = Workspace::Atlas;
    h.run_steps(3);
    open_panel(&mut h, "Layers");
    assert!(h.state().pad.is_open(Panel::Layers));
    // The springs run.
    h.state_mut().headless = false;
    h.run_steps(30);
    open_worlds(&mut h);
    h.run_steps(30);
    let pos = control(&h, EXPORT).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, pos, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, pos, None);
    let screen = Rect::from_min_size(Pos2::ZERO, size.into());
    let card = egui::Id::new(export_form::CARD);
    let mut seen = false;
    for frame in 0..60 {
        h.step();
        let (above, fill) = above_the_fill(&h);
        let Some(fill) = fill else {
            // The fill shows from its second frame.
            assert!(frame < 2 && !seen, "{frame}: no fill");
            continue;
        };
        seen = true;
        assert_eq!(above, [card], "{frame}: the layers above the fill");
        assert!(
            fill.contains_rect(screen),
            "{frame}: the fill covers {fill:?}"
        );
    }
    assert!(seen && h.state().export_form.is_some());
}

#[test]
fn the_export_row_opens_the_export_form() {
    for size in BOARDS {
        let mut h = pad(size);
        h.state_mut().workspace = Workspace::Atlas;
        h.run_steps(3);
        let rects = h.state().pad.rects.unwrap();
        if rects.class == WidthClass::Compact {
            tap(&mut h, "Workspace");
        } else {
            tap(&mut h, WORLDS);
        }
        tap(&mut h, EXPORT);
        assert!(h.state().export_form.is_some(), "{size:?}");
        assert!(h.state().pad.worlds.is_none() && !h.state().pad.menu);
        h.run_steps(2);
        let id = egui::Id::new("export-form");
        let form = h.ctx.memory(|m| m.area_rect(id)).unwrap();
        if rects.class == WidthClass::Compact {
            assert_eq!(form.width(), size.0, "{size:?}");
            assert_eq!(form.bottom(), size.1, "{size:?}");
            assert!(form.top() <= rects.bands.top + 1.0, "{size:?}");
        } else {
            assert_eq!(form.width(), export_form::WIDTH, "{size:?}");
            assert_eq!(form.center().x, size.0 / 2.0, "{size:?}");
        }
        // The form covers each other control.
        let names: Vec<&str> = h
            .state()
            .pad
            .controls
            .iter()
            .map(|c| c.name.as_str())
            .collect();
        assert!(names.contains(&export_form::CANCEL), "{size:?}");
        assert!(
            !names.contains(&WORLDS) && !names.contains(&"Workspace"),
            "{size:?}"
        );
        tap(&mut h, export_form::CANCEL);
        assert!(h.state().export_form.is_none(), "{size:?}");
    }
}

#[test]
fn the_export_form_shows_the_details_in_its_card() {
    let mut h = pad((1194.0, 834.0));
    h.state_mut().workspace = Workspace::Atlas;
    h.run_steps(2);
    let form = ExportForm::new(h.state());
    h.state_mut().export_form = Some(form);
    h.run_steps(3);
    let card = (h.ctx)
        .memory(|m| m.area_rect(egui::Id::new("export-form")))
        .unwrap();
    assert!(card.bottom() <= 834.0, "{card:?}");
    for label in [export_form::PAGE_SIZE, export_form::RESOLUTION] {
        let row = h.get_by_label(label).rect();
        assert!(card.contains_rect(row), "{label}: {row:?} {card:?}");
    }
}

#[test]
fn the_world_form_makes_a_new_world_with_a_small_radius() {
    for size in BOARDS {
        let mut h = painted_pad(size);
        let earth = brush_size_text(h.state());
        open_worlds(&mut h);
        tap(&mut h, WORLD_PROPERTIES);
        assert!(h.state().pad.worlds.is_none());
        let form = h.state().world_form.clone().unwrap();
        assert_eq!(form.mode, FormMode::Properties);
        assert_eq!(
            (form.name.as_str(), form.radius.as_str()),
            ("Earth (sample)", "6371")
        );
        check_form(&h, &format!("{size:?} properties"));

        tap(&mut h, "Close World");
        assert!(h.state().world_form.is_none());
        open_worlds(&mut h);
        tap(&mut h, NEW_WORLD);
        assert_eq!(h.state().world_form.as_ref().unwrap().mode, FormMode::New);
        check_form(&h, &format!("{size:?} new"));
        drag_radius(&mut h, 1737.4);
        assert_eq!(h.state().world_form.as_ref().unwrap().radius, "1737.4");
        type_text(&mut h, NAME, "Pebble");
        type_text(&mut h, "Radius (km)", "200");
        let form = h.state().world_form.as_ref().unwrap();
        assert_eq!(form.radius_km(), Some(200.0), "{size:?}: {:?}", form.radius);
        assert_eq!(form.preset(), None);

        tap(&mut h, CREATE);
        assert!(h.state().world_form.is_none());
        let world = World {
            name: "Pebble".to_string(),
            radius_km: 200.0,
            units: Units::Metric,
            ..World::default()
        };
        let actions = std::mem::take(&mut h.state_mut().actions);
        assert_eq!(actions, [Action::NewWorld(world.clone())]);
        h.state_mut().run_action(actions[0].clone());
        h.run_steps(2);

        let state = h.state();
        assert_eq!(state.doc.project.world, world);
        assert!(state.doc.project.layers().is_empty());
        assert!(state.doc.project.rasters().is_empty());
        assert!(!state.has_raster() && !state.globe.can_undo());
        // The brush has the same size on the screen, and less ground under it.
        let km = state.globe.brush.radius_km(state.globe.radius(), 200.0);
        assert_eq!(
            brush_size_text(state),
            format!("{} km", three_significant(km))
        );
        assert_ne!(brush_size_text(state), earth);
        assert_eq!(state.globe.world_km, 200.0);

        // The menu of the worlds also opens the form of a new world, and
        // the first form of an app with no project does not close.
        open_worlds(&mut h);
        tap(&mut h, NEW_WORLD);
        let form = h.state_mut().world_form.as_mut().unwrap();
        assert_eq!(form.mode, FormMode::New);
        form.required = true;
        h.run_steps(2);
        tap(&mut h, "Close New world");
        assert!(h.state().world_form.is_some(), "{size:?}");
        tap(&mut h, CREATE);
        assert_eq!(h.state().actions.len(), 1, "{size:?}");
    }
}

/// A drag on the radius slider of the open form, from the place of the
/// radius of the form to the place of this radius.
fn drag_radius(h: &mut Pad, km: f64) {
    let slider = control(h, RADIUS_SLIDER).unwrap();
    let (left, width) = (
        slider.left() + TRACK_INSET,
        slider.width() - 2.0 * TRACK_INSET,
    );
    let at = |km: f64| pos2(left + radius_fraction(km) as f32 * width, slider.center().y);
    let form = h.state().world_form.as_ref().unwrap();
    let from = form.radius_km().unwrap_or(6371.0);
    drag(h, at(from), at(km), None);
}

#[test]
fn the_radius_slider_snaps_to_the_known_radii() {
    for size in BOARDS {
        let mut h = pad(size);
        h.state_mut().world_form = Some(WorldForm::new_world());
        h.run_steps(2);
        check_form(&h, &format!("{size:?} slider"));
        let slider = control(&h, RADIUS_SLIDER).unwrap();
        let (left, width) = (
            slider.left() + TRACK_INSET,
            slider.width() - 2.0 * TRACK_INSET,
        );
        let at = |km: f64| pos2(left + radius_fraction(km) as f32 * width, slider.center().y);
        let radius = |h: &Pad| h.state().world_form.as_ref().unwrap().radius_km().unwrap();

        // A drag to a place near Mars gives the radius of Mars.
        drag(&mut h, at(6371.0), at(3389.5) + vec2(3.0, 0.0), None);
        assert_eq!(radius(&h), 3389.5, "{size:?}");
        let form = h.state().world_form.as_ref().unwrap();
        assert_eq!((form.radius.as_str(), form.preset()), ("3389.5", Some(1)));
        // A place off the presets gives a round value.
        drag(&mut h, at(3389.5), at(12_000.0), None);
        let km = radius(&h);
        assert!(10_000.0 < km && km < 14_000.0, "{size:?}: {km}");
        assert_eq!(three_significant(km).parse::<f64>().unwrap(), km);
        assert_eq!(h.state().world_form.as_ref().unwrap().preset(), None);
        // The end of the slider is its upper limit.
        drag(
            &mut h,
            at(km),
            pos2(slider.right(), slider.center().y),
            None,
        );
        assert_eq!(radius(&h), 20_000.0);
        // A touch with no drag does not move the radius.
        let (pos, phase) = (at(3389.5), egui::TouchPhase::Start);
        touch(&mut h, phase, pos, None);
        h.step();
        touch(&mut h, egui::TouchPhase::End, pos, None);
        h.run_steps(3);
        assert_eq!(radius(&h), 20_000.0);
        drag_radius(&mut h, 1737.4);
        assert_eq!(radius(&h), 1737.4);
        // A typed value can be outside the limits of the slider.
        type_text(&mut h, "Radius (km)", "250");
        assert_eq!(radius(&h), 250.0, "{size:?}");
    }
}

/// Makes sure that the open form holds each control of the frame, and that
/// a finger can hit each one.
fn check_form(h: &Pad, what: &str) {
    let screen = h.state().pad.rects.unwrap().screen;
    let controls = &h.state().pad.controls;
    assert!(controls.len() >= 6, "{what}: {} controls", controls.len());
    for (i, a) in controls.iter().enumerate() {
        let (name, rect) = (&a.name, a.rect);
        assert!(
            rect.width() >= 44.0 && rect.height() >= 44.0,
            "{what}: {name} is {rect:?}"
        );
        assert!(rect.top() >= BANDS.0, "{what}: {name}");
        assert!(rect.bottom() <= screen.bottom() - BANDS.1, "{what}: {name}");
        assert!(
            rect.left() >= 0.0 && rect.right() <= screen.right(),
            "{what}: {name}"
        );
        for b in &controls[i + 1..] {
            assert_ne!(a.name, b.name, "{what}");
            let handle =
                [&a.name, &b.name].contains(&&vale_app::ui::pad::dock_ui::DOCK_WIDTH.to_owned());
            let free = !a.rect.shrink(0.5).intersects(b.rect.shrink(0.5));
            assert!(free || handle, "{what}: {name} and {} overlap", b.name);
        }
    }
}

#[test]
fn the_properties_of_the_world_apply_at_once_and_a_touch_does_not_reach_the_canvas() {
    let mut h = pad(BOARDS[0]);
    h.state_mut().world_form = Some(WorldForm::properties(&World::default()));
    h.run_steps(2);
    let view = h.state().globe.view;
    let layers = h.state().doc.project.layers().to_vec();
    drag(&mut h, pos2(900.0, 600.0), pos2(700.0, 500.0), None);
    assert!(h.state().globe.view == view);

    drag_radius(&mut h, 3389.5);
    tap(&mut h, "Miles");
    let world = &h.state().doc.project.world;
    assert_eq!((world.radius_km, world.units), (3389.5, Units::Imperial));
    assert_eq!(h.state().world_form.as_ref().unwrap().radius, "2106.1");
    // The change of the units keeps the radius.
    tap(&mut h, "Kilometers");
    assert_eq!(h.state().doc.project.world.radius_km, 3389.5);
    // A radius that is too small does not go to the world.
    type_text(&mut h, "Radius (km)", "5");
    assert_eq!(h.state().doc.project.world.radius_km, 3389.5);
    assert!(h.query_by_label_contains("From 100 to 100000 km").is_some());
    type_text(&mut h, "Radius (km)", "500");
    assert_eq!(h.state().doc.project.world.radius_km, 500.0);
    assert_eq!(h.state().doc.project.layers(), layers);
    tap(&mut h, "Close World");
    assert!(h.state().world_form.is_none());
}

/// Opens the picker page of the fill on the card of a band.
fn open_fill(h: &mut Pad) {
    use vale_app::ui::pad::raster::FILL_COLOR;
    if control(h, &format!("{FILL_COLOR} shade")).is_none() {
        scroll_card_to(h, FILL_COLOR);
        tap(h, FILL_COLOR);
    }
}

/// Scrolls the card of a band up from its top row until the control `name`
/// shows. Above a sheet, the card is short and scrolls.
fn scroll_card_to(h: &mut Pad, name: &str) {
    for _ in 0..8 {
        if control(h, name).is_some() {
            return;
        }
        let card = h.state().pad.style.card.unwrap();
        let from = card.left_top() + vec2(30.0, 30.0);
        drag(h, from, from - vec2(0.0, 80.0), None);
    }
}

/// Opens the panel of the height layer, and returns its ID.
fn open_height(h: &mut Pad) -> RasterId {
    open_panel(h, "Layers");
    tap(h, "Open Height");
    h.state().doc.project.rasters()[0].id
}

#[test]
fn the_panel_of_a_raster_layer_fits_the_ipad_layout() {
    use vale_app::ui::pad::raster::{
        COLOR_RAMPS, COLOR_STOPS, FILL_COLOR, LINE, REMOVE_STOP, RESET_STOPS, SAVE_AS_RAMP,
        SHOW_AS, STOP_VALUE, UNIT,
    };
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = painted_pad(size);
        let height = open_height(&mut h);
        check_controls(&h, &format!("{what} in the panel of a raster layer"));
        let screen = Rect::from_min_size(Pos2::ZERO, size.into());
        let card = panel(&h, Panel::Layers).unwrap();
        assert!(screen.contains_rect(card), "{what}: {card:?}");
        assert!(
            control(&h, UNIT).is_none(),
            "{what}: a height layer has no unit row"
        );
        // The rows that are on the screen are inside the card.
        for name in [LAYER_NAME, OPACITY, SHOW_AS, COLOR_STOPS] {
            if let Some(rect) = control(&h, name) {
                assert!(card.contains_rect(rect), "{what}: {name} is {rect:?}");
            }
        }
        open_stops(&mut h);
        check_controls(&h, &format!("{what} on the page of the color stops"));
        let card = panel(&h, Panel::Layers).unwrap();
        assert!(screen.contains_rect(card), "{what}: {card:?}");
        let histogram = h.get_by_label(HISTOGRAM).rect();
        assert!(card.contains_rect(histogram), "{what}: {histogram:?}");
        for name in [RESET_STOPS, COLOR_RAMPS, SAVE_AS_RAMP] {
            if let Some(rect) = control(&h, name) {
                assert!(card.contains_rect(rect), "{what}: {name} is {rect:?}");
            }
        }
        show_stop(&mut h, 1);
        tap_handle(&mut h, 1);
        assert_eq!(
            h.state().globe.preview.selected,
            Some((height, 1)),
            "{what}"
        );
        check_controls(&h, &format!("{what} with a selected stop"));
        assert!(control(&h, STOP_VALUE).is_some(), "{what}: no {STOP_VALUE}");
        // Above a sheet, the card has less room and scrolls.
        let shade = format!("{FILL_COLOR} shade");
        if h.state().pad.rects.unwrap().sheet.is_none() {
            open_fill(&mut h);
            assert!(control(&h, &shade).is_some(), "{what}: no {shade}");
            check_controls(&h, &format!("{what} with the picker page of a band"));
            close_picker(&mut h);
            scroll_card_to(&mut h, REMOVE_STOP);
            assert!(
                control(&h, REMOVE_STOP).is_some(),
                "{what}: no {REMOVE_STOP}"
            );
        }
        let stop = h.state().pad.style.card.unwrap();
        assert!(screen.contains_rect(stop), "{what}: {stop:?}");
        if size.0 > size.1 {
            assert!(stop.right() < card.left(), "{what}: {stop:?}");
        }
        // The band above sea level has a line at the coast and no field.
        let sea = h.state().globe.map.bands.sea().unwrap();
        show_stop(&mut h, sea);
        tap_handle(&mut h, sea);
        assert_eq!(h.state().globe.preview.selected, Some((height, sea)));
        check_controls(&h, &format!("{what} with the stop at sea level"));
        scroll_card_to(&mut h, LINE);
        assert!(control(&h, LINE).is_some(), "{what}: no {LINE}");
        for name in [STOP_VALUE, REMOVE_STOP] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        assert_eq!(h.state().pad.layer, Some(LayerRef::Raster(height)));
    }
}

#[test]
fn the_style_section_has_a_strip_of_the_color_stops_and_no_rows_of_them() {
    use vale_app::ui::pad::raster::{COLOR_RAMPS, COLOR_STOPS, RESET_STOPS};
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = painted_pad(size);
        open_height(&mut h);
        scroll_to_row(&mut h, COLOR_STOPS);
        check_controls(&h, &format!("{what} at the strip of the color stops"));
        // The one control of the name is the strip, with no drag area.
        assert_eq!(h.query_all_by_label(COLOR_STOPS).count(), 1, "{what}");
        let strip = control(&h, COLOR_STOPS).unwrap_or_else(|| panic!("{what}: no strip"));
        assert!(strip.height() < 2.0 * PANEL_ROW, "{what}: {strip:?}");
        assert!(h.query_by_label(&band_row(0)).is_none(), "{what}");
        for name in [RESET_STOPS, COLOR_RAMPS] {
            assert!(h.query_by_label(name).is_none(), "{what}: {name}");
        }
    }
}

#[test]
fn the_strip_of_the_globe_shows_all_bands() {
    use vale_app::ui::pad::raster::COLOR_STOPS;
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    scroll_to_row(&mut h, COLOR_STOPS);
    let bands = h.state_mut().globe.bands_mut(height).unwrap().clone();
    let unit = h.state().doc.project.raster(height).unwrap().unit.clone();
    let span = bands.max() - bands.min();
    let texts = painted_texts(&h);
    for v in [bands.min(), bands.max()] {
        let text = vale_app::world::value_text(v, span, &unit);
        assert!(texts.iter().any(|(t, _)| *t == text), "{text}: {texts:?}");
    }
}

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
fn each_band_has_a_row_of_touch_size_highest_first_and_the_cells_touch() {
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    add_stops(&mut h, 21);
    open_stops(&mut h);
    check_controls(&h, "on the page of 20 bands");
    assert!(h.query_by_label(&band_row(20)).is_none());
    assert!(
        (h.query_by_label(vale_app::ui::gradient::GRADIENT)).is_none(),
        "the page has no bar"
    );
    let rows: Vec<Rect> = (0..20).map(|i| band_rect(&h, i)).collect();
    for (index, row) in rows.iter().enumerate() {
        assert!(row.height() >= 44.0, "{index}: {row:?}");
    }
    // The highest band is at the top, and the rows touch.
    for (index, pair) in rows.iter().zip(&rows[1..]).enumerate() {
        assert!(
            (pair.1.bottom() - pair.0.top()).abs() < 0.5,
            "{index}: {pair:?}"
        );
    }
    // The color cell of each row fills the height of the row, so the cells
    // touch.
    let card = panel(&h, Panel::Layers).unwrap();
    let bands = h.state().globe.map.bands.clone();
    let shapes = painted_shapes(&h);
    let near = |a: f32, b: f32| (a - b).abs() < 0.5;
    let mut seen = 0;
    for (index, row) in rows.iter().enumerate() {
        if !card.contains_rect(*row) {
            continue;
        }
        seen += 1;
        let color = color32(bands.colors()[index]);
        let cell = shapes.iter().any(|shape| match shape {
            egui::Shape::Rect(r) => {
                r.fill == color
                    && near(r.rect.left(), row.left())
                    && near(r.rect.top(), row.top())
                    && near(r.rect.bottom(), row.bottom())
                    && r.rect.width() >= 24.0
            }
            _ => false,
        });
        assert!(cell, "{index}: no cell in {row:?}");
    }
    assert!(seen >= 5, "{seen}");
    // No leader lines join the rows to a bar.
    let leaders = painted_lines(&h).iter().filter(|l| l.len() == 4).count();
    assert_eq!(leaders, 0);
}

/// The lines that the last frame painted, as lists of points.
fn painted_lines(h: &Pad) -> Vec<Vec<Pos2>> {
    fn visit(shape: &egui::Shape, lines: &mut Vec<Vec<Pos2>>) {
        match shape {
            egui::Shape::Path(path) => lines.push(path.points.clone()),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| visit(s, lines)),
            _ => {}
        }
    }
    let mut lines = Vec::new();
    for clipped in &h.output().shapes {
        visit(&clipped.shape, &mut lines);
    }
    lines
}

#[test]
fn each_stop_value_is_on_its_seam_with_its_line_weight_and_sea_level() {
    use vale_terrain::StopLine;
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    let line = StopLine {
        on: true,
        weight: 3.0,
        color: [250, 10, 10],
        ..StopLine::default()
    };
    let bands = &mut h.state_mut().globe.map.bands;
    let sea = bands.sea().unwrap();
    let lined = sea + 2;
    assert!(bands.set_line(lined, line));
    open_stops(&mut h);
    show_stop(&mut h, sea + 1);
    let bands = h.state().globe.map.bands.clone();
    let stops = bands.stops();
    // The ends of the range have no value in the list.
    assert!(h.query_by_label(&stop_name(0)).is_none());
    assert!(h.query_by_label(&stop_name(stops.len() - 1)).is_none());
    let card = panel(&h, Panel::Layers).unwrap();
    let texts = painted_texts(&h);
    let shapes = painted_shapes(&h);
    let span = bands.max() - bands.min();
    let on_line = |r: &Rect, y: f32| (r.center().y - y).abs() < 2.0;
    let mut seen = 0;
    for (index, stop) in stops.iter().enumerate().take(stops.len() - 1).skip(1) {
        let y = band_rect(&h, index).bottom();
        assert!((band_rect(&h, index - 1).top() - y).abs() < 0.5, "{index}");
        let at = seam(&h, index);
        assert!((at.y - y).abs() < 0.5, "{index}: {at:?} {y}");
        if !(card.top() + 20.0 < y && y < card.bottom() - 20.0) {
            continue;
        }
        seen += 1;
        let value = vale_app::world::value_text(stop.value, span, "m");
        let shown = texts.iter().any(|(t, r)| *t == value && on_line(r, y));
        assert!(shown, "{index}: no {value} at {y}");
        let sea_text = texts.iter().any(|(t, r)| t == "Sea level" && on_line(r, y));
        assert_eq!(sea_text, index == sea, "{index}");
        let weight = texts.iter().any(|(t, r)| t == "3 pt" && on_line(r, y));
        assert_eq!(weight, index == lined, "{index}");
        // A stop with a line has a line across the color cells.
        let across = shapes.iter().any(|shape| match shape {
            egui::Shape::LineSegment { points, stroke } => {
                stroke.color == color32(line.color)
                    && stroke.width == 3.0
                    && (points[0].y - y).abs() < 0.5
                    && points[0].x <= band_rect(&h, index).left() + 0.5
            }
            _ => false,
        });
        assert_eq!(across, index == lined, "{index}");
    }
    assert!(seen >= 4, "{seen}");
}

/// Sets the northern half of the height layer to 2500 m and the southern
/// half to -3000 m.
fn halves(h: &mut Pad) {
    let map = &mut h.state_mut().globe.map;
    let n = map.face_size();
    let (north, south) = (
        Elevation::default().level(2500.0),
        Elevation::default().level(-3000.0),
    );
    for face in 0..6 {
        for (x, y) in (0..n).flat_map(|y| (0..n).map(move |x| (x, y))) {
            let d = map.texel_dir(face, x, y);
            map.set(face, x, y, if d[2] > 0.0 { north } else { south });
        }
    }
    h.run_steps(2);
}

/// The band of a value.
fn band_of(h: &Pad, value: f64) -> usize {
    let stops = h.state().globe.map.bands.stops().to_vec();
    stops.partition_point(|s| s.value <= value) - 1
}

#[test]
fn the_stops_page_of_the_globe_has_no_frame_switch() {
    use vale_app::ui::pad::stops::{ALL_BANDS, BANDS_ABOVE, BANDS_BELOW, IN_FRAME};
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    open_stops(&mut h);
    for name in [IN_FRAME, ALL_BANDS, BANDS_ABOVE, BANDS_BELOW] {
        assert!(h.query_by_label(name).is_none(), "{name}");
    }
    let count = h.state().globe.map.bands.colors().len();
    for i in 0..count {
        assert!(h.query_by_label(&band_row(i)).is_some(), "{i}");
    }
}

#[test]
fn a_row_shows_its_band_name_and_its_share_of_the_area() {
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    halves(&mut h);
    let (high, low) = (band_of(&h, 2500.0), band_of(&h, -3000.0));
    assert!(h.state_mut().globe.map.bands.set_name(high, "Alpine"));
    open_stops(&mut h);
    let count = h.state().globe.map.bands.colors().len();
    for index in [high, low, high - 1] {
        show_stop(&mut h, index);
        let row = band_rect(&h, index);
        let texts = painted_texts(&h);
        let in_row =
            |text: &str| (texts.iter()).any(|(t, r)| t == text && row.contains(r.center()));
        let share = if index == high || index == low {
            "50%"
        } else {
            "0%"
        };
        assert!(in_row(share), "{index}: no {share} in {texts:?}");
        assert_eq!(in_row("Alpine"), index == high, "{index}");
    }
    assert!(count > 3);
}

#[test]
fn the_histogram_shows_the_area_in_band_colors_and_dims_other_bands() {
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    halves(&mut h);
    open_stops(&mut h);
    let (high, low) = (band_of(&h, 2500.0), band_of(&h, -3000.0));
    let colors = h.state().globe.map.bands.colors().to_vec();
    let histogram = h.get_by_label(HISTOGRAM).rect();
    let columns = |h: &Pad| -> Vec<egui::Color32> {
        let shapes = painted_shapes(h);
        (shapes.iter())
            .filter_map(|shape| match shape {
                egui::Shape::Rect(r) if histogram.contains_rect(r.rect.shrink(0.2)) => Some(r.fill),
                _ => None,
            })
            .collect()
    };
    let shown = columns(&h);
    for band in [high, low] {
        assert!(shown.contains(&color32(colors[band])), "{band}: {shown:?}");
    }
    // The other bands have no area, so they have no columns.
    let other = color32(colors[high - 1]);
    assert!(colors[high - 1] == colors[high] || !shown.contains(&other));

    // While a band is selected, the other bands are dim.
    show_stop(&mut h, high);
    tap_handle(&mut h, high);
    assert_eq!(h.state().globe.preview.selected, Some((height, high)));
    scroll_to_y(&mut h, |h| h.get_by_label(HISTOGRAM).rect().center().y);
    let histogram = h.get_by_label(HISTOGRAM).rect();
    let dim = color32(colors[low]).gamma_multiply(0.25);
    let shown = columns(&h);
    assert!(shown.contains(&color32(colors[high])), "{shown:?}");
    assert!(shown.contains(&dim), "{shown:?}");
    assert!(!shown.contains(&color32(colors[low])), "{shown:?}");

    // A tap and a drag on the histogram do not change the layer.
    let bands = h.state().globe.map.bands.clone();
    finger_tap(&mut h, histogram.center());
    let from = histogram.center();
    drag(&mut h, from, from + vec2(60.0, 0.0), None);
    assert_eq!(h.state().globe.map.bands, bands);
    assert_eq!(h.state().globe.preview.selected, Some((height, high)));
}

/// A tap of a finger at a place.
fn finger_tap(h: &mut Pad, pos: Pos2) {
    touch(h, egui::TouchPhase::Start, pos, None);
    h.step();
    touch(h, egui::TouchPhase::End, pos, None);
    h.run_steps(3);
}

/// Opens the page of the color stops of the open raster layer, and waits
/// for the area at each level.
fn open_stops(h: &mut Pad) {
    h.state_mut().pad.page = Some(Page::Stops);
    h.run_steps(1);
    h.state_mut().areas.poll(true);
    h.run_steps(2);
}

/// Adds stops to the height layer until it has `count`.
fn add_stops(h: &mut Pad, count: usize) {
    let bands = &mut h.state_mut().globe.map.bands;
    while bands.stops().len() < count {
        let value = widest_gap_value(bands);
        bands.add(value).expect("a free value");
    }
    h.run_steps(3);
}

/// A tap of a finger on the row of a band.
fn tap_handle(h: &mut Pad, index: usize) {
    let pos = handle(h, index);
    finger_tap(h, pos);
}

/// The row of a band on the page of the color stops.
fn band_rect(h: &Pad, index: usize) -> Rect {
    h.get_by_label(&band_row(index)).rect()
}

/// The middle of the row of a band.
fn handle(h: &Pad, index: usize) -> Pos2 {
    band_rect(h, index).center()
}

/// The middle of the value of a stop on the seam between its two bands.
fn seam(h: &Pad, index: usize) -> Pos2 {
    h.get_by_label(&stop_name(index)).rect().center()
}

/// Scrolls the Layers panel until the height `y` is near the middle of the
/// card, with drags on the margin at the left of the rows.
fn scroll_to_y(h: &mut Pad, y: impl Fn(&Pad) -> f32) {
    for _ in 0..24 {
        let card = panel(h, Panel::Layers).unwrap();
        let at = y(h);
        if card.top() + 120.0 < at && at < card.bottom() - 120.0 {
            return;
        }
        let reach = card.height() / 2.0 - 60.0;
        let dy = (card.center().y - at).clamp(-reach, reach);
        // The drag starts above or below the width handle, which is at the
        // middle of the left edge of the dock. In a short sheet, it starts
        // below the header rows.
        let side = if dy > 0.0 { -90.0 } else { 90.0 };
        let y = (card.center().y + side).max(card.top() + 110.0);
        let from = pos2(card.left() + 6.0, y);
        drag(h, from, from + vec2(0.0, dy), None);
    }
}

/// Scrolls the Layers panel until a row is near the middle of the card.
fn scroll_to_row(h: &mut Pad, name: &str) {
    scroll_to_y(h, |h| h.get_by_label(name).rect().center().y);
}

/// Scrolls the page of the color stops until the row of a band is near the
/// middle of the card.
fn show_stop(h: &mut Pad, index: usize) {
    scroll_to_y(h, |h| handle(h, index).y);
}

#[test]
fn a_vertical_drag_on_a_stop_value_moves_it_between_its_neighbours() {
    use vale_app::ui::pad::raster::REMOVE_STOP;
    use vale_terrain::MIN_BAND;
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    let stops = |h: &Pad| h.state().globe.map.bands.stops().to_vec();
    let before = stops(&h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    let index = sea + 2;
    let (low, high) = (before[index - 1].value, before[index + 1].value);
    show_stop(&mut h, index);
    // The band above the stop is selected, and its card is open.
    tap_handle(&mut h, index);
    assert_eq!(h.state().globe.preview.selected, Some((height, index)));
    assert!(h.state().pad.style.card.is_some());

    // A drag up moves the stop up. The card hides during the drag, and the
    // selection stays.
    let row = band_rect(&h, index);
    let from = seam(&h, index);
    let to = from - vec2(0.0, 30.0);
    touch(&mut h, egui::TouchPhase::Start, from, None);
    h.step();
    for i in 1..=6 {
        touch(
            &mut h,
            egui::TouchPhase::Move,
            from.lerp(to, i as f32 / 6.0),
            None,
        );
        h.step();
    }
    let moved = stops(&h)[index].value;
    assert!(moved > before[index].value, "{moved}");
    assert!(moved < high, "{moved}");
    assert_eq!(h.state().pad.style.card, None);
    assert_eq!(h.state().globe.preview.selected, Some((height, index)));
    touch(&mut h, egui::TouchPhase::End, to, None);
    h.run_steps(3);
    assert!(h.state().pad.style.card.is_some());
    assert_eq!(h.state().globe.preview.selected, Some((height, index)));
    // The page does not scroll, and the stop keeps its row.
    assert_eq!(band_rect(&h, index), row);

    // A long drag stops next to the stop above, and a long drag down next
    // to the stop below.
    let from = seam(&h, index);
    drag(&mut h, from, from - vec2(0.0, 300.0), None);
    assert_eq!(stops(&h)[index].value, high - MIN_BAND);
    let from = seam(&h, index);
    drag(&mut h, from, from + vec2(0.0, 300.0), None);
    assert_eq!(stops(&h)[index].value, low + MIN_BAND);
    assert_eq!(stops(&h).len(), before.len());

    // The button of the card removes the stop.
    tap(&mut h, REMOVE_STOP);
    assert_eq!(stops(&h).len(), before.len() - 1);
    assert_eq!(h.state().globe.preview.selected, None);

    // The sea stop does not move.
    let before = stops(&h);
    show_stop(&mut h, sea);
    let from = seam(&h, sea);
    drag(&mut h, from, from - vec2(0.0, 30.0), None);
    assert_eq!(stops(&h), before);
}

/// The middle of the color cell of the row of a band.
fn cell(h: &Pad, index: usize) -> Pos2 {
    h.get_by_label(&cell_name(index)).rect().center()
}

/// A touch that moves through `path` in steps, and does not end.
fn hold_through(h: &mut Pad, path: &[Pos2]) {
    touch(h, egui::TouchPhase::Start, path[0], None);
    h.step();
    for pair in path.windows(2) {
        for i in 1..=6 {
            let pos = pair[0].lerp(pair[1], i as f32 / 6.0);
            touch(h, egui::TouchPhase::Move, pos, None);
            h.step();
        }
    }
}

#[test]
fn a_vertical_drag_on_a_color_cell_moves_the_stop_below_it() {
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    let stops = |h: &Pad| h.state().globe.map.bands.stops().to_vec();
    let before = stops(&h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    let index = sea + 2;
    show_stop(&mut h, index);
    tap_handle(&mut h, index);
    assert!(h.state().pad.style.card.is_some());
    // A drag up on the cell of the band moves the stop at its lower edge
    // up, and the card hides during the drag.
    let row = band_rect(&h, index);
    let from = cell(&h, index);
    let to = from - vec2(0.0, 20.0);
    hold_through(&mut h, &[from, to]);
    let moved = stops(&h);
    assert!(moved[index].value > before[index].value, "{moved:?}");
    assert!(moved[index].value < before[index + 1].value, "{moved:?}");
    for i in (0..before.len()).filter(|&i| i != index) {
        assert_eq!(moved[i], before[i], "{i}");
    }
    assert_eq!(h.state().pad.style.card, None);
    touch(&mut h, egui::TouchPhase::End, to, None);
    h.run_steps(3);
    assert!(h.state().pad.style.card.is_some());
    assert_eq!(h.state().globe.preview.selected, Some((height, index)));
    assert_eq!(band_rect(&h, index), row);
    // A tap on the cell clears the selection, and a second tap selects the
    // band again.
    let at = cell(&h, index);
    finger_tap(&mut h, at);
    assert_eq!(h.state().globe.preview.selected, None);
    finger_tap(&mut h, at);
    assert_eq!(h.state().globe.preview.selected, Some((height, index)));
}

/// The height layer with 20 stops, so that the page is longer than its
/// card, on the page of the color stops.
fn long_stops(size: (f32, f32)) -> Pad {
    let mut h = painted_pad(size);
    open_height(&mut h);
    add_stops(&mut h, 20);
    open_stops(&mut h);
    h
}

/// Drags from `from` by `dy` and checks that the page scrolls and that no
/// stop moves.
fn check_scrolls(h: &mut Pad, what: &str, from: Pos2, dy: f32) {
    let stops = h.state().globe.map.bands.stops().to_vec();
    let top = band_rect(h, 0).top();
    drag(h, from, from + vec2(0.0, dy), None);
    let moved = band_rect(h, 0).top() - top;
    assert!(moved * dy > 100.0, "{what}: {moved}");
    assert_eq!(h.state().globe.map.bands.stops(), stops, "{what}");
}

#[test]
fn a_vertical_drag_on_a_name_a_share_or_sea_level_scrolls_the_page() {
    for size in [BOARDS[2], BOARDS[3]] {
        let mut h = long_stops(size);
        let stops = h.state().globe.map.bands.stops().to_vec();
        let sea = h.state().globe.map.bands.sea().unwrap();
        show_stop(&mut h, sea);
        let card = panel(&h, Panel::Layers).unwrap();
        let inside = |p: &Pos2| card.top() + 80.0 < p.y && p.y < card.bottom() - 80.0;
        let index = (0..stops.len() - 1)
            .find(|&i| inside(&band_rect(&h, i).center()))
            .unwrap();
        let name = |h: &Pad| pos2(band_rect(h, index).left() + 90.0, handle(h, index).y);
        let share = |h: &Pad| pos2(band_rect(h, index).right() - 16.0, handle(h, index).y);
        let level = seam(&h, sea);
        assert!(inside(&level), "{level:?}");
        // A drag up scrolls up, and a drag down scrolls back down.
        check_scrolls(&mut h, &format!("{size:?} sea level"), level, -30.0);
        let from = name(&h);
        check_scrolls(&mut h, &format!("{size:?} name"), from, 30.0);
        let from = share(&h);
        check_scrolls(&mut h, &format!("{size:?} share"), from, -30.0);
        assert_eq!(h.state().globe.preview.selected, None, "{size:?}");
    }
}

#[test]
fn a_drag_on_the_cell_of_the_lowest_band_or_above_sea_level_scrolls_the_page() {
    let mut h = long_stops(BOARDS[2]);
    let sea = h.state().globe.map.bands.sea().unwrap();
    show_stop(&mut h, 0);
    let from = cell(&h, 0);
    // The rows below the lowest band fit in the sheet beside the rail, so
    // the page scrolls down.
    check_scrolls(&mut h, "the lowest band", from, 30.0);
    show_stop(&mut h, sea);
    let from = cell(&h, sea);
    check_scrolls(&mut h, "the band above sea level", from, 30.0);
}

#[test]
fn a_stop_drag_slows_when_the_finger_moves_sideways() {
    use vale_app::ui::elevation::bar_fraction;
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    open_stops(&mut h);
    let bands = h.state().globe.map.bands.clone();
    let index = bands.sea().unwrap() + 2;
    show_stop(&mut h, index);
    let place = |h: &Pad| {
        let bands = &h.state().globe.map.bands;
        bar_fraction(bands, bands.stops()[index].value)
    };
    let start = place(&h);
    // A drag of 12 points up at full speed.
    let from = seam(&h, index);
    hold_through(&mut h, &[from, from - vec2(0.0, 12.0)]);
    let full = place(&h) - start;
    touch(&mut h, egui::TouchPhase::End, from, None);
    h.run_steps(3);
    let high = bands.stops()[index + 1].value - vale_terrain::MIN_BAND;
    assert!(h.state().globe.map.bands.stops()[index].value < high);
    h.state_mut().globe.map.bands = bands.clone();
    h.run_steps(2);
    // The same drag with the finger 80 points to the side moves the stop
    // half as far, and the range gives way to the name of the speed. A
    // drag that starts to the right is a swipe of the row.
    let side = from - vec2(80.0, 0.0);
    hold_through(&mut h, &[from, side, side - vec2(0.0, 12.0)]);
    let half = place(&h) - start;
    let texts = painted_texts(&h);
    assert!(texts.iter().any(|(t, _)| t == "Half speed"), "{texts:?}");
    let span = bands.max() - bands.min();
    let text = |v: f64| vale_app::world::value_text(v, span, "m");
    let stops = bands.stops();
    let range = format!(
        "{} to {}",
        text(stops[index - 1].value),
        text(stops[index + 1].value)
    );
    assert!(!texts.iter().any(|(t, _)| *t == range), "{texts:?}");
    touch(&mut h, egui::TouchPhase::End, side, None);
    h.run_steps(3);
    assert!(full > 0.03, "{full}");
    assert!((half - full / 2.0).abs() < 0.005, "{full} {half}");
}

#[test]
fn a_tap_on_a_row_opens_the_card_of_its_stop_and_a_second_tap_closes_it() {
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    let index = sea + 1;
    show_stop(&mut h, index);
    let row = band_rect(&h, index);
    finger_tap(&mut h, row.center());
    assert_eq!(h.state().globe.preview.selected, Some((height, index)));
    let stop = h.state().pad.style.card.unwrap();
    assert!(stop.top() < row.center().y && row.center().y < stop.bottom());
    let panel = panel(&h, Panel::Layers).unwrap();
    assert!(stop.right() <= panel.left(), "{stop:?} {panel:?}");
    finger_tap(&mut h, row.center());
    assert_eq!(h.state().globe.preview.selected, None);
    assert_eq!(h.state().pad.style.card, None);
}

/// The shapes that the last frame painted, with no nesting.
fn painted_shapes(h: &Pad) -> Vec<egui::Shape> {
    fn visit(shape: &egui::Shape, out: &mut Vec<egui::Shape>) {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| visit(s, out)),
            shape => out.push(shape.clone()),
        }
    }
    let mut out = Vec::new();
    for clipped in &h.output().shapes {
        visit(&clipped.shape, &mut out);
    }
    out
}

fn color32(c: [u8; 3]) -> egui::Color32 {
    egui::Color32::from_rgb(c[0], c[1], c[2])
}

#[test]
fn a_tap_on_a_row_or_a_stop_value_opens_the_band_card() {
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    for index in [0, sea, sea + 2] {
        show_stop(&mut h, index);
        let row = band_rect(&h, index);
        finger_tap(&mut h, row.center());
        assert_eq!(h.state().globe.preview.selected, Some((height, index)));
        let card = h.state().pad.style.card.unwrap();
        assert!(card.top() < row.center().y && row.center().y < card.bottom());
        finger_tap(&mut h, row.center());
        assert_eq!(h.state().globe.preview.selected, None);
        if index == 0 {
            continue;
        }
        // The value of the stop at the lower edge of the band opens the
        // same card, also for the sea stop.
        let value = seam(&h, index);
        finger_tap(&mut h, value);
        assert_eq!(h.state().globe.preview.selected, Some((height, index)));
        assert!(h.state().pad.style.card.is_some());
        finger_tap(&mut h, value);
        assert_eq!(h.state().globe.preview.selected, None);
    }
}

#[test]
fn the_lowest_band_card_has_no_value_or_line() {
    use vale_app::ui::pad::raster::{FILL_COLOR, LINE, LINE_WEIGHT, REMOVE_STOP, STOP_VALUE};
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    show_stop(&mut h, 0);
    tap_handle(&mut h, 0);
    assert_eq!(h.state().globe.preview.selected, Some((height, 0)));
    check_controls(&h, "the card of the lowest band");
    for name in [STOP_VALUE, LINE, LINE_WEIGHT, REMOVE_STOP] {
        assert!(control(&h, name).is_none(), "{name}");
    }
    // The picker sets the color of the band.
    open_fill(&mut h);
    let before = h.state().globe.map.bands.colors().to_vec();
    let square = control(&h, &format!("{FILL_COLOR} shade")).unwrap();
    finger_tap(&mut h, square.center() + vec2(40.0, 30.0));
    let after = h.state().globe.map.bands.colors().to_vec();
    assert_ne!(after[0], before[0]);
    assert_eq!(after[1..], before[1..]);
}

#[test]
fn the_band_card_renames_the_band() {
    use vale_app::ui::pad::raster::BAND_NAME;
    let mut h = painted_pad(BOARDS[1]);
    let dir = tempfile::tempdir().unwrap();
    let state = h.state_mut();
    state.session = Some(Session::open(&dir.path().join("w.gpkg"), &mut state.doc).unwrap());
    state.save_waiting().unwrap();
    let height = open_height(&mut h);
    open_stops(&mut h);
    let index = h.state().globe.map.bands.sea().unwrap();
    show_stop(&mut h, index);
    tap_handle(&mut h, index);
    assert_eq!(h.state().globe.preview.selected, Some((height, index)));
    check_controls(&h, "the card with the name field");
    type_text(&mut h, BAND_NAME, "Lowland");
    assert_eq!(h.state().globe.map.bands.name(index), "Lowland");

    // The name reaches the record, and an undo takes it away.
    h.state_mut().save_waiting().unwrap();
    let names = |h: &Pad| h.state().doc.project.raster(height).unwrap().names.clone();
    assert_eq!(names(&h)[index], "Lowland");
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(h.state().globe.map.bands.name(index), "");
    assert!(names(&h).is_empty());
}

#[test]
fn add_and_remove_keep_band_colors() {
    use vale_app::ui::pad::raster::REMOVE_STOP;
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    let bands = &mut h.state_mut().globe.map.bands;
    for i in 0..bands.colors().len() {
        bands.set_color(i, [10 * i as u8, 100, 200]);
    }
    let before = bands.clone();
    open_stops(&mut h);
    let colors = |h: &Pad| h.state().globe.map.bands.colors().to_vec();
    // The button of the band from 1000 m to 2000 m splits it, and the two
    // parts keep its color.
    let low = before
        .stops()
        .iter()
        .position(|s| s.value == 1000.0)
        .unwrap();
    show_stop(&mut h, low);
    tap_handle(&mut h, low);
    tap(&mut h, ADD_STOP);
    assert_eq!(h.state().globe.preview.selected, Some((height, low + 1)));
    let mut want = before.colors().to_vec();
    want.insert(low + 1, want[low]);
    assert_eq!(colors(&h), want);
    tap(&mut h, REMOVE_STOP);
    assert_eq!(h.state().globe.map.bands, before);
    // The removal of the stop at 1000 m joins the band below it and the band
    // above it, with the color of the band below.
    tap_handle(&mut h, low);
    assert_eq!(h.state().globe.preview.selected, Some((height, low)));
    tap(&mut h, REMOVE_STOP);
    let mut want = before.colors().to_vec();
    want.remove(low);
    assert_eq!(colors(&h), want);
    assert_eq!(colors(&h)[low - 1], before.colors()[low - 1]);
}

#[test]
fn the_add_button_splits_the_selected_band_in_the_middle_until_32_bands() {
    use vale_app::ui::pad::raster::{FULL, RESET_STOPS};
    use vale_terrain::MAX_BANDS;
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    let has_note = |h: &Pad| painted_texts(h).iter().any(|(t, _)| t == FULL);
    assert!(!has_note(&h));
    // Only the selected row has the button.
    assert!(control(&h, ADD_STOP).is_none());
    let before = h.state().globe.map.bands.clone();
    let low = before.stops().iter().position(|s| s.value == 1000.0);
    let low = low.unwrap();
    show_stop(&mut h, low);
    tap_handle(&mut h, low);
    let button = control(&h, ADD_STOP).unwrap();
    assert!(band_rect(&h, low).contains_rect(button), "{button:?}");
    check_controls(&h, "with the button that adds a stop");
    // The button adds a stop in the middle of the band and selects the new
    // band above the stop.
    tap(&mut h, ADD_STOP);
    let stops = h.state().globe.map.bands.stops().to_vec();
    assert_eq!(stops.len(), before.stops().len() + 1);
    assert_eq!(stops[low + 1].value, 1500.0);
    assert_eq!(h.state().globe.preview.selected, Some((height, low + 1)));
    assert!(h.state().pad.style.card.is_some());
    // With the most bands, the selected row has no button, and the page
    // shows a note.
    add_stops(&mut h, MAX_BANDS + 1);
    show_stop(&mut h, low);
    tap_handle(&mut h, low);
    assert_eq!(h.state().globe.preview.selected, Some((height, low)));
    assert!(control(&h, ADD_STOP).is_none());
    scroll_to_row(&mut h, RESET_STOPS);
    assert!(has_note(&h));
    check_controls(&h, "on the page of a full layer");
    assert_eq!(h.state().globe.map.bands.stops().len(), MAX_BANDS + 1);
}

#[test]
fn a_tap_on_a_handle_opens_the_card_of_its_stop_and_a_tap_elsewhere_closes_it() {
    use vale_app::ui::pad::raster::FILL_COLOR;
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    show_stop(&mut h, 1);
    let shade = format!("{FILL_COLOR} shade");
    let card = |h: &Pad| h.state().pad.style.card;
    tap_handle(&mut h, 1);
    assert_eq!(h.state().globe.preview.selected, Some((height, 1)));
    // The card is at the left of the panel, at the height of the row.
    let stop = card(&h).unwrap();
    let panel = panel(&h, Panel::Layers).unwrap();
    assert!(stop.right() < panel.left(), "{stop:?}");
    let y = band_rect(&h, 1).center().y;
    assert!(stop.top() < y && y < stop.bottom(), "{stop:?}");
    // A tap in the square of the picker changes the color of the stop.
    open_fill(&mut h);
    let bands = |h: &Pad| h.state().globe.map.bands.clone();
    let before = bands(&h);
    let square = control(&h, &shade).unwrap();
    finger_tap(&mut h, square.center() + vec2(40.0, 30.0));
    let after = bands(&h);
    assert_ne!(after.colors()[1], before.colors()[1]);
    assert_eq!(after.stops()[1].value, before.stops()[1].value);
    assert_eq!(h.state().globe.preview.selected, Some((height, 1)));
    // A second tap on the handle closes the card.
    tap_handle(&mut h, 1);
    assert_eq!(h.state().globe.preview.selected, None);
    assert_eq!(card(&h), None);
    assert!(control(&h, &shade).is_none());
    // A tap at another place on the panel also closes the card.
    tap_handle(&mut h, 1);
    assert!(card(&h).is_some());
    // The margin at the left of the rows has no control.
    let left = pos2(panel.left() + 6.0, band_rect(&h, 1).center().y);
    assert!(left.x < band_rect(&h, 1).left(), "{left:?}");
    finger_tap(&mut h, left);
    assert_eq!(h.state().globe.preview.selected, None);
    assert_eq!(card(&h), None);
}

/// A swipe to the right on the row of a band.
fn swipe_band(h: &mut Pad, index: usize) {
    let row = band_rect(h, index);
    let from = pos2(row.left() + row.width() * 0.6, row.center().y);
    drag(h, from, from + vec2(120.0, 0.0), None);
}

#[test]
fn a_swipe_to_the_right_adds_a_band_to_the_selection() {
    use vale_app::ui::pad::raster::{BAND_NAME, REMOVE_STOPS};
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    let index = sea + 2;
    show_stop(&mut h, index);
    let selection = |h: &Pad| {
        let more = h.state().pad.style.more.filter(|m| m.0 == height);
        (h.state().globe.preview.selected, more.map_or(0, |m| m.1))
    };

    // With no selection, a swipe selects the band, and the selection
    // stays a selection of a swipe.
    swipe_band(&mut h, index);
    assert_eq!(selection(&h), (Some((height, index)), 0));
    assert_eq!(h.state().pad.style.more, Some((height, 0)));
    assert!(control(&h, BAND_NAME).is_some());

    // A swipe on another band adds it, and the card goes to it.
    swipe_band(&mut h, index + 1);
    assert_eq!(selection(&h), (Some((height, index + 1)), 1 << index));
    assert!(h.state().pad.style.card.is_some());
    assert!(control(&h, BAND_NAME).is_none());
    assert!(control(&h, REMOVE_STOPS).is_some());
    check_controls(&h, "the card of two bands");
    screenshot::save(&mut h, "pad-two-bands");

    // A swipe on a selected band removes it.
    swipe_band(&mut h, index + 1);
    assert_eq!(selection(&h), (Some((height, index)), 0));
    assert!(control(&h, BAND_NAME).is_some());

    // A swipe from the value of a stop adds the band and does not move
    // the stop.
    let stops = h.state().globe.map.bands.stops().to_vec();
    let from = seam(&h, index + 1) - vec2(0.0, 8.0);
    drag(&mut h, from, from + vec2(120.0, 0.0), None);
    assert_eq!(selection(&h), (Some((height, index + 1)), 1 << index));
    assert_eq!(h.state().globe.map.bands.stops(), &stops[..]);

    // A tap selects only one band.
    tap_handle(&mut h, index + 2);
    assert_eq!(selection(&h), (Some((height, index + 2)), 0));
    assert_eq!(h.state().pad.style.more, None);

    // A picture of a swipe that adds a band to a selection of two.
    swipe_band(&mut h, index + 1);
    let row = band_rect(&h, index);
    let from = pos2(row.left() + row.width() * 0.6, row.center().y);
    touch(&mut h, egui::TouchPhase::Start, from, None);
    h.step();
    for i in 1..=4 {
        let at = from + vec2(10.0 * i as f32, 0.0);
        touch(&mut h, egui::TouchPhase::Move, at, None);
        h.step();
    }
    screenshot::save(&mut h, "pad-band-swipe");
    touch(&mut h, egui::TouchPhase::End, from + vec2(40.0, 0.0), None);
    h.run_steps(3);
    let all = vale_app::ui::pad::stops::mask(
        h.state().globe.preview.selected.map(|s| s.1),
        selection(&h).1,
    );
    assert_eq!(all, 1 << index | 1 << (index + 1) | 1 << (index + 2));
}

#[test]
fn the_card_of_several_bands_sets_each_band() {
    use vale_app::ui::pad::raster::{FILL_COLOR, LINE, LINE_WEIGHT, REMOVE_STOPS};
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    let index = sea + 2;
    // The two bands start with lines of different colors and weights.
    let bands = &mut h.state_mut().globe.map.bands;
    let mut low = bands.stops()[index].line;
    (low.color, low.weight, low.on) = ([200, 0, 0], 1.0, false);
    bands.set_line(index, low);
    let mut high = bands.stops()[index + 1].line;
    (high.color, high.weight, high.on) = ([0, 0, 200], 2.0, false);
    bands.set_line(index + 1, high);
    let colors_before = bands.colors().to_vec();
    h.run_steps(1);
    show_stop(&mut h, index);
    tap_handle(&mut h, index);
    swipe_band(&mut h, index + 1);
    assert_eq!(h.state().globe.preview.selected, Some((height, index + 1)));
    let line = |h: &Pad, i: usize| h.state().globe.map.bands.stops()[i].line;
    let colors = |h: &Pad| h.state().globe.map.bands.colors().to_vec();

    // The picker sets the fill of each selected band and of no other band.
    open_fill(&mut h);
    assert!(control(&h, "Back to 2 bands").is_some());
    type_keys(&mut h, &format!("{FILL_COLOR} hex"), "00FF00");
    let after = colors(&h);
    assert_eq!(after[index], [0, 255, 0]);
    assert_eq!(after[index + 1], [0, 255, 0]);
    for (i, (a, b)) in after.iter().zip(&colors_before).enumerate() {
        if i != index && i != index + 1 {
            assert_eq!(a, b, "band {i}");
        }
    }
    close_picker(&mut h);

    // The switch turns on each line, and each line keeps its color and its
    // weight.
    tap(&mut h, LINE);
    assert!(line(&h, index).on && line(&h, index + 1).on);
    assert_eq!(
        (line(&h, index).color, line(&h, index).weight),
        ([200, 0, 0], 1.0)
    );
    assert_eq!(line(&h, index + 1).color, [0, 0, 200]);

    // The weight of the band of the card goes to each line.
    step(&mut h, LINE_WEIGHT, true);
    assert_eq!(line(&h, index).weight, 2.25);
    assert_eq!(line(&h, index + 1).weight, 2.25);
    assert_eq!(line(&h, index).color, [200, 0, 0]);

    // The button removes the stop of each band.
    let count = h.state().globe.map.bands.stops().len();
    tap(&mut h, REMOVE_STOPS);
    assert_eq!(h.state().globe.map.bands.stops().len(), count - 2);
    assert_eq!(h.state().globe.preview.selected, None);

    // The sea stop stays.
    show_stop(&mut h, sea);
    tap_handle(&mut h, sea);
    swipe_band(&mut h, sea + 1);
    let count = h.state().globe.map.bands.stops().len();
    tap(&mut h, REMOVE_STOPS);
    assert_eq!(h.state().globe.map.bands.stops().len(), count - 1);
    assert_eq!(h.state().globe.map.bands.sea(), Some(sea));
}

#[test]
fn the_card_of_a_stop_sets_its_line() {
    use vale_app::ui::pad::raster::{FILL_COLOR, LINE, LINE_COLOR, LINE_WEIGHT};
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    show_stop(&mut h, sea);
    tap_handle(&mut h, sea);
    assert_eq!(h.state().globe.preview.selected, Some((height, sea)));
    check_controls(&h, "the card of a stop");
    let stop = |h: &Pad| h.state().globe.map.bands.stops()[sea];
    let colors = |h: &Pad| h.state().globe.map.bands.colors().to_vec();
    let before = stop(&h);
    let colors_before = colors(&h);
    assert!(!before.line.on);
    assert!(!switch_is_on(&h, LINE));
    let shade = format!("{LINE_COLOR} shade");

    // The card opens with no picker.
    assert!(control(&h, FILL_COLOR).is_some());
    assert!(control(&h, &format!("{FILL_COLOR} shade")).is_none());

    // With the line off, the card has no weight and no color of the line.
    {
        use vale_app::ui::pad::raster::{CUSTOM, FROM_FILL};
        for name in [
            &format!("Increase {LINE_WEIGHT}"),
            FROM_FILL,
            CUSTOM,
            LINE_COLOR,
        ] {
            assert!(control(&h, name).is_none(), "{name}");
        }
    }

    let switch = control(&h, LINE).unwrap();
    finger_tap(&mut h, switch.center());
    assert!(stop(&h).line.on);
    assert!(switch_is_on(&h, LINE));

    // The weight goes in steps of a quarter point from a quarter point to
    // 8 points.
    // A button is off at the end of the range.
    for (up, end) in [(true, 8.0), (false, 0.25)] {
        let button = format!("{} {LINE_WEIGHT}", if up { "Increase" } else { "Decrease" });
        for _ in 0..40 {
            if control(&h, &button).is_none() {
                break;
            }
            let weight = stop(&h).line.weight;
            step(&mut h, LINE_WEIGHT, up);
            assert_eq!((stop(&h).line.weight - weight).abs(), 0.25);
        }
        assert_eq!(stop(&h).line.weight, end);
    }
    // A typed weight takes the nearest step.
    type_value(&mut h, LINE_WEIGHT, "2.4");
    assert_eq!(stop(&h).line.weight, 2.5);
    type_value(&mut h, LINE_WEIGHT, "0.25");

    // The row of the custom color opens its picker page. The page sets the
    // color of the line and not the colors of the stop.
    let row = control(&h, LINE_COLOR).unwrap();
    finger_tap(&mut h, row.center());
    let square = control(&h, &shade).unwrap();
    finger_tap(&mut h, square.center() + vec2(40.0, 30.0));
    let after = stop(&h);
    assert_ne!(after.line.color, before.line.color);
    assert_eq!(colors(&h), colors_before);
    assert_eq!(h.state().globe.preview.selected, Some((height, sea)));
    close_picker(&mut h);

    // The project gets the line with the stop.
    let mut raster = h.state().doc.project.raster(height).unwrap().clone();
    vale_app::session::sync_record(&mut raster, &h.state().globe.map);
    let line = raster.stops[sea].line;
    let want = (true, 0.25, after.line.color);
    assert_eq!((line.on, line.weight, line.color), want);

    // A darker line takes the sea color of the stop at sea level, and it has
    // no color to pick.
    use vale_app::ui::pad::raster::{CUSTOM, DARKEN, FROM_FILL};
    let darker = control(&h, FROM_FILL).unwrap();
    finger_tap(&mut h, darker.center());
    assert!(stop(&h).line.darker);
    assert!(control(&h, LINE_COLOR).is_none());
    let slider = control(&h, DARKEN).unwrap();
    drag(
        &mut h,
        slider.left_center(),
        slider.right_center() + vec2(40.0, 0.0),
        None,
    );
    assert_eq!(stop(&h).line.darken, 1.0);
    let bands = &h.state().globe.map.bands;
    assert_eq!(bands.line_color(sea), Some([0; 3]));
    check_controls(&h, "the card of a stop with a darker line");
    let custom = control(&h, CUSTOM).unwrap();
    finger_tap(&mut h, custom.center());
    assert!(!stop(&h).line.darker);
    assert_eq!(stop(&h).line.color, after.line.color);
    assert!(control(&h, DARKEN).is_none());
}

/// Opens the keypad of a field, taps the keys of `text`, and closes the
/// keypad.
fn type_keys(h: &mut Pad, field: &str, text: &str) {
    use vale_app::ui::pad::widgets::DONE;
    tap(h, field);
    for c in text.chars() {
        tap(h, &format!("{field} {c}"));
    }
    tap(h, &format!("{field} {DONE}"));
}

/// Holds the clipboard, which all tests share.
fn one_clipboard_test() -> std::sync::MutexGuard<'static, ()> {
    static CLIPBOARD: std::sync::Mutex<()> = std::sync::Mutex::new(());
    CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner())
}

/// A long press of a finger on the middle of a control.
fn long_press(h: &mut Pad, name: &str) {
    let rect = control(h, name).unwrap_or_else(|| panic!("no control `{name}`"));
    touch(h, egui::TouchPhase::Start, rect.center(), None);
    h.run_steps(8);
    touch(h, egui::TouchPhase::End, rect.center(), None);
    h.run_steps(2);
}

/// True if no text field has the keyboard.
fn no_keyboard(h: &Pad) -> bool {
    h.ctx.memory(|m| m.focused()).is_none() && h.output().platform_output.ime.is_none()
}

#[test]
fn the_hex_keypad_opens_in_place_of_the_square_and_the_strips() {
    use vale_app::ui::pad::raster::FILL_COLOR;
    use vale_app::ui::pad::widgets::DELETE;
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    open_stops(&mut h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    show_stop(&mut h, sea);
    tap_handle(&mut h, sea);
    open_fill(&mut h);
    let card = |h: &Pad| h.state().pad.style.card.unwrap();
    let before = card(&h);
    let hex = format!("{FILL_COLOR} hex");
    let shade = format!("{FILL_COLOR} shade");
    let hue = format!("{FILL_COLOR} hue");
    let square = control(&h, &shade).unwrap();
    let strip = control(&h, &hue).unwrap();
    tap(&mut h, &hex);
    assert!(no_keyboard(&h));
    assert!(control(&h, &shade).is_none());
    assert!(control(&h, &hue).is_none());
    let place = square.union(strip);
    for key in ["1", "A", DELETE] {
        let key = control(&h, &format!("{hex} {key}")).unwrap();
        assert!(place.expand(1.0).contains_rect(key), "{key:?} in {place:?}");
    }
    assert_eq!(card(&h), before);
    check_controls(&h, "the hex keypad of a stop");

    // The first key takes the place of the whole code.
    for key in ["1", "2", "A", "B", "3", "F"] {
        tap(&mut h, &format!("{hex} {key}"));
    }
    let stop = |h: &Pad| h.state().globe.map.bands.colors()[sea];
    assert_eq!(stop(&h), [0x12, 0xab, 0x3f]);
    // A code that is too short does not change the color.
    tap(&mut h, &format!("{hex} {DELETE}"));
    assert_eq!(stop(&h), [0x12, 0xab, 0x3f]);
    tap(&mut h, &format!("{hex} 0"));
    assert_eq!(stop(&h), [0x12, 0xab, 0x30]);

    // A second tap on the field closes the keypad.
    tap(&mut h, &hex);
    assert!(control(&h, &shade).is_some());
    type_keys(&mut h, &hex, "00FF00");
    assert_eq!(stop(&h), [0, 255, 0]);
    assert!(control(&h, &shade).is_some());
    assert_eq!(card(&h), before);
}

#[test]
fn with_no_picker_open_the_keypad_of_a_field_opens_below_the_field() {
    use vale_app::ui::pad::raster::{FILL_COLOR, LINE, LINE_WEIGHT, STOP_VALUE};
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    open_stops(&mut h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    let index = sea + 2;
    show_stop(&mut h, index);
    tap_handle(&mut h, index);
    let shade = format!("{FILL_COLOR} shade");
    assert!(control(&h, &shade).is_none());

    tap(&mut h, STOP_VALUE);
    let key = control(&h, &format!("{STOP_VALUE} 7")).expect("no keypad");
    assert!(key.top() > control(&h, STOP_VALUE).unwrap().bottom());
    check_controls(&h, "the keypad of the value below its field");
    for c in ["7", "5", "0"] {
        tap(&mut h, &format!("{STOP_VALUE} {c}"));
    }
    tap(&mut h, &format!("{STOP_VALUE} Done"));
    assert_eq!(h.state().globe.map.bands.stops()[index].value, 750.0);
    assert!(control(&h, &format!("{STOP_VALUE} 7")).is_none());

    tap(&mut h, LINE);
    type_value(&mut h, LINE_WEIGHT, "2");
    assert_eq!(h.state().globe.map.bands.stops()[index].line.weight, 2.0);
    assert!(control(&h, &shade).is_none());
}

#[test]
fn a_band_color_and_the_shade_color_stay_opaque() {
    use vale_app::ui::pad::raster::FILL_COLOR;
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    open_stops(&mut h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    show_stop(&mut h, sea);
    tap_handle(&mut h, sea);
    open_fill(&mut h);
    assert!(control(&h, &format!("{FILL_COLOR} hue")).is_some());
    assert!(control(&h, &format!("{FILL_COLOR} opacity")).is_none());
    // A code with an alpha does not change an opaque color.
    let hex = format!("{FILL_COLOR} hex");
    type_keys(&mut h, &hex, "00FF0080");
    assert_eq!(h.state().globe.map.bands.colors()[sea], [0, 255, 0]);

    let (h, _) = eyedropper_page();
    assert!(control(&h, "Shade color hue").is_some());
    assert!(control(&h, "Shade color opacity").is_none());
}

#[test]
fn a_long_press_on_a_field_opens_copy_and_paste_with_no_keyboard() {
    let _clipboard = one_clipboard_test();
    use vale_app::ui::pad::raster::FILL_COLOR;
    use vale_app::ui::pad::widgets::{COPY, PASTE};
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    open_stops(&mut h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    show_stop(&mut h, sea);
    tap_handle(&mut h, sea);
    open_fill(&mut h);
    let hex = format!("{FILL_COLOR} hex");
    let code = vale_app::ui::pad::widgets::hex_text(vale_app::ui::pad::widgets::opaque(
        h.state().globe.map.bands.colors()[sea],
    ));
    long_press(&mut h, &hex);
    assert!(no_keyboard(&h));
    assert!(control(&h, COPY).is_some());
    screenshot::save(&mut h, "pad-edit-menu");
    check_controls(&h, "the edit menu of a field");
    tap(&mut h, COPY);
    assert!(control(&h, COPY).is_none());
    assert_eq!(vale_app::clipboard::get(), Some(code));

    // A paste takes the place of the whole code, and the card stays open.
    vale_app::clipboard::set(&h.ctx, " #123456 ");
    long_press(&mut h, &hex);
    tap(&mut h, PASTE);
    assert!(no_keyboard(&h));
    assert_eq!(h.state().globe.map.bands.colors()[sea], [0x12, 0x34, 0x56]);
    assert!(h.state().globe.preview.selected.is_some());

    // A press outside the menu closes it.
    long_press(&mut h, &hex);
    let shade = control(&h, &format!("{FILL_COLOR} shade")).unwrap();
    touch(&mut h, egui::TouchPhase::Start, shade.center(), None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, shade.center(), None);
    h.run_steps(2);
    assert!(control(&h, COPY).is_none());
}

#[test]
fn a_paste_from_the_edit_menu_renames_a_layer() {
    let _clipboard = one_clipboard_test();
    use vale_app::ui::pad::widgets::PASTE;
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    vale_app::clipboard::set(&h.ctx, "Ridges");
    long_press(&mut h, LAYER_NAME);
    assert!(no_keyboard(&h));
    tap(&mut h, PASTE);
    assert_eq!(raster_name(&h, height), "Ridges");
}

/// The texts that the last frame painted, with their places.
fn painted_texts(h: &Pad) -> Vec<(String, Rect)> {
    fn visit(shape: &egui::Shape, texts: &mut Vec<(String, Rect)>) {
        match shape {
            egui::Shape::Text(text) => {
                texts.push((text.galley.text().to_owned(), text.visual_bounding_rect()));
            }
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| visit(s, texts)),
            _ => {}
        }
    }
    let mut texts = Vec::new();
    for clipped in &h.output().shapes {
        visit(&clipped.shape, &mut texts);
    }
    texts
}

#[test]
fn a_dragged_stop_shows_its_value_and_its_range_and_the_histogram_marks_it() {
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    open_stops(&mut h);
    let bands = h.state().globe.map.bands.clone();
    let sea = bands.sea().unwrap();
    let index = sea + 2;
    let span = bands.max() - bands.min();
    let text = |v: f64| vale_app::world::value_text(v, span, "m");
    let range = format!(
        "{} to {}",
        text(bands.stops()[index - 1].value),
        text(bands.stops()[index + 1].value)
    );
    // The page shows the histogram and the stop.
    let histogram = h.get_by_label(HISTOGRAM).rect();
    let card = panel(&h, Panel::Layers).unwrap();
    assert!(card.contains_rect(histogram), "{histogram:?}");
    let from = seam(&h, index);
    assert!(card.contains(from), "{from:?}");
    let to = from - vec2(0.0, 40.0);
    touch(&mut h, egui::TouchPhase::Start, from, None);
    h.step();
    let start = h.state().globe.map.bands.stops()[index].value;
    let mut seen = 0;
    for i in 1..=6 {
        let pos = from.lerp(to, i as f32 / 6.0);
        touch(&mut h, egui::TouchPhase::Move, pos, None);
        h.step();
        let value = h.state().globe.map.bands.stops()[index].value;
        // The drag starts after a few points.
        if value == start {
            continue;
        }
        seen += 1;
        // The value stays on its seam, next to the range of the stop.
        let texts = painted_texts(&h);
        let on_seam =
            |t: &str| (texts.iter()).any(|(s, r)| s == t && (r.center().y - from.y).abs() < 2.0);
        assert!(on_seam(&text(value)), "frame {i}: no {value} in {texts:?}");
        assert!(on_seam(&range), "frame {i}: no {range}");
        // The histogram marks the value of the stop.
        let (min, max) = (bands.min(), bands.max());
        let x = histogram.left() + ((value - min) / (max - min)) as f32 * histogram.width();
        let marked = painted_shapes(&h).iter().any(|shape| match shape {
            egui::Shape::LineSegment { points, stroke } => {
                stroke.color == vale_app::ui::pad::theme::ACCENT
                    && (points[0].x - x).abs() < 0.5
                    && histogram.contains(points[0])
            }
            _ => false,
        });
        assert!(marked, "frame {i}: no mark at {x}");
    }
    assert!(seen >= 3, "{seen}");
    touch(&mut h, egui::TouchPhase::End, to, None);
    h.run_steps(3);
    assert!(!painted_texts(&h).iter().any(|(t, _)| *t == range));
}

#[test]
fn reset_colors_asks_first_and_puts_back_the_default_stops() {
    use vale_app::ui::pad::raster::{RESET, RESET_STOPS};
    let mut h = painted_pad(BOARDS[0]);
    let height = open_height(&mut h);
    let bands = h.state().globe.map.bands.clone();
    let default = vale_terrain::Bands::with_range(bands.min(), bands.max(), true).unwrap();
    let default = default.stops().to_vec();
    let disabled = |h: &Pad| h.get_by_label(RESET_STOPS).accesskit_node().is_disabled();
    // A new stop changes the stops.
    let count = bands.stops().len();
    open_stops(&mut h);
    let value = widest_gap_value(&bands);
    assert!(h.state_mut().globe.map.bands.add(value).is_some());
    h.run_steps(2);
    assert_eq!(h.state().globe.map.bands.stops().len(), count + 1);
    scroll_to_row(&mut h, RESET_STOPS);
    assert!(!disabled(&h));
    // A tap on the row opens the card, and a tap outside closes it with no
    // change.
    tap(&mut h, RESET_STOPS);
    let card = h.state().pad.style.reset_card.unwrap();
    check_controls(&h, "with the card of the reset");
    let panel = panel(&h, Panel::Layers).unwrap();
    assert!(card.right() < panel.left(), "{card:?}");
    finger_tap(&mut h, pos2(panel.left() + 6.0, panel.top() + 130.0));
    assert_eq!(h.state().pad.style.reset_card, None);
    assert_eq!(h.state().globe.map.bands.stops().len(), count + 1);
    // The Reset button of the card puts back the default stops.
    tap(&mut h, RESET_STOPS);
    tap(&mut h, RESET);
    assert_eq!(h.state().globe.map.bands.stops(), default);
    assert_eq!(h.state().pad.style.reset_card, None);
    assert_eq!(h.state().globe.preview.selected, None);
    assert!(disabled(&h));
    assert_eq!(h.state().pad.layer, Some(LayerRef::Raster(height)));
    assert_eq!(h.state().pad.page, Some(Page::Stops));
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

#[test]
fn the_selectable_list_ignores_swipes_and_holds_and_a_tap_checks_a_layer() {
    use vale_app::ui::pad::selectable::{SELECTABLE, layer_row_name};
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    h.state_mut().select(Some(LayerRef::Vector(rivers)));
    h.state_mut().globe.tool = Tool::Select;
    h.run_steps(2);
    scroll_strip_to(&mut h, SELECTABLE);
    tap(&mut h, SELECTABLE);
    let row = layer_row_name("Rivers");
    let rect = control(&h, &row).unwrap();
    let checked = h.state().selectable_checked(rivers);
    for dx in [-120.0, 120.0] {
        drag(&mut h, rect.center(), rect.center() + vec2(dx, 0.0), None);
        assert_eq!(control(&h, &row), Some(rect), "{dx}");
        assert!(control(&h, "Delete Rivers").is_none(), "{dx}");
        assert_eq!(h.state().selectable_checked(rivers), checked, "{dx}");
    }
    // A hold does not lift the row.
    touch(&mut h, egui::TouchPhase::Start, rect.center(), None);
    h.run_steps(60);
    touch(&mut h, egui::TouchPhase::End, rect.center(), None);
    h.run_steps(3);
    assert_eq!(control(&h, &row), Some(rect));
    assert!(h.state().pad.selectable);
    let checked = h.state().selectable_checked(rivers);
    tap(&mut h, &row);
    assert_ne!(h.state().selectable_checked(rivers), checked);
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
fn the_stops_page_on_the_globe_has_no_fit_to_frame_row() {
    use vale_app::ui::pad::raster::{FIT_TO_FRAME, RESET_STOPS};
    let mut h = painted_pad(BOARDS[0]);
    open_height(&mut h);
    open_stops(&mut h);
    scroll_to_row(&mut h, RESET_STOPS);
    assert!(control(&h, RESET_STOPS).is_some());
    assert!(control(&h, FIT_TO_FRAME).is_none());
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

#[test]
fn a_typed_value_moves_the_selected_stop() {
    use vale_app::ui::pad::raster::STOP_VALUE;
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    let index = sea + 1;
    show_stop(&mut h, index);
    tap_handle(&mut h, index);
    assert_eq!(h.state().globe.preview.selected, Some((height, index)));
    type_keys(&mut h, STOP_VALUE, "123");
    assert!(no_keyboard(&h));
    assert_eq!(h.state().globe.map.bands.stops()[index].value, 123.0);
    // A value past the next stop stops short of it.
    let next = h.state().globe.map.bands.stops()[index + 1].value;
    type_keys(&mut h, STOP_VALUE, "99999");
    let value = h.state().globe.map.bands.stops()[index].value;
    assert!(value < next && value > next - 2.0, "{value}");
}

#[test]
fn a_tap_chooses_each_display() {
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    let display = |h: &Pad| h.state().doc.project.raster(height).unwrap().display;
    assert_eq!(display(&h), RasterDisplay::Bands);
    for (name, shown) in [
        ("Gradient", RasterDisplay::Gradient),
        ("Grey", RasterDisplay::Grey),
        ("Bands", RasterDisplay::Bands),
    ] {
        tap(&mut h, name);
        assert_eq!(display(&h), shown, "{name}");
    }
    let card = panel(&h, Panel::Layers).unwrap();
    let row = h
        .get_by_label(vale_app::ui::pad::raster::COLOR_STOPS)
        .rect();
    assert!(card.contains_rect(row), "{row:?} is not in {card:?}");
}

#[test]
#[ignore = "gpu"]
fn a_change_in_the_panel_of_a_raster_layer_shows_on_the_globe_in_the_same_frame() {
    let _gpu = one_gpu_test();
    let mut h = gpu_pad(BOARDS[1]);
    let height = open_height(&mut h);
    assert!(h.state_mut().set_raster_rivers(height, false));
    let globe = &mut h.state_mut().globe;
    globe.preview.graticule = false;
    globe.view = GlobeView::centered(0.0, 0.0);
    let meters = 1100.0;
    globe.map.fill(Elevation::default().level(meters));
    h.run_steps(3);
    let center = |h: &mut Pad| {
        let img = h.render().unwrap();
        let c = h.state().globe.rect.center();
        let p = img.get_pixel(c.x as u32, c.y as u32).0;
        [p[0], p[1], p[2]]
    };
    let card = panel(&h, Panel::Layers).unwrap();
    assert!(!card.contains(h.state().globe.rect.center()));
    // The color of the band of the height in the Bands display.
    let band_color = |h: &Pad| {
        let bands = h.state().globe.map.bands.bands();
        let band = bands.iter().find(|b| b.min <= meters && meters < b.max);
        band.unwrap().color
    };
    let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 3);
    assert!(near(center(&mut h), band_color(&h)));

    // The frame of the tap on Grey draws the globe in grey.
    let pos = control(&h, "Grey").unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, pos, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, pos, None);
    h.step();
    let display = h.state().doc.project.raster(height).unwrap().display;
    assert_eq!(display, RasterDisplay::Grey);
    let level = (f32::from(Elevation::default().level(meters)) / 65535.0 * 255.0).round() as u8;
    let grey = center(&mut h);
    assert!(near(grey, [level; 3]), "{grey:?}");
    tap(&mut h, "Bands");

    // Each frame of the drag of a stop draws the globe with the stop of
    // that frame.
    let bands = h.state().globe.map.bands.clone();
    let index = bands.stops().iter().position(|s| s.value > meters).unwrap();
    let to = bands.stops()[index - 1].value + 50.0;
    assert!(to < meters);
    open_stops(&mut h);
    show_stop(&mut h, index);
    // A drag down far moves the stop below `to`.
    let from = seam(&h, index);
    let to = pos2(from.x, from.y + 200.0);
    let before = band_color(&h);
    touch(&mut h, egui::TouchPhase::Start, from, None);
    h.step();
    for i in 1..=6 {
        let pos = from.lerp(to, i as f32 / 6.0);
        touch(&mut h, egui::TouchPhase::Move, pos, None);
        h.step();
        let shown = center(&mut h);
        assert!(near(shown, band_color(&h)), "frame {i}: {shown:?}");
    }
    touch(&mut h, egui::TouchPhase::End, to, None);
    h.step();
    assert_ne!(band_color(&h), before);
}

#[test]
fn the_panel_of_a_layer_that_is_not_a_height_layer_changes_its_unit() {
    use vale_app::ui::pad::raster::UNIT;
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = painted_pad(size);
        let spec = vale_app::ui::RasterSpec {
            name: "Rain".to_string(),
            unit: "mm".to_string(),
            min: 0.0,
            max: 4000.0,
            face_size: 128,
        };
        let rain = h.state_mut().add_raster(spec).unwrap();
        h.run_steps(2);
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Rain");
        check_controls(&h, &format!("{what} in the panel of Rain"));
        let card = panel(&h, Panel::Layers).unwrap();
        assert!(card.contains_rect(control(&h, UNIT).unwrap()), "{what}");
        tap(&mut h, UNIT);
        h.event(egui::Event::Text("/yr".to_string()));
        h.run_steps(2);
        let unit = &h.state().doc.project.raster(rain).unwrap().unit;
        assert_eq!(unit, "mm/yr", "{what}");
    }
}

/// The line features of a layer.
fn line_features(h: &Pad, id: vale_store::LayerId) -> Vec<vale_store::Feature> {
    h.state().doc.project.layer(id).unwrap().features.clone()
}

/// A pen stroke on the canvas, and the saves of the frames after it.
fn line_stroke(h: &mut Pad, from: Pos2, to: Pos2) {
    drag(h, from, to, Some(0.5));
    for _ in 0..3 {
        step_and_save(h, false);
    }
}

#[test]
fn the_vector_cell_is_the_line_cell_for_a_line_layer() {
    let mut h = pad(BOARDS[0]);
    let draw = draw_cell(&h);
    let rivers = vector(&h, "Rivers");
    h.state_mut().select(Some(LayerRef::Vector(rivers)));
    h.run_steps(2);
    assert_eq!(control(&h, VECTOR), Some(draw));
    assert_eq!(h.state().pad.vector_face, Some(LINE));
    for name in [SCULPT, TERRAIN, STRIP_SIZE, STRIP_STRENGTH] {
        assert!(control(&h, name).is_none(), "{name}");
    }
    // The context strip shows the controls of the line tool only while it
    // is the tool.
    assert!(control(&h, SMOOTHING).is_none());
    assert!(!h.state().globe.lining());
    quick_tap(&mut h, VECTOR);
    assert_eq!(h.state().globe.tool, Tool::Line);
    assert!(h.state().globe.lining());
    assert!(control(&h, SMOOTHING).is_some());
    // A finger turns the globe and draws no line.
    let center = h.state().globe.rect.center();
    let before = line_features(&h, rivers);
    drag(&mut h, center, center + vec2(120.0, 0.0), None);
    assert_eq!(line_features(&h, rivers), before);
    // A layer of points has no line tool.
    let places = vector(&h, "Places");
    h.state_mut().select(Some(LayerRef::Vector(places)));
    h.run_steps(2);
    assert_eq!(h.state().pad.vector_face, Some(vale_app::ui::pad::POINT));
    assert!(!h.state().globe.lining());
}

#[test]
fn a_line_stroke_is_one_feature_that_undo_removes_and_a_stroke_from_its_end_extends_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    let rivers = vector(&h, "Rivers");
    h.state_mut().select(Some(LayerRef::Vector(rivers)));
    h.run_steps(2);
    quick_tap(&mut h, VECTOR);
    let before = line_features(&h, rivers);
    let saved = saves(&h);

    let center = h.state().globe.rect.center();
    let (from, to) = (center + vec2(-150.0, 40.0), center + vec2(150.0, -40.0));
    line_stroke(&mut h, from, to);
    let after = line_features(&h, rivers);
    assert_eq!(after.len(), before.len() + 1);
    assert_eq!(after[..before.len()], before[..]);
    let line = after.last().unwrap().clone();
    assert!(before.iter().all(|f| f.uuid() != line.uuid()));
    let vale_store::Geometry::Lines(parts) = &line.geometry else {
        panic!("not a line");
    };
    assert_eq!(parts.len(), 1);
    // The line runs from the start of the stroke to its end.
    let globe = &h.state().globe;
    let ends = [parts[0][0], parts[0][parts[0].len() - 1]];
    let [start, end] = ends.map(|p| {
        let dir = vale_app::globe::math::lonlat_to_dir(p[0], p[1]);
        globe.view.project(globe.rect, dir).unwrap()
    });
    assert!(start.distance(from) < 0.5 && end.distance(to) < 0.5);
    assert_eq!(saves(&h), saved + 1);

    tap(&mut h, "Undo");
    assert_eq!(line_features(&h, rivers), before);
    tap(&mut h, "Redo");
    assert_eq!(line_features(&h, rivers), after);

    // A stroke that starts near the end of the line extends it.
    line_stroke(&mut h, end + vec2(4.0, 3.0), end + vec2(60.0, 80.0));
    let extended = line_features(&h, rivers);
    assert_eq!(extended.len(), after.len());
    let joined = extended.last().unwrap();
    assert_eq!(joined.uuid(), line.uuid());
    let vale_store::Geometry::Lines(joined_parts) = &joined.geometry else {
        panic!("not a line");
    };
    assert_eq!(joined_parts[0][..parts[0].len()], parts[0][..]);
    assert!(joined_parts[0].len() > parts[0].len());
    tap(&mut h, "Undo");
    assert_eq!(line_features(&h, rivers), after);
}

#[test]
fn a_fitted_line_is_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = empty_pad(BOARDS[0]);
    h.state_mut().globe.set_face_size(256);
    h.state_mut().add_height();
    h.run_steps(2);
    let state = h.state_mut();
    state.session = Some(Session::open(&dir.path().join("w.gpkg"), &mut state.doc).unwrap());
    state.save_waiting().unwrap();
    h.run_steps(2);
    let rivers = vector(&h, "Rivers");
    h.state_mut().select(Some(LayerRef::Vector(rivers)));
    h.run_steps(2);
    quick_tap(&mut h, VECTOR);
    assert!(h.state().globe.fit_layer.is_some());
    tap(&mut h, TERRAIN_FIT);
    assert!(h.state().globe.line.fit);
    let before = line_features(&h, rivers);
    let saved = saves(&h);

    let center = h.state().globe.rect.center();
    line_stroke(
        &mut h,
        center + vec2(-150.0, 40.0),
        center + vec2(150.0, -40.0),
    );
    let after = line_features(&h, rivers);
    assert_eq!(after.len(), before.len() + 1);
    assert_eq!(saves(&h), saved + 1);
    tap(&mut h, "Undo");
    assert_eq!(line_features(&h, rivers), before);
    tap(&mut h, "Redo");
    assert_eq!(line_features(&h, rivers), after);
}

#[test]
fn the_terrain_fit_controls_are_touch_size_in_each_layout() {
    let touch = |r: Rect| r.width() >= 44.0 && r.height() >= 44.0;
    for (size, safe) in measure_screens() {
        let what = format!("{size:?}");
        let mut h = safe_pad(size, safe);
        let lines = h.state_mut().doc.add_layer(vale_store::GeometryKind::Line);
        h.state_mut().select(Some(LayerRef::Vector(lines)));
        h.run_steps(2);
        quick_tap(&mut h, VECTOR);
        scroll_column_to_end(&mut h);
        // The rail has the Smoothing slider as a bare track.
        let r = h.state().pad.rects.unwrap();
        let bare_rail = r.rail && matches!(r.brush_card, BrushCard::Bare(_));
        if matches!(r.brush_card, BrushCard::Full(_)) || bare_rail {
            for name in [TERRAIN_FIT, SMOOTHING] {
                let rect = control(&h, name).unwrap_or_else(|| panic!("{what}: no {name}"));
                assert!(touch(rect), "{what}: {name} is {rect:?}");
            }
            assert!(!disabled(&h, TERRAIN_FIT), "{what}");
            tap(&mut h, TERRAIN_FIT);
            assert!(h.state().globe.line.fit, "{what}");
            tap(&mut h, TERRAIN_FIT);
            assert!(!h.state().globe.line.fit, "{what}");
            check_controls(&h, &what);
        } else {
            assert!(control(&h, SMOOTHING).is_none(), "{what}");
        }
        scroll_strip_to(&mut h, "Brush settings");
        tap(&mut h, "Brush settings");
        // The balance slider is disabled while the fit is off.
        assert!(disabled(&h, TERRAIN_BALANCE), "{what}");
        scroll_brush_to(&mut h, TERRAIN_FIT_SWITCH);
        tap(&mut h, TERRAIN_FIT_SWITCH);
        assert!(h.state().globe.line.fit, "{what}");
        assert!(!disabled(&h, TERRAIN_BALANCE), "{what}");
        for name in [TERRAIN_FIT_SWITCH, TERRAIN_BALANCE] {
            scroll_brush_to(&mut h, name);
            let rect = control(&h, name).unwrap_or_else(|| panic!("{what}: no {name}"));
            assert!(touch(rect), "{what}: {name} is {rect:?}");
        }
        check_controls(&h, &format!("{what} with the brush panel"));
        check_safe(&h, size, safe, &what);
        screenshot::save(&mut h, &format!("pad-terrain-fit-{}", size.0));
    }
}

/// Scrolls the Brush panel until a control is inside it, with a drag up on
/// the margin at the left of the rows.
fn scroll_brush_to(h: &mut Pad, name: &str) {
    for _ in 0..8 {
        let card = panel(h, Panel::Brush).unwrap();
        let inside = |rect: Rect| card.contains_rect(rect);
        if control(h, name).is_some_and(inside) {
            return;
        }
        let from = clear_of_handle(h, pos2(card.left() + 6.0, card.bottom() - 60.0));
        drag(h, from, from - vec2(0.0, 120.0), None);
    }
}

/// `at`, or a place right of the width handle of the dock if the handle
/// takes a drag at `at`.
fn clear_of_handle(h: &Pad, at: Pos2) -> Pos2 {
    match control(h, vale_app::ui::pad::dock_ui::DOCK_WIDTH) {
        Some(handle) if handle.contains(at) => pos2(handle.right() + 6.0, at.y),
        _ => at,
    }
}

#[test]
fn with_no_height_layer_the_terrain_fit_is_disabled() {
    let mut h = empty_pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    h.state_mut().select(Some(LayerRef::Vector(rivers)));
    h.run_steps(2);
    quick_tap(&mut h, VECTOR);
    assert!(h.state().globe.fit_layer.is_none());
    // A disabled control takes no touch.
    assert!(disabled(&h, TERRAIN_FIT) && control(&h, TERRAIN_FIT).is_none());
    tap(&mut h, "Brush settings");
    for name in [TERRAIN_FIT_SWITCH, TERRAIN_BALANCE] {
        assert!(disabled(&h, name) && control(&h, name).is_none(), "{name}");
    }
    // A height layer enables the switch.
    h.state_mut().globe.set_face_size(64);
    h.state_mut().add_height();
    h.state_mut().select(Some(LayerRef::Vector(rivers)));
    h.run_steps(2);
    assert!(!disabled(&h, TERRAIN_FIT));
}

#[test]
fn the_draw_cell_is_the_polygon_cell_for_a_polygon_layer() {
    let mut h = pad(BOARDS[0]);
    let draw = draw_cell(&h);
    let areas = h
        .state_mut()
        .doc
        .add_layer(vale_store::GeometryKind::Polygon);
    h.state_mut().select(Some(LayerRef::Vector(areas)));
    h.run_steps(2);
    assert_eq!(control(&h, VECTOR), Some(draw));
    assert_eq!(h.state().pad.vector_face, Some(POLYGON));
    assert!(control(&h, SMOOTHING).is_none());
    assert!(control(&h, vale_app::ui::pad::POLYGON_MODE).is_none());
    assert!(!h.state().globe.filling());
    quick_tap(&mut h, VECTOR);
    assert_eq!(h.state().globe.tool, Tool::Polygon);
    assert!(h.state().globe.filling());
    assert!(control(&h, SMOOTHING).is_some());
    assert!(control(&h, vale_app::ui::pad::POLYGON_MODE).is_some());
    // In a line layer, the tool draws lines.
    let rivers = vector(&h, "Rivers");
    h.state_mut().select(Some(LayerRef::Vector(rivers)));
    h.run_steps(2);
    assert!(h.state().globe.lining());
    h.state_mut().select(Some(LayerRef::Vector(areas)));
    h.run_steps(2);
    assert!(h.state().globe.filling());
}

#[test]
fn a_polygon_stroke_is_one_feature_that_undo_removes() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    let areas = h
        .state_mut()
        .doc
        .add_layer(vale_store::GeometryKind::Polygon);
    h.state_mut().select(Some(LayerRef::Vector(areas)));
    h.step();
    let now = std::time::Instant::now();
    h.state_mut().save_tick(false, now);
    h.state_mut()
        .save_tick(false, now + std::time::Duration::from_secs(5));
    quick_tap(&mut h, VECTOR);
    h.state_mut().globe.snap.on = false;
    let saved = saves(&h);

    // Three sides of a square. The polygon closes the fourth side.
    let c = h.state().globe.rect.center();
    let corners = [
        vec2(-80.0, -80.0),
        vec2(-80.0, 80.0),
        vec2(80.0, 80.0),
        vec2(80.0, -80.0),
    ];
    pen_path(&mut h, &corners.map(|v| c + v));
    for _ in 0..3 {
        step_and_save(&mut h, false);
    }
    let after = line_features(&h, areas);
    assert_eq!(after.len(), 1);
    let vale_store::Geometry::Polygons(polygons) = &after[0].geometry else {
        panic!("not a polygon");
    };
    assert_eq!(polygons.len(), 1);
    // The fourth side is the short arc between the ends of the stroke, and
    // the middle of the square is inside.
    use vale_app::globe::math::{cross, dot, lonlat_to_dir, normalize};
    let globe = &h.state().globe;
    let dirs: Vec<[f64; 3]> = polygons[0][0]
        .iter()
        .map(|p| lonlat_to_dir(p[0], p[1]))
        .collect();
    let ring: Vec<Pos2> = dirs
        .iter()
        .map(|&d| globe.view.project(globe.rect, d).unwrap())
        .collect();
    let at = |v: egui::Vec2| ring.iter().position(|p| p.distance(c + v) < 0.5);
    let (start, end) = (at(corners[0]).unwrap(), at(corners[3]).unwrap());
    let normal = normalize(cross(dirs[end], dirs[start]));
    let n = ring.len() - 1;
    let mut k = end;
    while k != start {
        assert!(dot(dirs[k], normal).abs() < 1e-9, "{ring:?}");
        k = (k + 1) % n;
    }
    let middle = globe.view.unproject(globe.rect, c).unwrap();
    let rings = [vale_app::globe::vector::ring(&polygons[0][0], false)];
    assert!(vale_app::globe::vector::contains(&rings, middle));
    assert_eq!(saves(&h), saved + 1);

    tap(&mut h, "Undo");
    assert!(line_features(&h, areas).is_empty());
    tap(&mut h, "Redo");
    assert_eq!(line_features(&h, areas), after);
}

#[test]
fn the_style_section_has_the_smoothing_and_the_minimum_feature_size() {
    use vale_app::ui::pad::raster::{BLEND_DEPTH, FEATURE_SIZE, LAND_SIZE, SEA_SIZE, SMOOTHING};
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = painted_pad(size);
        let height = open_height(&mut h);
        let smoothing = |h: &Pad| h.state().doc.project.raster(height).unwrap().smoothing;
        assert!(smoothing(&h).on, "{what}");
        let stepper = format!("Increase {BLEND_DEPTH}");
        for name in [SMOOTHING, LAND_SIZE, SEA_SIZE, &stepper] {
            scroll_to(&mut h, name);
            let card = panel(&h, Panel::Layers).unwrap();
            let rect = control(&h, name).unwrap_or_else(|| panic!("{what}: no {name}"));
            assert!(card.contains_rect(rect), "{what}: {name} is {rect:?}");
        }
        assert!(control(&h, FEATURE_SIZE).is_none(), "{what}");
        check_controls(&h, &format!("{what} with the smoothing"));
        screenshot::save(&mut h, &format!("pad-smoothing-{}", size.0));

        set_number(&mut h, LAND_SIZE, "0");
        assert_eq!(smoothing(&h).feature_size, 0.0, "{what}");
        set_number(&mut h, SEA_SIZE, "6");
        assert_eq!(smoothing(&h).sea_feature_size, 6.0, "{what}");
        assert_eq!(smoothing(&h).feature_size, 0.0, "{what}");
        scrolled_step(&mut h, BLEND_DEPTH, true);
        assert_eq!(smoothing(&h).blend_depth, 210.0, "{what}");
        set_number(&mut h, BLEND_DEPTH, "1500");
        assert_eq!(smoothing(&h).blend_depth, 1500.0, "{what}");
        scroll_to_control(&mut h, SMOOTHING);

        tap(&mut h, SMOOTHING);
        assert!(!smoothing(&h).on, "{what}");
        for name in [LAND_SIZE, SEA_SIZE, &stepper] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        tap(&mut h, SMOOTHING);
        assert!(smoothing(&h).on, "{what}");
    }
}

#[test]
fn the_style_section_of_another_raster_layer_has_one_feature_size() {
    use vale_app::ui::pad::raster::{BLEND_DEPTH, FEATURE_SIZE, LAND_SIZE, SEA_SIZE};
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = painted_pad(size);
        let spec = vale_app::ui::RasterSpec {
            name: "Rain".to_string(),
            unit: "mm".to_string(),
            min: 0.0,
            max: 4000.0,
            face_size: 128,
        };
        let rain = h.state_mut().add_raster(spec).unwrap();
        h.run_steps(2);
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Rain");
        scroll_to(&mut h, FEATURE_SIZE);
        let card = panel(&h, Panel::Layers).unwrap();
        let rect = control(&h, FEATURE_SIZE).unwrap_or_else(|| panic!("{what}: no slider"));
        assert!(card.contains_rect(rect), "{what}: {rect:?}");
        let stepper = format!("Increase {BLEND_DEPTH}");
        for name in [LAND_SIZE, SEA_SIZE, &stepper] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        set_number(&mut h, FEATURE_SIZE, "3");
        let smoothing = h.state().doc.project.raster(rain).unwrap().smoothing;
        assert_eq!(smoothing.feature_size, 3.0, "{what}");
    }
}

#[test]
fn the_style_section_has_the_switch_of_the_band_lines() {
    use vale_app::ui::pad::raster::BAND_LINES;
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = painted_pad(size);
        let height = open_height(&mut h);
        let lines = |h: &Pad| h.state().doc.project.raster(height).unwrap().lines;
        assert!(lines(&h), "{what}");
        scroll_to(&mut h, BAND_LINES);
        let card = panel(&h, Panel::Layers).unwrap();
        let rect = control(&h, BAND_LINES).unwrap_or_else(|| panic!("{what}: no switch"));
        assert!(card.contains_rect(rect), "{what}: the switch is {rect:?}");
        check_controls(&h, &format!("{what} with the band lines"));
        tap(&mut h, BAND_LINES);
        assert!(!lines(&h), "{what}");
        tap(&mut h, BAND_LINES);
        assert!(lines(&h), "{what}");
    }
}

/// The controls of the page of the hillshade, from the top.
const HILLSHADE_PAGE: [&str; 7] = [
    raster::HILLSHADE_ON,
    raster::HILLSHADE_OPACITY,
    raster::HILLSHADE_HIGHLIGHTS,
    raster::HILLSHADE_AZIMUTH,
    raster::HILLSHADE_ALTITUDE,
    raster::HILLSHADE_RELIEF,
    raster::HILLSHADE_COLOR,
];

/// A pad of `size` with the page of the hillshade of the height layer open
/// and the hillshade on.
fn hillshade_page(size: (f32, f32)) -> (Pad, RasterId) {
    let mut h = painted_pad(size);
    let height = open_height(&mut h);
    scroll_to(&mut h, raster::HILLSHADE);
    tap(&mut h, raster::HILLSHADE);
    tap(&mut h, raster::HILLSHADE_ON);
    (h, height)
}

fn hillshade_of(h: &Pad, id: RasterId) -> Hillshade {
    h.state().doc.project.raster(id).unwrap().hillshade
}

#[test]
fn the_hillshade_row_of_a_height_layer_opens_its_page() {
    use raster::{COLOR_STOPS, HILLSHADE};
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = painted_pad(size);
        open_height(&mut h);
        scroll_to(&mut h, HILLSHADE);
        let card = panel(&h, Panel::Layers).unwrap();
        let rect = control(&h, HILLSHADE).unwrap_or_else(|| panic!("{what}: no row"));
        assert!(card.contains_rect(rect), "{what}: the row is {rect:?}");
        for name in HILLSHADE_PAGE {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        tap(&mut h, HILLSHADE);
        assert_eq!(h.state().pad.page, Some(Page::Hillshade), "{what}");
        tap(&mut h, "Back to Height");
        assert_eq!(h.state().pad.page, None, "{what}");

        // A layer that is not a height layer has no hillshade.
        let spec = vale_app::ui::RasterSpec {
            name: "Rain".to_string(),
            unit: "mm".to_string(),
            min: 0.0,
            max: 4000.0,
            face_size: 128,
        };
        let rain = h.state_mut().add_raster(spec).unwrap();
        h.state_mut().pad.layer = Some(LayerRef::Raster(rain));
        h.run_steps(2);
        scroll_to(&mut h, COLOR_STOPS);
        assert!(control(&h, COLOR_STOPS).is_some(), "{what}");
        assert!(control(&h, HILLSHADE).is_none(), "{what}");
    }
}

#[test]
fn the_hillshade_page_has_each_control_inside_the_card() {
    use raster::{HILLSHADE, HILLSHADE_HIGHLIGHTS, HILLSHADE_ON, HILLSHADE_OPACITY};
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = painted_pad(size);
        let height = open_height(&mut h);
        scroll_to(&mut h, HILLSHADE);
        tap(&mut h, HILLSHADE);
        assert!(!hillshade_of(&h, height).on, "{what}");
        for name in &HILLSHADE_PAGE[1..] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        tap(&mut h, HILLSHADE_ON);
        assert!(hillshade_of(&h, height).on, "{what}");
        for name in HILLSHADE_PAGE {
            scroll_to(&mut h, name);
            let card = panel(&h, Panel::Layers).unwrap();
            let rect = control(&h, name).unwrap_or_else(|| panic!("{what}: no {name}"));
            assert!(card.contains_rect(rect), "{what}: {name} is {rect:?}");
            check_controls(&h, &format!("{what} at {name}"));
        }
        screenshot::save(&mut h, &format!("pad-hillshade-{}", size.0));

        // The opacity is in whole percents.
        set_number(&mut h, HILLSHADE_OPACITY, "0");
        assert_eq!(hillshade_of(&h, height).opacity, 0.0, "{what}");
        set_number(&mut h, HILLSHADE_OPACITY, "40.4");
        assert_eq!(hillshade_of(&h, height).opacity, 0.4, "{what}");
        let opacity = hillshade_of(&h, height).opacity;
        assert!(opacity > 0.0, "{what}: {opacity}");

        // The highlights start on, and a tap turns them off.
        assert!(hillshade_of(&h, height).highlights, "{what}");
        scroll_to_row(&mut h, HILLSHADE_HIGHLIGHTS);
        tap(&mut h, HILLSHADE_HIGHLIGHTS);
        assert!(!hillshade_of(&h, height).highlights, "{what}");

        // The switch hides the rows, and the layer keeps their values.
        scroll_to_row(&mut h, HILLSHADE_ON);
        tap(&mut h, HILLSHADE_ON);
        let off = Hillshade {
            on: false,
            opacity,
            highlights: false,
            ..Hillshade::default()
        };
        assert_eq!(hillshade_of(&h, height), off, "{what}");
        for name in &HILLSHADE_PAGE[1..] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
    }
}

#[test]
fn a_tap_on_the_compass_dial_sets_the_light_direction() {
    use raster::HILLSHADE_AZIMUTH;
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let (mut h, height) = hillshade_page(size);
        scroll_to_row(&mut h, HILLSHADE_AZIMUTH);
        let r = control(&h, HILLSHADE_AZIMUTH).unwrap();
        let center = r.center();
        let azimuth = |h: &Pad| hillshade_of(h, height).azimuth;
        assert_eq!(azimuth(&h), 315.0, "{what}");
        finger_tap(&mut h, pos2(r.right() - 4.0, center.y));
        assert_eq!(azimuth(&h), 90.0, "{what}");
        finger_tap(&mut h, pos2(center.x, r.top() + 4.0));
        assert_eq!(azimuth(&h), 0.0, "{what}");
        drag(
            &mut h,
            pos2(r.right() - 4.0, center.y),
            pos2(center.x, r.bottom() - 4.0),
            None,
        );
        assert_eq!(azimuth(&h), 180.0, "{what}");
        // A tap near a compass point snaps to it.
        let a = 47.0_f32.to_radians();
        finger_tap(&mut h, center + 60.0 * vec2(a.sin(), -a.cos()));
        assert_eq!(azimuth(&h), 45.0, "{what}");
    }
}

#[test]
fn the_hillshade_sliders_set_the_light_height_and_the_relief() {
    use raster::{HILLSHADE_ALTITUDE, HILLSHADE_RELIEF};
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let (mut h, height) = hillshade_page(size);
        // The light height is in whole degrees from 5° to 85°.
        set_number(&mut h, HILLSHADE_ALTITUDE, "0");
        assert_eq!(hillshade_of(&h, height).altitude, 5.0, "{what}");
        set_number(&mut h, HILLSHADE_ALTITUDE, "90");
        assert_eq!(hillshade_of(&h, height).altitude, 85.0, "{what}");
        set_number(&mut h, HILLSHADE_ALTITUDE, "30.4");
        assert_eq!(hillshade_of(&h, height).altitude, 30.0, "{what}");

        // The relief is in hundredths from 0.25 to 4, and a drag from the
        // left end stops at 1.
        set_number(&mut h, HILLSHADE_RELIEF, "0");
        assert_eq!(hillshade_of(&h, height).exaggeration, 0.25, "{what}");
        set_number(&mut h, HILLSHADE_RELIEF, "9");
        assert_eq!(hillshade_of(&h, height).exaggeration, 4.0, "{what}");
        set_number(&mut h, HILLSHADE_RELIEF, "1.234");
        assert_eq!(hillshade_of(&h, height).exaggeration, 1.23, "{what}");
    }
}

/// Closes the picker of a color: the card beside the dock with a second
/// tap on its row, which does not move, and a page with its back button.
fn close_picker(h: &mut Pad) {
    let page = h.state().pad.color_page.open.as_ref().expect("no picker");
    if page.beside {
        let row = page.name.clone();
        tap(h, &row);
        assert!(h.state().pad.color_page.open.is_none(), "{row}");
        return;
    }
    // A card is above its panel, so the back button of a card is the last.
    let back = (h.state().pad.controls.iter())
        .rfind(|c| c.name.starts_with("Back to "))
        .map(|c| c.name.clone())
        .expect("no back button");
    tap(h, &back);
}

#[test]
fn a_color_row_opens_the_picker_page_in_its_panel_and_back_keeps_the_scroll() {
    use raster::{HILLSHADE_COLOR, HILLSHADE_RELIEF};
    let (hue, shade) = ("Shade color hue", "Shade color shade");
    // A compact screen has a sheet.
    for size in [BOARDS[2], BOARDS[3]] {
        let what = format!("{size:?}");
        let (mut h, height) = hillshade_page(size);
        scroll_to(&mut h, HILLSHADE_COLOR);
        let row = control(&h, HILLSHADE_COLOR).unwrap();
        assert!(control(&h, hue).is_none(), "{what}");
        tap(&mut h, HILLSHADE_COLOR);
        // The page takes the place of the rows of the panel.
        assert!(control(&h, hue).is_some(), "{what}");
        assert!(control(&h, HILLSHADE_COLOR).is_none(), "{what}");
        assert!(control(&h, HILLSHADE_RELIEF).is_none(), "{what}");
        assert!(control(&h, "Back to Hillshade").is_some(), "{what}");
        check_controls(&h, &format!("{what}: the picker page"));
        let square = control(&h, shade).unwrap_or_else(|| panic!("{what}: no square"));
        finger_tap(&mut h, square.right_top() + vec2(-4.0, 4.0));
        let color = hillshade_of(&h, height).color;
        assert_ne!(color, [0, 0, 0], "{what}");

        close_picker(&mut h);
        assert!(control(&h, hue).is_none(), "{what}");
        assert_eq!(control(&h, HILLSHADE_COLOR), Some(row), "{what}");
        assert_eq!(hillshade_of(&h, height).color, color, "{what}");
        let [r, g, b] = color;
        assert_eq!(
            h.state().recent_colors.list().first(),
            Some(&[r, g, b, 255])
        );
    }
}

#[test]
fn a_color_row_opens_the_picker_beside_the_dock() {
    use raster::{HILLSHADE_COLOR, HILLSHADE_RELIEF};
    use vale_app::ui::pad::popover;
    let (hue, shade) = ("Shade color hue", "Shade color shade");
    for size in [BOARDS[0], BOARDS[1]] {
        let what = format!("{size:?}");
        let (mut h, height) = hillshade_page(size);
        scroll_to(&mut h, HILLSHADE_COLOR);
        let dock = panel(&h, Panel::Layers).unwrap();
        let row = control(&h, HILLSHADE_COLOR).unwrap();
        let relief = control(&h, HILLSHADE_RELIEF).unwrap();
        tap(&mut h, HILLSHADE_COLOR);
        assert!(h.state().pad.color_page.open.is_some(), "{what}");
        let card = popover::rect(&h.ctx).expect("a card");
        assert!(card.right() <= dock.left(), "{what}: {card:?} {dock:?}");
        // The card is centered on the row, or as near to it as the screen
        // allows.
        let mid = (card.center().y - row.center().y).abs() < 1.0;
        let bottom = card.bottom() > size.1 - BANDS.1 - 16.0;
        assert!(mid || bottom, "{what}: {card:?} {row:?}");
        assert!(
            card.top() < row.top() && row.bottom() < card.bottom(),
            "{what}"
        );
        assert!(control(&h, hue).is_some_and(|r| card.contains_rect(r)));
        // The panel does not change, and no back button shows.
        assert_eq!(control(&h, HILLSHADE_COLOR), Some(row), "{what}");
        assert_eq!(control(&h, HILLSHADE_RELIEF), Some(relief), "{what}");
        assert!(control(&h, "Back to Hillshade").is_none(), "{what}");
        check_controls(&h, &format!("{what}: the picker card"));

        let square = control(&h, shade).unwrap();
        finger_tap(&mut h, square.right_top() + vec2(-4.0, 4.0));
        let color = hillshade_of(&h, height).color;
        assert_ne!(color, [0, 0, 0], "{what}");
        assert!(control(&h, hue).is_some(), "{what}");

        // A tap on the canvas, outside the card and the row, closes it.
        let left = h.state().pad.rects.unwrap().column_right;
        assert!(card.left() > left + 20.0, "{what}: {card:?}");
        finger_tap(&mut h, pos2((left + card.left()) / 2.0, card.center().y));
        assert!(h.state().pad.color_page.open.is_none(), "{what}");
        assert!(control(&h, hue).is_none(), "{what}");
        assert_eq!(control(&h, HILLSHADE_COLOR), Some(row), "{what}");
        assert_eq!(hillshade_of(&h, height).color, color, "{what}");
        let [r, g, b] = color;
        let recent = h.state().recent_colors.list().first().copied();
        assert_eq!(recent, Some([r, g, b, 255]), "{what}");

        // A second tap on the row closes it too.
        tap(&mut h, HILLSHADE_COLOR);
        assert!(control(&h, hue).is_some(), "{what}");
        tap(&mut h, HILLSHADE_COLOR);
        assert!(control(&h, hue).is_none(), "{what}");
    }
}

#[test]
fn the_picker_opens_as_a_page_on_a_short_screen() {
    use raster::HILLSHADE_COLOR;
    let hue = "Shade color hue";
    // The inner screen of iPhone Duo in landscape and in portrait, and an
    // iPad mini in landscape.
    for (size, beside) in [
        (DUO_INNER[1].1, false),
        (DUO_INNER[0].1, false),
        ((1133.0, 744.0), true),
    ] {
        let what = format!("{size:?}");
        let (mut h, _) = hillshade_page(size);
        scroll_to(&mut h, HILLSHADE_COLOR);
        tap(&mut h, HILLSHADE_COLOR);
        let page = h.state().pad.color_page.open.as_ref().expect("no picker");
        assert_eq!(page.beside, beside, "{what}");
        assert!(control(&h, hue).is_some(), "{what}");
        let back = control(&h, "Back to Hillshade").is_some();
        assert_eq!(back, !beside, "{what}");
        assert_eq!(control(&h, HILLSHADE_COLOR).is_some(), beside, "{what}");
    }
}

/// A renderer of a gradient: the pixel at (x, y) is (x, y, 128) for x and y
/// below 256. It answers the screenshot of the eyedropper with no GPU.
struct Gradient;

impl egui_kittest::TestRenderer for Gradient {
    fn handle_delta(&mut self, delta: &mut egui::TexturesDelta) {
        delta.clear();
    }

    fn render(
        &mut self,
        ctx: &egui::Context,
        _: &egui::FullOutput,
    ) -> Result<image::RgbaImage, String> {
        let size = ctx.viewport_rect().size() * ctx.pixels_per_point();
        let pixel = |x: u32, y: u32| image::Rgba([x.min(255) as u8, y.min(255) as u8, 128, 255]);
        Ok(image::RgbaImage::from_fn(
            size.x as u32,
            size.y as u32,
            pixel,
        ))
    }
}

/// The hillshade page of `hillshade_page`, with the color picker of the
/// hillshade open, in a harness that renders a gradient.
/// A world with a painted height layer, whose screenshots are a gradient,
/// so that the eyedropper needs no GPU.
fn gradient_pad(size: (f32, f32)) -> Pad {
    let mut h = Harness::builder()
        .with_size(vec2(size.0, size.1))
        .with_pixels_per_point(1.0)
        .renderer(Gradient)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state());
    h.run_steps(3);
    h.state_mut().add_height();
    h.run_steps(2);
    h.state_mut()
        .globe
        .map
        .set(0, 0, 0, Elevation::default().level(100.0));
    h.run_steps(2);
    h
}

/// The Hillshade page of the height layer of `gradient_pad`.
fn gradient_hillshade_page(size: (f32, f32)) -> (Pad, RasterId) {
    let mut h = gradient_pad(size);
    let id = open_height(&mut h);
    scroll_to(&mut h, raster::HILLSHADE);
    tap(&mut h, raster::HILLSHADE);
    tap(&mut h, raster::HILLSHADE_ON);
    (h, id)
}

fn eyedropper_page() -> (Pad, RasterId) {
    let (mut h, id) = gradient_hillshade_page(BOARDS[0]);
    scroll_to(&mut h, raster::HILLSHADE_COLOR);
    tap(&mut h, raster::HILLSHADE_COLOR);
    scroll_to(&mut h, "Shade color hue");
    (h, id)
}

const SHADE_EYEDROPPER: &str = "Shade color eyedropper";

#[test]
fn the_eyedropper_picks_the_color_of_the_screen_under_the_finger() {
    let (mut h, id) = eyedropper_page();
    assert!(control(&h, eyedropper::CANCEL).is_none());
    tap(&mut h, SHADE_EYEDROPPER);
    assert!(control(&h, eyedropper::CANCEL).is_some());

    // The pixel at (x, y) of the gradient is (x, y, 128), up to 255.
    let gradient = |at: Pos2| [at.x.min(255.0) as u8, at.y.min(255.0) as u8, 128];
    let from = h.state().globe.rect.center();
    let at = pos2(200.0, 230.0);
    let view = h.state().globe.view;
    drag(&mut h, from, at, None);
    assert_eq!(hillshade_of(&h, id).color, gradient(at));
    assert_eq!(h.state().globe.view, view);
    assert!(control(&h, eyedropper::CANCEL).is_none());
    assert!(control(&h, "Shade color hue").is_some());
}

#[test]
fn a_touch_does_not_go_to_a_control_while_the_eyedropper_is_on() {
    let (mut h, id) = eyedropper_page();
    // A tap on the hex field opens its keypad.
    let field = control(&h, "Shade color hex").unwrap();
    tap(&mut h, SHADE_EYEDROPPER);
    finger_tap(&mut h, field.center());
    assert!(control(&h, "Shade color hue").is_some());
    assert!(control(&h, "Shade color hex 0").is_none());
    let at = field.center();
    let picked = [at.x.min(255.0) as u8, at.y.min(255.0) as u8, 128];
    assert_eq!(hillshade_of(&h, id).color, picked);
}

#[test]
#[ignore = "gpu"]
fn the_eyedropper_picks_a_pixel_of_the_globe() {
    let mut h = gpu_pad(BOARDS[0]);
    let id = open_height(&mut h);
    scroll_to(&mut h, raster::HILLSHADE);
    tap(&mut h, raster::HILLSHADE);
    tap(&mut h, raster::HILLSHADE_ON);
    scroll_to(&mut h, raster::HILLSHADE_COLOR);
    tap(&mut h, raster::HILLSHADE_COLOR);
    scroll_to(&mut h, "Shade color hue");
    settle(&mut h);
    let at = h.state().globe.rect.center() - vec2(60.0, 40.0);
    let pixel = h.render().unwrap().get_pixel(at.x as u32, at.y as u32).0;

    tap(&mut h, SHADE_EYEDROPPER);
    touch(&mut h, egui::TouchPhase::Start, at, None);
    h.run_steps(2);
    screenshot::save(&mut h, "pad-eyedropper");
    touch(&mut h, egui::TouchPhase::End, at, None);
    h.run_steps(3);
    assert_eq!(hillshade_of(&h, id).color, [pixel[0], pixel[1], pixel[2]]);
}

#[test]
fn cancel_ends_the_eyedropper_and_keeps_the_color() {
    let (mut h, id) = eyedropper_page();
    let color = hillshade_of(&h, id).color;
    tap(&mut h, SHADE_EYEDROPPER);
    tap(&mut h, eyedropper::CANCEL);
    assert!(control(&h, eyedropper::CANCEL).is_none());
    assert_eq!(hillshade_of(&h, id).color, color);
    // The next touch goes to the picker again.
    tap(&mut h, SHADE_EYEDROPPER);
    assert!(control(&h, eyedropper::CANCEL).is_some());
}

#[test]
fn the_panel_goes_away_while_the_eyedropper_is_on() {
    use raster::HILLSHADE_COLOR;
    use vale_app::ui::pad::popover;
    let hue = "Shade color hue";
    let gone = |h: &Pad, what: &str| {
        assert!(control(h, eyedropper::CANCEL).is_some(), "{what}");
        assert!(control(h, hue).is_none(), "{what}");
        assert!(control(h, HILLSHADE_COLOR).is_none(), "{what}");
        assert!(panel(h, Panel::Layers).is_none(), "{what}");
        assert!(h.state().pad.dock_ui.rect.is_none(), "{what}");
        assert!(popover::rect(&h.ctx).is_none(), "{what}");
        assert!(h.state().pad.color_page.open.is_some(), "{what}");
    };

    // A wide screen: the dock and the picker card beside it. A pick brings
    // them back.
    let (mut h, id) = eyedropper_page();
    let dock = h.state().pad.dock_ui.rect;
    let layers = panel(&h, Panel::Layers);
    let card = popover::rect(&h.ctx);
    let swatch = control(&h, hue);
    assert!(card.is_some() && swatch.is_some());
    tap(&mut h, SHADE_EYEDROPPER);
    gone(&h, "the card beside the dock");
    let at = layers.unwrap().center();
    finger_tap(&mut h, at);
    let picked = [at.x.min(255.0) as u8, at.y.min(255.0) as u8, 128];
    assert_eq!(hillshade_of(&h, id).color, picked);
    assert!(control(&h, eyedropper::CANCEL).is_none());
    assert_eq!(h.state().pad.dock_ui.rect, dock);
    assert_eq!(panel(&h, Panel::Layers), layers);
    assert_eq!(popover::rect(&h.ctx), card);
    assert_eq!(control(&h, hue), swatch);

    // A compact screen: the sheet with the page in place of the panel.
    // Cancel brings it back.
    let (mut h, id) = gradient_hillshade_page(BOARDS[3]);
    scroll_to(&mut h, HILLSHADE_COLOR);
    tap(&mut h, HILLSHADE_COLOR);
    let color = hillshade_of(&h, id).color;
    let layers = panel(&h, Panel::Layers);
    let swatch = control(&h, hue);
    assert!(layers.is_some() && swatch.is_some());
    tap(&mut h, SHADE_EYEDROPPER);
    gone(&h, "the sheet");
    tap(&mut h, eyedropper::CANCEL);
    assert!(control(&h, eyedropper::CANCEL).is_none());
    assert_eq!(hillshade_of(&h, id).color, color);
    assert_eq!(panel(&h, Panel::Layers), layers);
    assert_eq!(control(&h, hue), swatch);
    check_controls(&h, "the sheet after the eyedropper");

    // The card of a band with the picker page of its fill.
    use raster::FILL_COLOR;
    let mut h = gradient_pad(BOARDS[0]);
    open_height(&mut h);
    open_stops(&mut h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    show_stop(&mut h, sea);
    tap_handle(&mut h, sea);
    open_fill(&mut h);
    let fill_hue = format!("{FILL_COLOR} hue");
    let band = h.state().pad.style.card;
    let swatch = control(&h, &fill_hue);
    assert!(band.is_some() && swatch.is_some());
    tap(&mut h, &format!("{FILL_COLOR} eyedropper"));
    assert!(control(&h, eyedropper::CANCEL).is_some());
    assert!(h.state().pad.style.card.is_none());
    assert!(control(&h, &fill_hue).is_none());
    assert!(h.state().pad.dock_ui.rect.is_none());
    tap(&mut h, eyedropper::CANCEL);
    assert_eq!(h.state().pad.style.card, band);
    assert_eq!(control(&h, &fill_hue), swatch);
}

/// Scrolls the panel of a layer until a control is inside the card, with a
/// drag up on the margin at the left of the rows.
fn scroll_to(h: &mut Pad, name: &str) {
    // A sheet scrolls at its full height, so a later tap does not move it.
    sheet_up(h);
    for _ in 0..16 {
        let card = scroll_part(h, panel(h, Panel::Layers).unwrap());
        let inside = |rect: Rect| card.shrink2(vec2(0.0, 40.0)).contains_rect(rect);
        if control(h, name).is_some_and(|r| inside(r) || in_popover(h, r)) {
            return;
        }
        // A short sheet shows little of the panel, so each drag is short.
        let step = (card.height() / 2.0).min(200.0);
        let from = pos2(card.left() + 6.0, card.bottom() - 30.0);
        drag(h, from, from - vec2(0.0, step), None);
    }
}

/// True if `rect` is inside the open popover, for example the picker of a
/// color beside the dock, which does not scroll with the panel.
fn in_popover(h: &Pad, rect: Rect) -> bool {
    use vale_app::ui::pad::popover;
    popover::rect(&h.ctx).is_some_and(|card| card.contains_rect(rect))
}

/// The part of a panel that scrolls. On a phone, the rows of the tools are
/// the footer of the sheet, below the part that scrolls.
fn scroll_part(h: &Pad, card: Rect) -> Rect {
    match h.state().pad.rects.and_then(|r| r.footer) {
        Some(footer) if footer.top() < card.bottom() => {
            Rect::from_min_max(card.min, pos2(card.right(), footer.top()))
        }
        _ => card,
    }
}

/// A click of the mouse on the middle of a control.
fn click(h: &mut Pad, name: &str) {
    let rect = control(h, name).unwrap_or_else(|| panic!("no control `{name}`"));
    let pos = rect.center();
    h.event(egui::Event::PointerMoved(pos));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(2);
}

/// A tap of the pen on the middle of a control.
fn pen_tap(h: &mut Pad, name: &str) {
    let rect = control(h, name).unwrap_or_else(|| panic!("no control `{name}`"));
    let pos = rect.center();
    touch(h, egui::TouchPhase::Start, pos, Some(0.5));
    h.step();
    touch(h, egui::TouchPhase::End, pos, Some(0.5));
    h.run_steps(3);
}

/// The layout with the line tool in a new line layer. The rivers stay
/// visible.
fn line_pad(size: (f32, f32)) -> (Pad, vale_store::LayerId) {
    let mut h = pad(size);
    let lines = h.state_mut().doc.add_layer(vale_store::GeometryKind::Line);
    h.state_mut().select(Some(LayerRef::Vector(lines)));
    h.run_steps(2);
    quick_tap(&mut h, VECTOR);
    assert!(h.state().globe.lining());
    (h, lines)
}

/// Pulls an open sheet up to its full height.
fn raise_sheet(h: &mut Pad) {
    if let Some(sheet) = h.state().pad.rects.unwrap().sheet {
        let bar = pos2(sheet.center().x, sheet.top() + 26.0);
        drag(h, bar, pos2(bar.x, 0.0), None);
    }
}

/// Opens the Snap panel: with a long press on the Snap cell, or with its
/// tile in the Panels menu when the card has no Snap cell.
fn open_snap(h: &mut Pad) {
    if control(h, SNAP).is_some() {
        long_press(h, SNAP);
    } else {
        open_panel(h, panels_menu::SNAP_TILE);
    }
    assert!(h.state().pad.is_open(Panel::Snap));
}

#[test]
fn the_snap_controls_work_with_a_pen_a_finger_and_a_mouse() {
    for size in BOARDS {
        let what = format!("{size:?}");
        let (mut h, _) = line_pad(size);
        if matches!(h.state().pad.rects.unwrap().brush_card, BrushCard::Full(_)) {
            assert!(h.state().globe.snap.on, "{what}");
            quick_tap(&mut h, SNAP);
            assert!(!h.state().globe.snap.on, "{what}");
            quick_pen_tap(&mut h, SNAP);
            assert!(h.state().globe.snap.on, "{what}");
            click(&mut h, SNAP);
            assert!(!h.state().globe.snap.on, "{what}");
            quick_tap(&mut h, SNAP);
        }
        open_snap(&mut h);
        check_controls(&h, &format!("{what} with the snap controls"));
        screenshot::save(&mut h, &format!("pad-snap-{}", size.0));
        let on = |h: &Pad| h.state().globe.snap.on;
        assert!(on(&h), "{what}");
        tap(&mut h, SNAPPING);
        assert!(!on(&h), "{what}: after a finger");
        pen_tap(&mut h, SNAPPING);
        assert!(on(&h), "{what}: after a pen");
        click(&mut h, SNAPPING);
        assert!(!on(&h), "{what}: after a mouse");
        tap(&mut h, SNAPPING);
        slide_to_end(&mut h, SNAP_DISTANCE, false);
        assert_eq!(h.state().globe.snap.distance, 4.0, "{what}");
        slide_to_end(&mut h, SNAP_DISTANCE, true);
        assert_eq!(h.state().globe.snap.distance, 32.0, "{what}");
    }
}

#[test]
fn a_long_press_on_snap_opens_the_snap_panel() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let check = |h: &mut Pad, what: &str| {
        h.state_mut().pad.close(Panel::Snap);
        h.run_steps(2);
        let on = h.state().globe.snap.on;
        long_press(h, SNAP);
        assert!(h.state().pad.is_open(Panel::Snap), "{what}");
        assert_eq!(
            h.state().globe.snap.on,
            on,
            "{what}: the hold changed Snapping"
        );
        assert!(h.state().pad.flyouts.tip.is_none(), "{what}");
        // A tap still changes Snapping.
        quick_tap(h, SNAP);
        assert_eq!(h.state().globe.snap.on, !on, "{what}: a tap");
        quick_tap(h, SNAP);
        assert!(h.state().pad.is_open(Panel::Snap), "{what}");
    };
    select_layer(&mut h, picks.line.layer);
    quick_tap(&mut h, VECTOR);
    assert!(h.state().globe.lining());
    check(&mut h, "the line tool");
    select_layer(&mut h, picks.polygon.layer);
    assert!(h.state().globe.filling());
    check(&mut h, "the polygon tool");
    select_layer(&mut h, picks.point.layer);
    quick_tap(&mut h, VECTOR);
    assert!(h.state().globe.placing());
    check(&mut h, "the point tool");
    select_layer(&mut h, picks.polygon.layer);
    choose_split(&mut h);
    check(&mut h, "Split");
    choose_vertex(&mut h);
    check(&mut h, "Vertex");
    scroll_strip_to(&mut h, MEASURE);
    quick_tap(&mut h, MEASURE);
    assert!(h.state().globe.measuring());
    check(&mut h, "Measure");
}

/// The snap targets of the layer `layer` in the layer `target`.
fn snap_types(h: &Pad, layer: vale_store::LayerId, target: vale_store::LayerId) -> [bool; 3] {
    let targets = h.state().doc.project.snap_targets(layer);
    let types = targets
        .iter()
        .find(|(id, _)| *id == target)
        .map(|(_, t)| *t);
    types.map_or([false; 3], |t| [t.vertices, t.edges, t.stops])
}

#[test]
fn the_snap_panel_lists_its_rows_in_the_drawn_order() {
    use vale_app::ui::pad::{SNAP_POINTS, SNAP_VERTICES, snap_target_name};
    let size = BOARDS[0];
    let (mut h, lines) = line_pad(size);
    let world = h.state().doc.project.world_collection();
    let rivers = vector(&h, "Rivers");
    let places = vector(&h, "Places");
    let ids: Vec<_> = (h.state().doc.project.layers().iter())
        .map(|l| l.id)
        .collect();
    for id in ids {
        let shown = [lines, rivers, places].contains(&id);
        h.state_mut().doc.project.set_layer_visible(id, shown);
    }
    // Rivers goes into a collection on top of World, below Places there.
    let x = h.state_mut().add_collection_with("Top", places).unwrap();
    assert!(h.state_mut().set_in_collection(x, rivers, true));
    assert!(h.state_mut().move_in_collection(x, rivers, 0));
    // Places goes below Rivers in World, so the records disagree.
    assert!(h.state_mut().move_in_collection(world, places, 0));
    h.state_mut().pad.close(Panel::Layers);
    h.state_mut().pad.layer = None;
    h.state_mut().select(Some(LayerRef::Vector(lines)));
    h.run_steps(2);
    if !h.state().globe.lining() {
        quick_tap(&mut h, VECTOR);
    }
    open_snap(&mut h);
    raise_sheet(&mut h);
    let name = |h: &Pad, id| h.state().doc.project.layer(id).unwrap().name.clone();
    let top = |h: &Pad, id| {
        let label = match id == places {
            true => SNAP_POINTS,
            false => SNAP_VERTICES,
        };
        let row = snap_target_name(label, &name(h, id));
        control(h, &row).map(|r| r.top())
    };
    let (active, below, above) = (top(&h, lines), top(&h, rivers), top(&h, places));
    assert!(
        active < below && below < above,
        "{active:?} {below:?} {above:?}"
    );

    // A layer only in a collection that is not checked has no row.
    assert!(h.state_mut().set_in_collection(world, places, false));
    assert!(h.state_mut().check_collection(x, false));
    h.run_steps(2);
    assert!(top(&h, places).is_none());
    assert!(top(&h, rivers).is_some());
}

#[test]
fn the_snap_panel_lists_the_active_layer_first_then_the_visible_layers_with_their_toggles() {
    use vale_app::ui::pad::{SNAP_EDGES, SNAP_STOPS, SNAP_VERTICES, snap_target_name};
    let dir = tempfile::tempdir().unwrap();
    let picture = images::half_red(64, 32);
    let png = images::write_png(&dir.path().join("plates.png"), &picture);
    for size in BOARDS {
        let what = format!("{size:?}");
        let (mut h, lines) = line_pad(size);
        show_as(h.state_mut(), RasterDisplay::Bands);
        let rivers = vector(&h, "Rivers");
        let height = h.state().doc.project.rasters()[0].id;
        let height = h.state().doc.project.raster_layer(height).unwrap().id;
        // The other layers are hidden, and an image layer has no rows.
        let ids: Vec<_> = h
            .state()
            .doc
            .project
            .layers()
            .iter()
            .map(|l| l.id)
            .collect();
        for id in ids {
            let shown = [lines, rivers, height].contains(&id);
            h.state_mut().doc.project.set_layer_visible(id, shown);
        }
        h.state_mut()
            .run_action(Action::ImportImageLayer(png.clone()));
        h.run_steps(2);
        h.state_mut().pad.close(Panel::Layers);
        h.state_mut().pad.layer = None;
        h.state_mut().select(Some(LayerRef::Vector(lines)));
        h.run_steps(2);
        if !h.state().globe.lining() {
            quick_tap(&mut h, VECTOR);
        }
        open_snap(&mut h);
        raise_sheet(&mut h);
        check_controls(&h, &format!("{what} with the Snap panel"));
        screenshot::save(&mut h, &format!("pad-snap-panel-{}", size.0));
        let project = &h.state().doc.project;
        let name = |id| project.layer(id).unwrap().name.clone();
        let image = project.layers().iter().find(|l| l.image().is_some());
        let image = image.unwrap().name.clone();
        // The active layer is first, then the other visible layers in the
        // order of the layer list. Each row has the toggles of its layer.
        let mut layers: Vec<_> = (project.layers().iter())
            .filter(|l| l.visible && l.image().is_none())
            .collect();
        let at = layers.iter().position(|l| l.id == lines).unwrap();
        let active = layers.remove(at);
        layers.insert(0, active);
        let rows: Vec<Vec<String>> = (layers.iter())
            .map(|layer| {
                let toggles: &[&str] = match layer.raster() {
                    Some(_) => &[SNAP_STOPS],
                    None => &[SNAP_VERTICES, SNAP_EDGES],
                };
                (toggles.iter())
                    .map(|label| snap_target_name(label, &layer.name))
                    .collect()
            })
            .collect();
        assert_eq!(rows.len(), 3, "{what}");
        for label in [SNAP_VERTICES, SNAP_STOPS] {
            assert!(
                control(&h, &snap_target_name(label, &image)).is_none(),
                "{what}"
            );
        }
        let rect = |row: &String| control(&h, row).unwrap_or_else(|| panic!("{what}: {row}"));
        let tops: Vec<f32> = (rows.iter())
            .map(|row| {
                let rects: Vec<Rect> = row.iter().map(rect).collect();
                // The toggles of a layer are on one line, from the left.
                assert!(rects.windows(2).all(|r| r[0].top() == r[1].top()), "{what}");
                assert!(
                    rects.windows(2).all(|r| r[0].right() < r[1].left()),
                    "{what}"
                );
                rects[0].top()
            })
            .collect();
        assert!(tops.windows(2).all(|t| t[0] < t[1]), "{what}: {rows:?}");
        // A layer snaps to itself, and a switch changes a target of the
        // active layer.
        assert_eq!(snap_types(&h, lines, lines), [true, true, false], "{what}");
        assert_eq!(snap_types(&h, lines, rivers), [false; 3], "{what}");
        let vertices = snap_target_name(SNAP_VERTICES, &name(rivers));
        let edges = snap_target_name(SNAP_EDGES, &name(rivers));
        let stops = snap_target_name(SNAP_STOPS, &name(height));
        assert_eq!(toggled(&h, &vertices), Some(false), "{what}");
        tap(&mut h, &vertices);
        assert_eq!(
            snap_types(&h, lines, rivers),
            [true, false, false],
            "{what}"
        );
        pen_tap(&mut h, &edges);
        assert_eq!(snap_types(&h, lines, rivers), [true, true, false], "{what}");
        click(&mut h, &vertices);
        assert_eq!(
            snap_types(&h, lines, rivers),
            [false, true, false],
            "{what}"
        );
        tap(&mut h, &stops);
        assert_eq!(
            snap_types(&h, lines, height),
            [false, false, true],
            "{what}"
        );
        assert!(
            h.state().globe.snap.targets.edges.contains(&rivers),
            "{what}"
        );
        // Another layer has its own targets.
        h.state_mut().select(Some(LayerRef::Vector(rivers)));
        h.run_steps(2);
        assert_eq!(toggled(&h, &edges), Some(true), "{what}");
        assert_eq!(snap_types(&h, rivers, lines), [false; 3], "{what}");
        // The switch of a raster layer that does not show bands is off.
        let other = RasterDisplay::ALL
            .into_iter()
            .find(|d| *d != RasterDisplay::Bands);
        show_as(h.state_mut(), other.unwrap());
        h.run_steps(2);
        assert!(control(&h, &stops).is_none(), "{what}");
        assert!(disabled(&h, &stops), "{what}");
    }
}

#[test]
fn the_snap_panel_has_a_color_stops_toggle_for_each_visible_raster_layer() {
    use vale_app::ui::pad::{SNAP_STOPS, snap_target_name};
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let rain = vale_app::ui::RasterSpec {
            name: "Rain".to_string(),
            unit: "mm".to_string(),
            min: 0.0,
            max: 4000.0,
            face_size: 256,
        };
        h.state_mut().add_raster(rain).unwrap();
        show_as(h.state_mut(), RasterDisplay::Bands);
        let lines = h.state_mut().doc.add_layer(vale_store::GeometryKind::Line);
        // The vector layers of the sample are hidden, so the rows fit.
        let ids: Vec<_> = h
            .state()
            .doc
            .project
            .layers()
            .iter()
            .map(|l| l.id)
            .collect();
        for id in ids {
            let layer = h.state().doc.project.layer(id).unwrap();
            let shown = id == lines || layer.raster().is_some();
            h.state_mut().doc.project.set_layer_visible(id, shown);
        }
        h.state_mut().select(Some(LayerRef::Vector(lines)));
        h.run_steps(2);
        quick_tap(&mut h, VECTOR);
        assert!(h.state().globe.lining(), "{what}");
        open_snap(&mut h);
        let layers = h.state().doc.project.layers();
        let rasters: Vec<_> = (layers.iter())
            .filter(|l| l.raster().is_some())
            .map(|l| (l.id, snap_target_name(SNAP_STOPS, &l.name)))
            .collect();
        assert_eq!(rasters.len(), 2, "{what}");
        for (id, name) in rasters {
            let on = |h: &Pad| snap_types(h, lines, id)[2];
            assert!(!on(&h), "{what}: {name}");
            tap(&mut h, &name);
            assert!(on(&h), "{what}: {name} after a finger");
            pen_tap(&mut h, &name);
            assert!(!on(&h), "{what}: {name} after a pen");
            click(&mut h, &name);
            assert!(on(&h), "{what}: {name} after a mouse");
        }
        check_controls(&h, &format!("{what} with the toggles of the stops"));
        screenshot::save(&mut h, &format!("pad-snap-stops-{}", size.0));
    }
}

#[test]
fn a_point_layer_has_a_points_snap_toggle_and_a_dim_one_for_a_raster_with_no_stops() {
    use vale_app::ui::pad::{SNAP_EDGES, SNAP_POINTS, SNAP_STOPS, SNAP_VERTICES, snap_target_name};
    for size in BOARDS {
        let what = format!("{size:?}");
        let (mut h, lines) = line_pad(size);
        let places = vector(&h, "Places");
        // A long name does not move the toggle.
        let long = "Places of the northern kingdoms and the far isles";
        h.state_mut().doc.rename_layer(places, long);
        let height = h.state().doc.project.rasters()[0].id;
        let height = h.state().doc.project.raster_layer(height).unwrap().id;
        let other = RasterDisplay::ALL
            .into_iter()
            .find(|d| *d != RasterDisplay::Bands);
        show_as(h.state_mut(), other.unwrap());
        let ids: Vec<_> = (h.state().doc.project.layers().iter())
            .map(|l| l.id)
            .collect();
        for id in ids {
            let shown = [lines, places, height].contains(&id);
            h.state_mut().doc.project.set_layer_visible(id, shown);
        }
        h.run_steps(2);
        open_snap(&mut h);
        sheet_up(&mut h);
        let project = &h.state().doc.project;
        let name = |id| project.layer(id).unwrap().name.clone();
        let (places, height_name) = (name(places), name(height));
        let points = snap_target_name(SNAP_POINTS, &places);
        for label in [SNAP_VERTICES, SNAP_EDGES] {
            let toggle = snap_target_name(label, &places);
            assert!(h.query_by_label(&toggle).is_none(), "{what}: {toggle}");
        }
        let right = h.state().pad.panels.iter().find(|(p, _)| *p == Panel::Snap);
        let right = right.unwrap().1.right();
        assert!(control(&h, &points).unwrap().right() < right, "{what}");
        // The Points toggle sets the vertices of the target.
        let id = vector(&h, long);
        tap(&mut h, &points);
        assert_eq!(snap_types(&h, lines, id), [true, false, false], "{what}");
        pen_tap(&mut h, &points);
        assert_eq!(snap_types(&h, lines, id), [false; 3], "{what}");
        click(&mut h, &points);
        assert_eq!(snap_types(&h, lines, id), [true, false, false], "{what}");
        // A raster that does not show its color stops has a dim toggle.
        let stops = snap_target_name(SNAP_STOPS, &height_name);
        assert!(control(&h, &stops).is_none(), "{what}");
        assert!(disabled(&h, &stops), "{what}");
        check_controls(&h, &format!("{what} with a point layer"));
        screenshot::save(&mut h, &format!("pad-snap-points-{}", size.0));
    }
}

#[test]
fn the_snap_panel_shows_a_hint_with_no_active_layer_or_an_image_layer() {
    use vale_app::ui::pad::{NO_SNAP_LAYER, SNAP_VERTICES, snap_target_name};
    let dir = tempfile::tempdir().unwrap();
    let picture = images::half_red(64, 32);
    let png = images::write_png(&dir.path().join("plates.png"), &picture);
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    let name = h.state().doc.project.layer(rivers).unwrap().name.clone();
    let row = snap_target_name(SNAP_VERTICES, &name);
    h.state_mut().select(None);
    h.run_steps(2);
    open_panel(&mut h, panels_menu::SNAP_TILE);
    assert!(h.state().pad.is_open(Panel::Snap));
    assert!(h.query_by_label(NO_SNAP_LAYER).is_some());
    assert!(control(&h, &row).is_none());
    for name in [SNAPPING, SNAP_DISTANCE] {
        assert!(control(&h, name).is_some(), "{name}");
    }
    h.state_mut().select(Some(LayerRef::Vector(rivers)));
    h.run_steps(2);
    assert!(h.query_by_label(NO_SNAP_LAYER).is_none());
    assert!(control(&h, &row).is_some());
    h.state_mut().run_action(Action::ImportImageLayer(png));
    h.run_steps(2);
    let image = h.state().doc.project.images()[0].id;
    h.state_mut().select(Some(LayerRef::Image(image)));
    h.state_mut().pad.open(Panel::Snap);
    h.run_steps(2);
    assert!(h.state().pad.shows(Panel::Snap));
    assert!(h.query_by_label(NO_SNAP_LAYER).is_some());
    assert!(control(&h, &row).is_none());
}

/// A pen stroke through screen points, with a sample each 3 points.
fn pen_path(h: &mut Pad, points: &[Pos2]) {
    touch(h, egui::TouchPhase::Start, points[0], Some(0.5));
    h.step();
    for pair in points.windows(2) {
        let n = (pair[0].distance(pair[1]) / 3.0).ceil().max(1.0) as usize;
        for i in 1..=n {
            let pos = pair[0].lerp(pair[1], i as f32 / n as f32);
            touch(h, egui::TouchPhase::Move, pos, Some(0.5));
            h.step();
        }
    }
    touch(
        h,
        egui::TouchPhase::End,
        points[points.len() - 1],
        Some(0.5),
    );
    h.run_steps(3);
}

/// Draws along the longest river, a few points to one side. Returns the
/// river vertices that the stroke goes along, and the new line.
fn stroke_along_a_river(snap: bool) -> (Vec<[f64; 2]>, Vec<[f64; 2]>) {
    let (mut h, lines) = line_pad(BOARDS[0]);
    h.state_mut().globe.snap.on = snap;
    let rivers = vector(&h, "Rivers");
    let types = vale_store::SnapTypes {
        vertices: true,
        edges: true,
        stops: false,
    };
    h.state_mut().set_snap_target(lines, rivers, types);
    let longest = line_features(&h, rivers)
        .into_iter()
        .filter_map(|f| match f.geometry {
            vale_store::Geometry::Lines(parts) => parts.into_iter().next(),
            _ => None,
        })
        .max_by_key(|part| part.len())
        .unwrap();
    let mid = longest.len() / 2;
    let way = longest[mid - 3..=mid + 3].to_vec();
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(way[3][0], way[3][1]);
    let dir = |p: [f64; 2]| vale_app::globe::math::lonlat_to_dir(p[0], p[1]);
    let span = |g: &vale_app::globe::Globe| {
        let a = g.view.project(g.rect, dir(way[0])).unwrap();
        let b = g.view.project(g.rect, dir(way[6])).unwrap();
        a.distance(b)
    };
    globe.view.zoom = (300.0 / f64::from(span(globe))).min(40.0);
    h.run_steps(2);
    let globe = &h.state().globe;
    let points: Vec<Pos2> = way
        .iter()
        .map(|&p| globe.view.project(globe.rect, dir(p)).unwrap() + vec2(0.0, 3.0))
        .collect();
    let before = line_features(&h, lines).len();
    pen_path(&mut h, &points);
    let after = line_features(&h, lines);
    assert_eq!(after.len(), before + 1);
    let vale_store::Geometry::Lines(parts) = &after[before].geometry else {
        panic!("not a line");
    };
    (way, parts.concat())
}

#[test]
fn a_pen_stroke_along_a_river_traces_it() {
    let (way, line) = stroke_along_a_river(true);
    for p in &way[1..way.len() - 1] {
        assert!(line.contains(p), "{p:?} is not in {line:?}");
    }
}

#[test]
fn with_snapping_off_a_stroke_along_a_river_does_not_trace_it() {
    let (way, line) = stroke_along_a_river(false);
    for p in &way {
        assert!(!line.contains(p), "{p:?} is in the line");
    }
}

/// A tap of the pen on the canvas.
fn pen_tap_at(h: &mut Pad, pos: Pos2) {
    touch(h, egui::TouchPhase::Start, pos, Some(0.5));
    h.step();
    touch(h, egui::TouchPhase::End, pos, Some(0.5));
    h.run_steps(3);
}

/// Adds a point layer and a saved project, and selects the point tool with
/// no snapping.
fn new_point_layer(h: &mut Pad) -> vale_store::LayerId {
    let id = h.state_mut().doc.add_layer(vale_store::GeometryKind::Point);
    h.state_mut().select(Some(LayerRef::Vector(id)));
    h.step();
    let now = std::time::Instant::now();
    h.state_mut().save_tick(false, now);
    h.state_mut()
        .save_tick(false, now + std::time::Duration::from_secs(5));
    quick_tap(h, VECTOR);
    h.state_mut().globe.snap.on = false;
    id
}

/// The names of the fields of the inspector.
fn form_fields(h: &Pad) -> Vec<String> {
    let form = h.state().selection_form.as_ref().expect("no form");
    form.fields.iter().map(|f| f.name.clone()).collect()
}

/// Types a text and runs the frames of the edit.
fn type_in_focus(h: &mut Pad, text: &str) {
    h.event(egui::Event::Text(text.into()));
    h.run_steps(2);
}

/// Presses Return and runs the frames of the edit.
fn press_return(h: &mut Pad) {
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
}

#[test]
fn with_the_inspector_open_a_new_point_is_the_selection_with_no_keyboard() {
    let mut h = pad(BOARDS[0]);
    let draw = draw_cell(&h);
    let places = vector(&h, "Places");
    h.state_mut().select(Some(LayerRef::Vector(places)));
    h.run_steps(2);
    assert_eq!(control(&h, VECTOR), Some(draw));
    assert_eq!(h.state().pad.vector_face, Some(vale_app::ui::pad::POINT));
    quick_tap(&mut h, VECTOR);
    assert_eq!(h.state().globe.tool, Tool::Point);
    open_panel(&mut h, select::ATTRIBUTES);
    let before = line_features(&h, places);
    let center = h.state().globe.rect.center();
    // A finger turns the globe and places no point.
    drag(&mut h, center, center + vec2(60.0, 0.0), None);
    assert_eq!(line_features(&h, places), before);
    assert!(h.state().new_feature.is_none());

    pen_tap_at(&mut h, center);
    let after = line_features(&h, places);
    assert_eq!(after.len(), before.len() + 1);
    let new = after.last().unwrap().uuid();
    assert_eq!(
        selection(&h),
        [FeatureRef {
            layer: places,
            uuid: new
        }]
    );
    let fields = h.state().doc.project.layer(places).unwrap().field_names();
    assert!(!fields.is_empty());
    assert_eq!(form_fields(&h), fields);
    assert_eq!(
        h.state().selection_form.as_ref().unwrap().features[0].uuid,
        new
    );
    // No card opens over the canvas. The inspector is the only panel.
    let panels: Vec<Panel> = h.state().pad.panels.iter().map(|(p, _)| *p).collect();
    assert_eq!(panels, [Panel::Attributes]);
    // The inspector does not ask for a value.
    assert!(no_keyboard(&h));
    tap(&mut h, &fields[0]);
    type_in_focus(&mut h, "Avalon");
    let form = h.state().selection_form.as_ref().unwrap();
    assert!(form.fields[0].text.ends_with("Avalon"));
    // Another tool ends the edit.
    quick_tap(&mut h, "Pan");
    assert!(h.state().new_feature.is_none());
    let feature = line_features(&h, places).pop().unwrap();
    let value = feature.attributes[&fields[0]].label().unwrap_or_default();
    assert!(value.ends_with("Avalon"));
}

#[test]
fn a_new_point_layer_has_a_name_field_and_return_ends_the_edit() {
    let mut h = pad(BOARDS[0]);
    let id = new_point_layer(&mut h);
    let layer = h.state().doc.project.layer(id).unwrap();
    assert_eq!(layer.field_names(), ["name"]);
    assert_eq!(layer.fields[0].kind, vale_store::FieldType::Text);
    // The layer labels its points with the name.
    let entry = h.state().doc.frame.entries.iter().find(|e| e.layer == id);
    let label = &entry.unwrap().style.label;
    assert_eq!(label.text, "name");
    assert!(label.enabled);
    open_panel(&mut h, select::ATTRIBUTES);
    let center = h.state().globe.rect.center();
    pen_tap_at(&mut h, center);
    assert_eq!(form_fields(&h), ["name"]);
    tap(&mut h, "name");
    type_in_focus(&mut h, "Avalon");
    press_return(&mut h);
    assert!(h.state().new_feature.is_none());
    assert!(no_keyboard(&h));
    let layer = h.state().doc.project.layer(id).unwrap();
    let name = &layer.features[0].attributes["name"];
    assert_eq!(*name, vale_store::Value::Text("Avalon".into()));
    assert_eq!(selection(&h).len(), 1);
}

#[test]
fn with_the_inspector_closed_a_new_feature_gets_the_defaults_and_nothing_opens() {
    use vale_store::Value;
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    let id = new_point_layer(&mut h);
    let town = Value::Text("Town".into());
    assert!(
        h.state_mut()
            .doc
            .project
            .set_field_default(id, "name", town.clone())
    );
    for _ in 0..3 {
        step_and_save(&mut h, false);
    }
    let saved = saves(&h);
    let center = h.state().globe.rect.center();
    pen_tap_at(&mut h, center);
    assert!(h.state().new_feature.is_none());
    assert!(h.state().pad.panels.is_empty());
    assert!(no_keyboard(&h));
    assert_eq!(line_features(&h, id)[0].attributes["name"], town);
    assert_eq!(saves(&h), saved + 1);

    // A new line also gets the default values.
    let rivers = vector(&h, "Rivers");
    select_layer(&mut h, rivers);
    quick_tap(&mut h, VECTOR);
    let field = vale_store::Field {
        name: "kind".into(),
        kind: vale_store::FieldType::Text,
        default: Value::Text("River".into()),
    };
    assert!(h.state_mut().doc.project.add_field(rivers, field));
    let before = line_features(&h, rivers).len();
    line_stroke(
        &mut h,
        center + vec2(-150.0, 40.0),
        center + vec2(150.0, -40.0),
    );
    let lines = line_features(&h, rivers);
    assert_eq!(lines.len(), before + 1);
    let kind = &lines.last().unwrap().attributes["kind"];
    assert_eq!(*kind, Value::Text("River".into()));
    assert!(h.state().new_feature.is_none());
    assert!(h.state().pad.panels.is_empty());
    assert!(no_keyboard(&h));
}

#[test]
fn a_point_layer_with_no_fields_places_a_point_in_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    let id = new_point_layer(&mut h);
    h.state_mut().doc.project.remove_field(id, "name");
    open_panel(&mut h, select::ATTRIBUTES);
    for _ in 0..3 {
        step_and_save(&mut h, false);
    }
    let saved = saves(&h);
    let center = h.state().globe.rect.center();
    pen_tap_at(&mut h, center);
    assert!(h.state().new_feature.is_none());
    assert!(h.query_by_label(select::NO_FIELDS).is_some());
    assert_eq!(line_features(&h, id).len(), 1);
    assert!(line_features(&h, id)[0].attributes.is_empty());
    assert_eq!(saves(&h), saved + 1);
    tap(&mut h, "Undo");
    assert!(line_features(&h, id).is_empty());
}

#[test]
fn the_inspector_shows_each_field_of_a_new_point_with_its_default() {
    use vale_store::{Field, FieldType, Value};
    let mut h = pad(BOARDS[0]);
    let id = new_point_layer(&mut h);
    let fields = [
        ("town", FieldType::Text, Value::Text("Hamlet".into())),
        ("people", FieldType::Integer, Value::Number(7.0)),
        ("height", FieldType::Real, Value::Number(2.5)),
        ("port", FieldType::Bool, Value::Bool(false)),
    ];
    let project = &mut h.state_mut().doc.project;
    project.remove_field(id, "name");
    for (name, kind, default) in fields.clone() {
        let field = Field {
            name: name.into(),
            kind,
            default,
        };
        assert!(project.add_field(id, field));
    }
    open_panel(&mut h, select::ATTRIBUTES);
    let center = h.state().globe.rect.center();
    pen_tap_at(&mut h, center);
    assert_eq!(form_fields(&h), ["town", "people", "height", "port"]);
    let form = h.state().selection_form.as_ref().unwrap();
    let texts: Vec<&str> = form.fields.iter().map(|f| f.text.as_str()).collect();
    assert_eq!(texts, ["Hamlet", "7", "2.5", "false"]);
    tap(&mut h, "town");
    // Return goes from field to field. The whole number and the true or
    // false field get new values.
    let typed = [None, Some((1, "12")), None, Some((5, "true"))];
    for edit in typed {
        assert!(h.state().new_feature.is_some());
        if let Some((old, new)) = edit {
            for _ in 0..old {
                h.key_press(egui::Key::Backspace);
            }
            type_in_focus(&mut h, new);
        }
        press_return(&mut h);
    }
    assert!(h.state().new_feature.is_none());
    let attributes = &line_features(&h, id)[0].attributes;
    assert_eq!(attributes["town"], Value::Text("Hamlet".into()));
    assert_eq!(attributes["people"], Value::Number(12.0));
    assert_eq!(attributes["height"], Value::Number(2.5));
    assert_eq!(attributes["port"], Value::Bool(true));
}

#[test]
fn a_text_that_is_not_a_value_of_the_field_type_does_not_go_in_the_new_point() {
    use vale_store::{Field, FieldType, Value};
    let mut h = pad(BOARDS[0]);
    let id = new_point_layer(&mut h);
    let field = Field::new("people", FieldType::Integer);
    assert!(h.state_mut().doc.project.add_field(id, field));
    open_panel(&mut h, select::ATTRIBUTES);
    let center = h.state().globe.rect.center();
    pen_tap_at(&mut h, center);
    assert_eq!(form_fields(&h), ["name", "people"]);
    tap(&mut h, "people");
    type_in_focus(&mut h, "many");
    press_return(&mut h);
    assert!(h.state().new_feature.is_none());
    let attributes = &line_features(&h, id)[0].attributes;
    assert_eq!(attributes["name"], Value::Null);
    assert_eq!(attributes["people"], Value::Null);
}

#[test]
fn a_name_does_not_give_the_focus_to_the_next_new_point() {
    let mut h = pad(BOARDS[0]);
    let id = new_point_layer(&mut h);
    open_panel(&mut h, select::ATTRIBUTES);
    assert!(!h.state().tools.focus_new);
    let center = h.state().globe.rect.center();
    pen_tap_at(&mut h, center);
    tap(&mut h, "name");
    type_in_focus(&mut h, "Avalon");
    pen_tap_at(&mut h, center + vec2(40.0, 0.0));
    assert_eq!(line_features(&h, id).len(), 2);
    assert!(no_keyboard(&h));
    press_return(&mut h);
    let name = &line_features(&h, id)[0].attributes["name"];
    assert_eq!(*name, vale_store::Value::Text("Avalon".into()));
}

#[test]
fn with_focus_new_features_ten_points_take_ten_taps_and_ten_names_in_ten_undo_steps() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    let id = new_point_layer(&mut h);
    open_panel(&mut h, select::ATTRIBUTES);
    // The toggle is in the title row of the inspector.
    let toggle = control(&h, select::FOCUS_NEW).expect("no toggle");
    let inspector = panel(&h, Panel::Attributes).unwrap();
    assert!(inspector.contains_rect(toggle));
    tap(&mut h, select::FOCUS_NEW);
    assert!(h.state().tools.focus_new);
    for _ in 0..3 {
        step_and_save(&mut h, false);
    }
    let saved = saves(&h);
    let center = h.state().globe.rect.center();
    for i in 0..10 {
        // The pen tap is the only touch: the name field has the focus.
        pen_tap_at(&mut h, center + vec2(30.0 * i as f32 - 135.0, 0.0));
        assert!(!no_keyboard(&h), "{i}");
        type_in_focus(&mut h, &format!("City {i}"));
        // Return ends the edit, and so does the tap of the next point.
        if i % 2 == 0 || i == 9 {
            press_return(&mut h);
        }
        for _ in 0..3 {
            step_and_save(&mut h, false);
        }
    }
    assert!(h.state().new_feature.is_none());
    let names: Vec<_> = line_features(&h, id)
        .iter()
        .map(|f| f.attributes["name"].clone())
        .collect();
    let want: Vec<_> = (0..10)
        .map(|i| vale_store::Value::Text(format!("City {i}")))
        .collect();
    assert_eq!(names, want);
    assert_eq!(saves(&h), saved + 10);
    // The point and its name are one undo step.
    tap(&mut h, "Undo");
    let features = line_features(&h, id);
    assert_eq!(features.len(), 9);
    let last = &features[8].attributes["name"];
    assert_eq!(*last, vale_store::Value::Text("City 8".into()));
    // A second tap turns the toggle off.
    tap(&mut h, select::FOCUS_NEW);
    assert!(!h.state().tools.focus_new);
    pen_tap_at(&mut h, center + vec2(0.0, 60.0));
    assert!(no_keyboard(&h));
}

#[test]
fn with_focus_new_features_a_new_point_takes_the_focus_in_the_field_edited_last() {
    use vale_store::{Field, FieldType, Value};
    let mut h = pad(BOARDS[0]);
    let id = new_point_layer(&mut h);
    let field = Field::new("people", FieldType::Integer);
    assert!(h.state_mut().doc.project.add_field(id, field));
    open_panel(&mut h, select::ATTRIBUTES);
    tap(&mut h, select::FOCUS_NEW);
    let center = h.state().globe.rect.center();
    // The first new point takes the focus in the first field.
    pen_tap_at(&mut h, center);
    type_in_focus(&mut h, "Avalon");
    press_return(&mut h);
    type_in_focus(&mut h, "12");
    press_return(&mut h);
    // The next takes it in the field that was edited last.
    pen_tap_at(&mut h, center + vec2(40.0, 0.0));
    type_in_focus(&mut h, "30");
    press_return(&mut h);
    let features = line_features(&h, id);
    assert_eq!(features[0].attributes["name"], Value::Text("Avalon".into()));
    assert_eq!(features[0].attributes["people"], Value::Number(12.0));
    assert_eq!(features[1].attributes["name"], Value::Null);
    assert_eq!(features[1].attributes["people"], Value::Number(30.0));
}

#[test]
fn a_new_line_takes_its_name_in_the_inspector_in_one_undo_step() {
    use vale_store::Value;
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    let rivers = vector(&h, "Rivers");
    select_layer(&mut h, rivers);
    quick_tap(&mut h, VECTOR);
    let field = vale_store::Field::new("given", vale_store::FieldType::Text);
    assert!(h.state_mut().doc.project.add_field(rivers, field));
    h.state_mut().save_waiting().unwrap();
    open_panel(&mut h, select::ATTRIBUTES);
    let saved = saves(&h);
    let before = line_features(&h, rivers);
    let center = h.state().globe.rect.center();
    line_stroke(
        &mut h,
        center + vec2(-150.0, 40.0),
        center + vec2(150.0, -40.0),
    );
    let lines = line_features(&h, rivers);
    assert_eq!(lines.len(), before.len() + 1);
    let new = FeatureRef {
        layer: rivers,
        uuid: lines.last().unwrap().uuid(),
    };
    assert_eq!(selection(&h), [new]);
    assert_eq!(h.state().selection_form.as_ref().unwrap().features, [new]);
    assert!(h.state().new_feature.is_some());
    assert_eq!(saves(&h), saved);
    assert!(no_keyboard(&h));
    // Return goes from the first field to the last field.
    let names = form_fields(&h);
    tap(&mut h, &names[0]);
    for _ in 1..names.len() {
        press_return(&mut h);
    }
    type_in_focus(&mut h, "Avon");
    press_return(&mut h);
    assert!(h.state().new_feature.is_none());
    let line = line_features(&h, rivers).pop().unwrap();
    assert_eq!(line.attributes["given"], Value::Text("Avon".into()));
    assert_eq!(saves(&h), saved + 1);
    tap(&mut h, "Undo");
    assert_eq!(line_features(&h, rivers), before);
}

#[test]
fn a_stroke_that_extends_a_line_does_not_change_the_selection_or_the_inspector() {
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    select_layer(&mut h, rivers);
    quick_tap(&mut h, VECTOR);
    open_panel(&mut h, select::ATTRIBUTES);
    let center = h.state().globe.rect.center();
    let end = center + vec2(150.0, -40.0);
    line_stroke(&mut h, center + vec2(-150.0, 40.0), end);
    let first = line_features(&h, rivers).pop().unwrap().uuid();
    line_stroke(
        &mut h,
        center + vec2(-150.0, 120.0),
        center + vec2(100.0, 140.0),
    );
    let lines = line_features(&h, rivers);
    let second = FeatureRef {
        layer: rivers,
        uuid: lines.last().unwrap().uuid(),
    };
    assert_ne!(second.uuid, first);
    assert_eq!(selection(&h), [second]);
    line_stroke(&mut h, end + vec2(4.0, 3.0), end + vec2(60.0, 80.0));
    let extended = line_features(&h, rivers);
    assert_eq!(extended.len(), lines.len());
    let line = |features: &[vale_store::Feature]| {
        let feature = features.iter().find(|f| f.uuid() == first).unwrap();
        feature.geometry.clone()
    };
    assert_ne!(line(&extended), line(&lines));
    assert_eq!(selection(&h), [second]);
    assert_eq!(
        h.state().selection_form.as_ref().unwrap().features,
        [second]
    );
    assert!(h.state().new_feature.is_none());
}

#[test]
fn a_new_point_is_not_under_the_inspector_or_the_keyboard() {
    for size in [BOARDS[0], BOARDS[1]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let id = new_point_layer(&mut h);
        open_panel(&mut h, select::ATTRIBUTES);
        let inspector = panel(&h, Panel::Attributes).expect("no panel");
        let rect = h.state().globe.rect;
        let keyboard = vale_app::ui::new_feature::keyboard_top(rect);
        // With "Focus new features", each new point has the keyboard.
        tap(&mut h, select::FOCUS_NEW);
        // A point low on the screen is under the keyboard. A point next to
        // the panel is too near it.
        let near = pos2(inspector.left() - 6.0, rect.center().y);
        let low = pos2(rect.center().x, keyboard + 20.0);
        for at in [low, near] {
            pen_tap_at(&mut h, at);
            h.run_steps(2);
            let pos = last_point(&h, id);
            assert!(!inspector.expand(20.0).contains(pos), "{what}: {pos:?}");
            assert!(pos.y < keyboard, "{what}: {pos:?}");
        }
    }
}

/// The place of the last point of a layer on the screen.
fn last_point(h: &Pad, id: vale_store::LayerId) -> Pos2 {
    let point = match &line_features(h, id).last().unwrap().geometry {
        vale_store::Geometry::Points(points) => points[0],
        _ => panic!("not a point"),
    };
    let dir = vale_app::globe::math::lonlat_to_dir(point[0], point[1]);
    h.state()
        .globe
        .project(dir)
        .expect("the point does not show")
}

#[test]
fn on_an_iphone_a_new_point_has_a_card_below_the_top_row_and_stays_above_the_keyboard() {
    use vale_app::ui::pad::geometry::{GAP, MARGIN};
    use vale_app::ui::pad::point_card::{ADD, CANCEL};
    let mut h = phone_pad();
    let places = vector(&h, "Places");
    h.state_mut().select(Some(LayerRef::Vector(places)));
    h.run_steps(2);
    quick_tap(&mut h, VECTOR);
    assert_eq!(h.state().globe.tool, Tool::Point);
    h.state_mut().globe.snap.on = false;
    open_panel(&mut h, select::ATTRIBUTES);
    assert!(h.state().pad.rects.unwrap().sheet.is_some());
    let fields = h.state().doc.project.layer(places).unwrap().field_names();
    let screen = h.state().pad.rects.unwrap().screen;
    let keyboard = vale_app::ui::new_feature::keyboard_top(screen);
    assert_eq!(keyboard, 852.0 - vale_app::ui::new_feature::PHONE_KEYBOARD);

    // The sheet at its title row leaves the globe free.
    h.state_mut().pad.sheet.offset = h.state().pad.rects.unwrap().sheet_travel;
    h.run_steps(2);

    // A point low on the screen, where the keyboard comes up. The card of
    // the point is directly below the top row, at the full width inside the
    // margins, and the sheet closes.
    let before = line_features(&h, places).len();
    let low = pos2(screen.center().x, keyboard + 60.0);
    pen_tap_at(&mut h, low);
    assert_eq!(line_features(&h, places).len(), before + 1);
    let rects = h.state().pad.rects.unwrap();
    assert_eq!(rects.sheet, None);
    let card = panel(&h, Panel::Attributes).expect("no card");
    assert_eq!(card.top(), rects.workspace.bottom() + GAP);
    assert_eq!(card.left(), screen.left() + MARGIN);
    assert_eq!(card.right(), screen.right() - MARGIN);
    assert!(card.bottom() < keyboard - 48.0, "{card:?}");
    for name in [ADD, CANCEL, fields[0].as_str()] {
        let rect = control(&h, name).unwrap_or_else(|| panic!("no control `{name}`"));
        assert!(card.contains_rect(rect), "{name}");
    }
    assert!(control(&h, vale_app::ui::table::SHOW_IN_TABLE).is_none());
    check_controls(&h, "point card");
    // With no keyboard, the point keeps its place.
    assert!(no_keyboard(&h));
    assert!((last_point(&h, places) - low).length() < 2.0);
    // A field takes the keyboard, and the point moves between the card and
    // the keyboard.
    tap(&mut h, &fields[0]);
    assert!(!no_keyboard(&h));
    let pos = last_point(&h, places);
    assert!(pos.y > card.bottom() && pos.y < keyboard, "{pos:?}");
    screenshot::save(&mut h, "phone-point-card");
    // Cancel removes the point.
    tap(&mut h, CANCEL);
    assert_eq!(line_features(&h, places).len(), before);
    assert!(h.state().new_feature.is_none());
    assert!(no_keyboard(&h));

    // With "Focus new features", the keyboard comes up with the card. A
    // point under the place of the card moves below the card.
    h.state_mut().tools.focus_new = true;
    let high = pos2(screen.center().x, card.center().y);
    pen_tap_at(&mut h, high);
    h.run_steps(2);
    assert!(!no_keyboard(&h));
    let card = panel(&h, Panel::Attributes).expect("no card");
    let pos = last_point(&h, places);
    assert!(
        pos.y > card.bottom() && pos.y < keyboard,
        "{pos:?} {card:?}"
    );
    type_in_focus(&mut h, "Ferrow");
    tap(&mut h, ADD);
    assert!(h.state().new_feature.is_none());
    let feature = line_features(&h, places).pop().unwrap();
    assert_eq!(line_features(&h, places).len(), before + 1);
    let name = feature.attributes[&fields[0]].label().unwrap_or_default();
    assert!(name.ends_with("Ferrow"), "{name}");
    // The sheet of the inspector shows its title row only.
    let rects = h.state().pad.rects.unwrap();
    assert_eq!(h.state().pad.sheet.offset, rects.sheet_travel);
}

#[test]
fn a_new_point_snaps_to_a_vertex() {
    let mut h = pad(BOARDS[0]);
    let places = vector(&h, "Places");
    h.state_mut().select(Some(LayerRef::Vector(places)));
    h.run_steps(2);
    quick_tap(&mut h, VECTOR);
    let target = match &line_features(&h, places)[0].geometry {
        vale_store::Geometry::Points(points) => points[0],
        _ => panic!("not a point"),
    };
    // The towns near the target are far apart at this zoom.
    let view = GlobeView::centered(target[0], target[1]);
    h.state_mut().globe.view = GlobeView { zoom: 20.0, ..view };
    h.run_steps(2);
    let dir = vale_app::globe::math::lonlat_to_dir(target[0], target[1]);
    let at = h.state().globe.project(dir).unwrap();
    pen_tap_at(&mut h, at + vec2(1.0, 1.0));
    let features = line_features(&h, places);
    let vale_store::Geometry::Points(points) = &features.last().unwrap().geometry else {
        panic!("not a point");
    };
    assert_eq!(points[0], target);
}

/// The name and the type of each field of a layer.
fn schema(layer: &vale_store::Layer) -> Vec<(String, vale_store::FieldType)> {
    layer
        .fields
        .iter()
        .map(|f| (f.name.clone(), f.kind))
        .collect()
}

fn pad_schema(h: &Pad, id: vale_store::LayerId) -> Vec<(String, vale_store::FieldType)> {
    schema(h.state().doc.layer(id).unwrap())
}

#[test]
fn you_add_rename_and_remove_a_field_and_the_file_has_the_same_fields() {
    use vale_app::ui::pad::fields::{ADD, ADD_FIELD, DELETE_FIELD, FIELD_NAME};
    use vale_store::FieldType::{Integer, Text};
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    open_panel(&mut h, "Layers");
    tap(&mut h, ADD_LAYER);
    tap(&mut h, "Points");
    let id = vector(&h, "Points 1");
    assert_eq!(pad_schema(&h, id), [("name".to_string(), Text)]);
    h.state_mut().save_waiting().unwrap();
    let saved = saves(&h);

    scroll_to_control(&mut h, ADD_FIELD);
    tap(&mut h, ADD_FIELD);
    assert_eq!(h.state().pad.page, Some(Page::NewField));
    assert!(h.state().pad.is_open(Panel::Layers));
    // The name has the focus, so the on-screen keyboard types into it at
    // once.
    h.event(egui::Event::Text("population".into()));
    h.run_steps(2);
    tap(&mut h, "Whole number");
    tap(&mut h, ADD);
    assert_eq!(h.state().pad.page, None);
    let fields = [
        ("name".to_string(), Text),
        ("population".to_string(), Integer),
    ];
    assert_eq!(pad_schema(&h, id), fields);
    assert_eq!(saves(&h), saved + 1);

    tap(&mut h, "population");
    assert_eq!(h.state().pad.page, Some(Page::Field(1)));
    assert!(control(&h, "Back to Points 1").is_some());
    type_text(&mut h, FIELD_NAME, "people");
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    let fields = [("name".to_string(), Text), ("people".to_string(), Integer)];
    assert_eq!(pad_schema(&h, id), fields);
    assert_eq!(saves(&h), saved + 2);
    assert!(h.state().pad.is_open(Panel::Layers));
    tap(&mut h, "Back to Points 1");

    // Return in the name adds the field.
    scroll_to_control(&mut h, ADD_FIELD);
    tap(&mut h, ADD_FIELD);
    h.event(egui::Event::Text("height".into()));
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().pad.page, None);
    assert_eq!(pad_schema(&h, id).len(), 3);
    assert_eq!(saves(&h), saved + 3);
    tap(&mut h, "height");
    tap(&mut h, DELETE_FIELD);
    assert_eq!(h.state().pad.page, None);
    assert_eq!(pad_schema(&h, id), fields);
    assert_eq!(saves(&h), saved + 4);

    h.state_mut().save_waiting().unwrap();
    let project = vale_store::ProjectFile::open(&dir.path().join("w.gpkg"))
        .unwrap()
        .1;
    assert_eq!(schema(project.layer(id).unwrap()), fields);

    tap(&mut h, "Undo");
    let names = h.state().doc.layer(id).unwrap().field_names();
    assert_eq!(names, ["name", "people", "height"]);
}

#[test]
fn a_name_that_is_not_free_turns_add_off() {
    use vale_app::ui::pad::fields::{ADD, ADD_FIELD, FIELD_NAME};
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    tap(&mut h, ADD_LAYER);
    tap(&mut h, "Points");
    let id = vector(&h, "Points 1");
    scroll_to_control(&mut h, ADD_FIELD);
    tap(&mut h, ADD_FIELD);
    // A blank name is not free.
    assert!(control(&h, ADD).is_none());
    for name in ["Name", "fid", "GEOM", " "] {
        type_text(&mut h, FIELD_NAME, name);
        assert!(control(&h, ADD).is_none(), "{name}");
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        assert_eq!(h.state().pad.page, Some(Page::NewField), "{name}");
    }
    type_text(&mut h, FIELD_NAME, "names");
    assert!(control(&h, ADD).is_some());
    // A default that is not a whole number turns Add off.
    tap(&mut h, "Whole number");
    type_text(&mut h, vale_app::ui::pad::fields::DEFAULT_VALUE, "many");
    assert!(control(&h, ADD).is_none());
    type_text(&mut h, vale_app::ui::pad::fields::DEFAULT_VALUE, "12");
    tap(&mut h, ADD);
    let layer = h.state().doc.layer(id).unwrap();
    assert_eq!(layer.field_names(), ["name", "names"]);
    assert_eq!(layer.fields[1].default, vale_store::Value::Number(12.0));
}

#[test]
fn a_rename_of_the_label_field_keeps_the_labels() {
    use vale_app::pipeline::{Pipeline, Quality, fonts};
    use vale_app::ui::pad::fields::FIELD_NAME;
    let placed = |doc: &Document| {
        let mut fonts = fonts().unwrap();
        let mut pipeline = Pipeline::new();
        let composed = pipeline.compose(doc, (1280.0, 800.0), &mut fonts, Quality::Final);
        composed.unwrap().labels.placed
    };
    let mut h = pad(BOARDS[0]);
    let places = vector(&h, "Places");
    let before = placed(&h.state().doc);
    assert!(before > 0);
    let index = h.state().doc.layer(places).unwrap().field_index("name");
    open_panel(&mut h, "Layers");
    h.state_mut().pad.layer = Some(LayerRef::Vector(places));
    h.state_mut().pad.page = Some(Page::Field(index.unwrap()));
    h.run_steps(2);
    type_text(&mut h, FIELD_NAME, "title");
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    let doc = &h.state().doc;
    assert!(doc.layer(places).unwrap().field("title").is_some());
    let label = &doc.entry(places).unwrap().style.label;
    assert_eq!(label.text, "title");
    assert_eq!(placed(doc), before);
    // A rename of the priority field keeps it too.
    let doc = &mut h.state_mut().doc;
    assert!(doc.rename_field(places, "pop_max", "people"));
    let label = &doc.entry(places).unwrap().style.label;
    assert_eq!(label.priority_field.as_deref(), Some("people"));
}

#[test]
fn the_pages_of_the_fields_have_large_controls() {
    use vale_app::ui::pad::fields::ADD_FIELD;
    for size in BOARDS {
        let mut h = pad(size);
        open_panel(&mut h, "Layers");
        tap(&mut h, ADD_LAYER);
        tap(&mut h, "Points");
        check_controls(&h, &format!("{size:?} on the panel of a point layer"));
        // The Style section is above the fields.
        scroll_to(&mut h, ADD_FIELD);
        tap(&mut h, ADD_FIELD);
        check_controls(&h, &format!("{size:?} on the page of a new field"));
        tap(&mut h, "True or false");
        // A sheet shows the choices after a scroll.
        let sheet = h.state().pad.rects.unwrap().sheet.is_some();
        assert!(sheet || control(&h, "True").is_some(), "{size:?}");
        check_controls(&h, &format!("{size:?} with a true or false field"));
        let id = vector(&h, "Points 1");
        h.state_mut().pad.page = Some(Page::Field(0));
        h.run_steps(2);
        check_controls(&h, &format!("{size:?} on the page of a field"));
        assert_eq!(h.state().doc.layer(id).unwrap().field_names(), ["name"]);
    }
}

/// Runs three frames and the saves of the app, as the window does, and
/// saves a change that waits.
fn save_frames(h: &mut Pad) {
    for _ in 0..3 {
        step_and_save(h, false);
    }
    h.state_mut().save_waiting().unwrap();
}

/// Scrolls the Layers panel down until a control is inside the card, or up
/// while the control is above the card.
fn scroll_to_control(h: &mut Pad, name: &str) {
    scroll_to(h, name);
    for _ in 0..8 {
        if control(h, name).is_some() {
            return;
        }
        let card = panel(h, Panel::Layers).unwrap();
        let from = pos2(card.left() + 6.0, card.top() + 112.0);
        drag(h, from, from + vec2(0.0, 200.0), None);
    }
}

/// Types on the keypad of a field, and scrolls to each key.
fn type_scrolled_keys(h: &mut Pad, field: &str, text: &str) {
    use vale_app::ui::pad::widgets::DONE;
    scroll_to_control(h, field);
    tap(h, field);
    for key in text.chars().map(|c| format!("{field} {c}")) {
        scroll_to_control(h, &key);
        tap(h, &key);
    }
    let done = format!("{field} {DONE}");
    scroll_to_control(h, &done);
    tap(h, &done);
}

/// Types `text` on the keypad of the number `name` in the Layers panel.
fn set_number(h: &mut Pad, name: &str, text: &str) {
    type_scrolled_keys(h, &format!("{name} value"), text);
}

/// A tap on the plus button (`up`) or the minus button of the stepper
/// `name` in the Layers panel.
fn scrolled_step(h: &mut Pad, name: &str, up: bool) {
    let button = if up { "Increase" } else { "Decrease" };
    scroll_to_control(h, &format!("{button} {name}"));
    step(h, name, up);
}

/// A drag along the slider `name` from near its left end to far past its
/// right end, which moves the value to the end of the range.
fn drag_right(h: &mut Pad, name: &str) {
    scroll_to_control(h, name);
    let slider = control(h, name).unwrap();
    let y = slider.center().y;
    let from = pos2(slider.left() + 100.0, y);
    drag(h, from, pos2(from.x + 600.0, y), None);
}
#[test]
fn selected_rules_take_one_stroke_and_keep_their_fills() {
    use vale_app::ui::pad::rules::{DELETE_RULES, EDIT_RULES, STROKE_COLOR, STROKE_WIDTH};
    use vale_app::ui::pad::selectable::{DESELECT_ALL, SELECT_ALL};
    use vale_store::GeometryKind;
    use vale_style::Color;
    for size in [BOARDS[1], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        let land = vector(&h, "Land");
        let entry = h.state_mut().doc.entry_mut(land).unwrap();
        entry.style.add_rule(GeometryKind::Polygon);
        entry.style.add_rule(GeometryKind::Polygon);
        let wide = entry.style.style.rules[2]
            .stroke()
            .map(|s| vale_style::Stroke { width: 3.0, ..s });
        entry.style.style.rules[2].set_stroke(wide);
        h.state_mut().touch();
        save_frames(&mut h);
        let fills: Vec<_> = rules(&h, land).iter().map(|r| r.fill()).collect();
        let picked = |h: &Pad| h.state().pad.rules.picked(land);

        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Land");
        // A swipe to the right selects a rule and does not open it. A
        // second swipe deselects it.
        // The list does not move when the bar shows.
        assert!(control(&h, SELECT_ALL).is_none(), "{what}");
        scroll_to_control(&mut h, "Default");
        let below = control(&h, "Rule 1");
        swipe_right(&mut h, "Default");
        assert_eq!(picked(&h), [0], "{what}");
        assert_eq!(h.state().pad.page, None, "{what}");
        assert_eq!(control(&h, "Rule 1"), below, "{what}");
        swipe_right(&mut h, "Rule 2");
        assert_eq!(picked(&h), [0, 2], "{what}");
        screenshot::save(&mut h, &format!("pad-swipe-rules-{}", size.0));
        swipe_right(&mut h, "Default");
        assert_eq!(picked(&h), [2], "{what}");
        // A tap on a selected rule edits the selection.
        quick_tap(&mut h, "Rule 2");
        assert_eq!(h.state().pad.page, Some(Page::Rules), "{what}");
        tap(&mut h, "Back to Land");
        tap(&mut h, SELECT_ALL);
        assert_eq!(picked(&h), [0, 1, 2], "{what}");
        screenshot::save(&mut h, &format!("pad-select-rules-{}", size.0));
        tap(&mut h, EDIT_RULES);
        assert_eq!(h.state().pad.page, Some(Page::Rules), "{what}");

        scroll_to_control(&mut h, STROKE_COLOR);
        tap(&mut h, STROKE_COLOR);
        let hex = format!("{STROKE_COLOR} hex");
        scroll_to_control(&mut h, &hex);
        type_scrolled_keys(&mut h, &hex, "C04020");
        let red = Color::rgb(0xc0, 0x40, 0x20);
        for rule in rules(&h, land) {
            assert_eq!(rule.stroke().unwrap().color, red, "{what}");
        }
        close_picker(&mut h);
        // The widths are mixed, and a step gives each rule the same width.
        scrolled_step(&mut h, STROKE_WIDTH, true);
        let widths: Vec<_> = rules(&h, land)
            .iter()
            .map(|r| r.stroke().unwrap().width)
            .collect();
        assert!(widths.iter().all(|w| *w == widths[0]), "{what}: {widths:?}");
        let after: Vec<_> = rules(&h, land).iter().map(|r| r.fill()).collect();
        assert_eq!(after, fills, "{what}");
        screenshot::save(&mut h, &format!("pad-edit-rules-{}", size.0));

        tap(&mut h, "Back to Land");
        assert_eq!(picked(&h), [0, 1, 2], "{what}");
        tap(&mut h, DESELECT_ALL);
        assert!(control(&h, DELETE_RULES).is_none(), "{what}");
        swipe_right(&mut h, "Rule 1");
        save_frames(&mut h);
        tap(&mut h, DELETE_RULES);
        save_frames(&mut h);
        assert_eq!(rule_names(&h, land), ["Default", "Rule 2"], "{what}");
        assert!(picked(&h).is_empty(), "{what}");
        tap(&mut h, "Undo");
        assert_eq!(rule_names(&h, land), ["Default", "Rule 1", "Rule 2"]);

        // A short swipe does not select, and a tap opens the rule.
        scroll_to_control(&mut h, "Rule 1");
        let rect = control(&h, "Rule 1").unwrap();
        let from = rect.left_center() + vec2(40.0, 0.0);
        drag(&mut h, from, from + vec2(12.0, 0.0), None);
        assert!(picked(&h).is_empty(), "{what}");
        quick_tap(&mut h, "Rule 1");
        assert_eq!(h.state().pad.page, Some(Page::Rule(1)), "{what}");
    }
}

#[test]
fn a_drag_on_a_rule_row_scrolls_as_a_drag_between_rows() {
    use vale_store::GeometryKind;
    // The place of the row "Rule 2" in each frame of a drag up and of the
    // frames after it, with the drag from `on_row` or from the heading.
    let drag_up = |on_row: bool| -> Vec<f32> {
        let mut h = pad(BOARDS[3]);
        let land = vector(&h, "Land");
        for _ in 0..8 {
            let entry = h.state_mut().doc.entry_mut(land).unwrap();
            entry.style.add_rule(GeometryKind::Polygon);
        }
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Land");
        scroll_to_control(&mut h, "Default");
        scroll_to_control(&mut h, "Rule 2");
        let row = control(&h, "Rule 2").unwrap();
        // The heading "Style" is above the first rule and takes no touch.
        let heading = control(&h, "Default").unwrap().center_top() - vec2(0.0, 20.0);
        let start = if on_row { row.center() } else { heading };
        let mut places = Vec::new();
        touch(&mut h, egui::TouchPhase::Start, start, None);
        h.step();
        for dy in [10.0, 40.0, 70.0, 130.0] {
            touch(&mut h, egui::TouchPhase::Move, start - vec2(0.0, dy), None);
            h.step();
            places.push(control(&h, "Rule 2").unwrap().center().y);
        }
        touch(
            &mut h,
            egui::TouchPhase::End,
            start - vec2(0.0, 130.0),
            None,
        );
        for _ in 0..4 {
            h.step();
            places.push(control(&h, "Rule 2").unwrap().center().y);
        }
        assert!(h.state().pad.rules.list.picked.is_empty());
        assert_eq!(h.state().pad.page, None);
        places
    };
    let (on_row, between) = (drag_up(true), drag_up(false));
    assert!(between[3] < between[0] - 50.0, "{between:?}");
    assert_eq!(on_row, between);
}

#[test]
fn a_drag_to_the_side_on_a_rule_row_selects_it_and_does_not_scroll() {
    let mut h = pad(BOARDS[3]);
    let land = vector(&h, "Land");
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Land");
    scroll_to_control(&mut h, "Default");
    let before = control(&h, "Default").unwrap().top();
    swipe_right(&mut h, "Default");
    assert_eq!(h.state().pad.rules.picked(land), [0]);
    assert_eq!(control(&h, "Default").unwrap().top(), before);
}

/// A layout with Land open in the Layers panel, and three rules in the
/// style of Land: "Default", "Rule 1", and "Rule 2".
fn three_rules(size: (f32, f32), dir: &std::path::Path) -> (Pad, vale_store::LayerId) {
    use vale_store::GeometryKind;
    let mut h = saved_pad(size, dir);
    let land = vector(&h, "Land");
    let entry = h.state_mut().doc.entry_mut(land).unwrap();
    entry.style.add_rule(GeometryKind::Polygon);
    entry.style.add_rule(GeometryKind::Polygon);
    h.state_mut().touch();
    save_frames(&mut h);
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Land");
    (h, land)
}

#[test]
fn a_group_delete_of_rules_is_one_undo_step() {
    use vale_app::ui::pad::rules::DELETE_RULES;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, land) = three_rules(BOARDS[0], dir.path());
    swipe_right(&mut h, "Rule 1");
    swipe_right(&mut h, "Default");
    assert_eq!(h.state().pad.rules.picked(land), [0, 1]);
    tap(&mut h, DELETE_RULES);
    save_frames(&mut h);
    assert_eq!(rule_names(&h, land), ["Rule 2"]);
    assert!(h.state().pad.rules.list.picked.is_empty());
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(rule_names(&h, land), ["Default", "Rule 1", "Rule 2"]);
}

#[test]
fn a_swipe_to_the_left_renames_a_rule_and_keeps_its_legend_entry() {
    use vale_app::ui::pad::rules::RULE_NAME;
    use vale_app::ui::pad::widgets::RENAME;
    use vale_store::{Furniture, LegendEntry, LegendItem};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, land) = three_rules(BOARDS[0], dir.path());
    let mut legend = LegendItem::default();
    let entry = LegendEntry {
        name: None,
        hidden: true,
    };
    legend
        .entries
        .insert((land, "Rule 1".into()), entry.clone());
    let atlas = &mut h.state_mut().doc.project.atlas;
    let page = atlas.pages[0].id;
    let item = atlas.add_furniture(page, [0.0, 0.0, 40.0, 40.0], Furniture::Legend(legend));
    let item = item.unwrap();
    save_frames(&mut h);
    let entries = |h: &Pad| match &h.state().doc.project.atlas.furniture(item).unwrap().item {
        Furniture::Legend(l) => l.entries.clone(),
        _ => unreachable!(),
    };
    let rename = |h: &mut Pad, row: &str, text: &str| {
        swipe_left(h, row);
        tap(h, &format!("{RENAME} {row}"));
        assert!(control(h, RULE_NAME).is_some());
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(1);
        h.key_press(egui::Key::Backspace);
        h.run_steps(1);
        if !text.is_empty() {
            h.event(egui::Event::Text(text.to_owned()));
            h.run_steps(1);
        }
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
    };

    scroll_to_control(&mut h, "Rule 1");
    rename(&mut h, "Rule 1", "Rivers");
    assert_eq!(rule_names(&h, land), ["Default", "Rivers", "Rule 2"]);
    assert_eq!(entries(&h).get(&(land, "Rivers".into())), Some(&entry));
    assert!(!entries(&h).contains_key(&(land, "Rule 1".into())));
    // The rule and its legend entry come back in one undo step.
    save_frames(&mut h);
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(rule_names(&h, land), ["Default", "Rule 1", "Rule 2"]);
    assert_eq!(entries(&h).get(&(land, "Rule 1".into())), Some(&entry));

    // An empty name and the name of another rule do not apply.
    rename(&mut h, "Rule 1", "");
    assert_eq!(rule_names(&h, land), ["Default", "Rule 1", "Rule 2"]);
    rename(&mut h, "Rule 1", "Rule 2");
    assert_eq!(rule_names(&h, land), ["Default", "Rule 1", "Rule 2"]);
    assert!(!h.state_mut().rename_rule(land, 1, "Default"));
    assert!(!h.state_mut().rename_rule(land, 1, " "));
    assert_eq!(rule_names(&h, land), ["Default", "Rule 1", "Rule 2"]);
}

#[test]
fn a_swipe_to_the_right_selects_fields_and_the_header_deletes_them_in_one_step() {
    use vale_app::ui::pad::fields::DELETE_FIELDS;
    use vale_app::ui::pad::list::SELECT_ALL;
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    let places = vector(&h, "Places");
    let names = |h: &Pad| -> Vec<String> {
        let layer = h.state().doc.layer(places).unwrap();
        layer.fields.iter().map(|f| f.name.clone()).collect()
    };
    let before = names(&h);
    assert!(before.len() >= 3, "{before:?}");
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Places");
    swipe_right(&mut h, &before[0]);
    swipe_right(&mut h, &before[1]);
    assert_eq!(h.state().pad.field_list.picked, [(places, 0), (places, 1)]);
    assert!(control(&h, SELECT_ALL).is_some());
    // A second swipe deselects the field.
    swipe_right(&mut h, &before[1]);
    assert_eq!(h.state().pad.field_list.picked, [(places, 0)]);
    swipe_right(&mut h, &before[2]);
    tap(&mut h, DELETE_FIELDS);
    let left: Vec<String> = [&before[1..2], &before[3..]].concat();
    assert_eq!(names(&h), left);
    assert!(h.state().pad.field_list.picked.is_empty());
    step_and_save(&mut h, false);
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(names(&h), before);
}

#[test]
fn a_swipe_to_the_left_renames_and_deletes_a_field() {
    use vale_app::ui::pad::fields::FIELD_NAME;
    use vale_app::ui::pad::widgets::RENAME;
    let mut h = pad(BOARDS[0]);
    let places = vector(&h, "Places");
    let names = |h: &Pad| -> Vec<String> {
        let layer = h.state().doc.layer(places).unwrap();
        layer.fields.iter().map(|f| f.name.clone()).collect()
    };
    let before = names(&h);
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Places");
    let first = before[0].clone();
    scroll_to_control(&mut h, &first);
    swipe_left(&mut h, &first);
    tap(&mut h, &format!("{RENAME} {first}"));
    assert!(control(&h, FIELD_NAME).is_some());
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.event(egui::Event::Text("renamed".to_owned()));
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(names(&h)[0], "renamed");
    // The name of another field does not apply.
    swipe_left(&mut h, "renamed");
    tap(&mut h, &format!("{RENAME} renamed"));
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.event(egui::Event::Text(before[1].clone()));
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(names(&h)[0], "renamed");
    swipe_left(&mut h, "renamed");
    tap(&mut h, "Delete renamed");
    assert_eq!(names(&h), before[1..]);
}

#[test]
fn a_selection_of_rules_clears_the_selection_of_fields() {
    let mut h = pad(BOARDS[0]);
    let places = vector(&h, "Places");
    let field = h.state().doc.layer(places).unwrap().fields[0].name.clone();
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Places");
    swipe_right(&mut h, &field);
    assert_eq!(h.state().pad.field_list.picked, [(places, 0)]);
    swipe_right(&mut h, "Default");
    assert_eq!(h.state().pad.rules.picked(places), [0]);
    assert!(h.state().pad.field_list.picked.is_empty());
    swipe_right(&mut h, &field);
    assert_eq!(h.state().pad.field_list.picked, [(places, 0)]);
    assert!(h.state().pad.rules.list.picked.is_empty());
}

/// Holds a finger on the rule row `name` until it lifts, drags it onto the
/// row `onto`, and lets go.
fn hold_drag_rule(h: &mut Pad, name: &str, onto: &str) {
    scroll_to_control(h, name);
    let from = control(h, name).unwrap().center();
    let to = control(h, onto).unwrap().center();
    touch(h, egui::TouchPhase::Start, from, None);
    for _ in 0..200 {
        h.step();
        if h.state().pad.rules.list.lift.is_some() {
            break;
        }
    }
    assert!(h.state().pad.rules.list.lift.is_some(), "no lift");
    for i in 1..=6 {
        let pos = from.lerp(to, i as f32 / 6.0);
        touch(h, egui::TouchPhase::Move, pos, None);
        h.step();
    }
    touch(h, egui::TouchPhase::End, to, None);
    h.run_steps(3);
}

/// A swipe to the left on the row `name`, which opens it.
fn swipe_left(h: &mut Pad, name: &str) {
    scroll_to_control(h, name);
    let rect = control(h, name).unwrap_or_else(|| panic!("no control `{name}`"));
    let from = rect.center();
    drag(h, from, from - vec2(120.0, 0.0), None);
}

/// A swipe to the right on the row `name`.
fn swipe_right(h: &mut Pad, name: &str) {
    scroll_to_control(h, name);
    let rect = control(h, name).unwrap_or_else(|| panic!("no control `{name}`"));
    let from = rect.left_center() + vec2(40.0, 0.0);
    drag(h, from, from + vec2(120.0, 0.0), None);
}

/// The rules of the style of a vector layer.
fn rules(h: &Pad, id: vale_store::LayerId) -> Vec<vale_style::Rule> {
    h.state().doc.entry(id).unwrap().style.style.rules.clone()
}

fn rule_names(h: &Pad, id: vale_store::LayerId) -> Vec<String> {
    rules(h, id).into_iter().map(|r| r.name).collect()
}

/// Opens the panel of a vector layer and the page of its rule `rule`.
fn open_rule(h: &mut Pad, layer: &str, rule: &str) {
    open_panel(h, "Layers");
    tap(h, &format!("Open {layer}"));
    scroll_to_control(h, rule);
    quick_tap(h, rule);
    assert!(matches!(h.state().pad.page, Some(Page::Rule(_))));
}

/// Opens the Classify form of a vector layer.
fn open_classify(h: &mut Pad, layer: &str) {
    use vale_app::ui::pad::classify::CLASSIFY;
    open_panel(h, "Layers");
    tap(h, &format!("Open {layer}"));
    scroll_to_control(h, CLASSIFY);
    tap(h, CLASSIFY);
    assert_eq!(h.state().pad.page, Some(Page::Classify));
}

#[test]
fn classify_makes_quantile_rules_in_one_undo_step() {
    use vale_app::ui::pad::classify::{EXPRESSION, REPLACE_RULES};
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    let places = vector(&h, "Places");
    let before = rules(&h, places);
    open_classify(&mut h, "Places");
    scroll_to_control(&mut h, EXPRESSION);
    type_text(&mut h, EXPRESSION, "pop_max");
    scroll_to_control(&mut h, "Quantiles");
    tap(&mut h, "Quantiles");
    scroll_to_control(&mut h, REPLACE_RULES);
    tap(&mut h, REPLACE_RULES);
    save_frames(&mut h);
    assert_eq!(h.state().pad.page, None);
    let made = rules(&h, places);
    assert!(
        (2..=5).contains(&made.len()),
        "{:?}",
        rule_names(&h, places)
    );
    let texts: Vec<String> = made
        .iter()
        .map(|r| r.filter.source().unwrap().text().to_owned())
        .collect();
    assert!(texts[0].starts_with("pop_max < "), "{texts:?}");
    assert!(
        texts.last().unwrap().starts_with("pop_max >= "),
        "{texts:?}"
    );
    for r in &made {
        assert!(r.filter.error().is_none(), "{}", r.name);
    }
    let colors: Vec<_> = made.iter().map(|r| r.fill().unwrap()).collect();
    assert_ne!(colors[0], colors[colors.len() - 1]);

    // The rule page of a middle class shows its two conditions.
    let middle = made[1].name.clone();
    assert_eq!(
        vale_style::expr::editor::Conditions::from_text(&texts[1])
            .items
            .len(),
        2,
        "{texts:?}"
    );
    scroll_to_control(&mut h, &middle);
    quick_tap(&mut h, &middle);
    assert_eq!(h.state().pad.page, Some(Page::Rule(1)));
    for n in 1..=2 {
        let row = format!("Condition {n}");
        assert!(control(&h, &row).is_some(), "{row}");
    }

    tap(&mut h, "Undo");
    assert_eq!(rules(&h, places), before);
}

#[test]
fn classify_colors_neighbors_differently_in_one_undo_step() {
    use vale_app::ui::pad::classify::{NEIGHBORS_DIFFER, REPLACE_RULES};
    use vale_store::{Feature, FieldType, Geometry, Value};
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());

    // A grid of 3 by 3 squares of 10 degrees.
    let state = h.state_mut();
    let id = state.doc.add_layer(GeometryKind::Polygon);
    for i in 0..9 {
        let (x, y) = ((i % 3) as f64 * 10.0, (i / 3) as f64 * 10.0);
        let ring = vec![[x, y], [x + 10.0, y], [x + 10.0, y + 10.0], [x, y + 10.0]];
        let feature = Feature::new(Geometry::Polygons(vec![vec![ring]]), Default::default());
        assert!(state.doc.project.add_feature(id, feature));
    }
    state.touch();
    save_frames(&mut h);
    let name = h.state().doc.layer(id).unwrap().name.clone();
    let before = rules(&h, id);

    open_classify(&mut h, &name);
    tap(&mut h, NEIGHBORS_DIFFER);
    scroll_to_control(&mut h, REPLACE_RULES);
    tap(&mut h, REPLACE_RULES);
    save_frames(&mut h);
    assert_eq!(h.state().pad.page, None);

    let layer = h.state().doc.layer(id).unwrap();
    let field = layer.fields.iter().find(|f| f.name == "color_group");
    assert_eq!(field.map(|f| f.kind), Some(FieldType::Integer));
    let colors: Vec<f64> = layer
        .features
        .iter()
        .map(|f| match f.attributes["color_group"] {
            Value::Number(n) => n,
            ref v => panic!("{v:?}"),
        })
        .collect();
    // Squares that share an edge differ. The grid needs 2 colors at least.
    for i in 0..9 {
        if i % 3 < 2 {
            assert_ne!(colors[i], colors[i + 1], "{colors:?}");
        }
        if i < 6 {
            assert_ne!(colors[i], colors[i + 3], "{colors:?}");
        }
    }
    let count = colors.iter().fold(0.0_f64, |a, b| a.max(*b)) as usize;
    let mut expected: Vec<String> = (1..=count).map(|i| format!("Color {i}")).collect();
    expected.push(vale_app::classify::OTHER_VALUES.to_owned());
    assert_eq!(rule_names(&h, id), expected);
    for r in rules(&h, id) {
        assert!(r.filter.error().is_none(), "{}", r.name);
    }

    tap(&mut h, "Undo");
    assert_eq!(rules(&h, id), before);
    let layer = h.state().doc.layer(id).unwrap();
    assert!(layer.fields.iter().all(|f| f.name != "color_group"));

    // A point layer has no such switch.
    let mut h = pad(BOARDS[0]);
    open_classify(&mut h, "Places");
    assert!(control(&h, NEIGHBORS_DIFFER).is_none());
}

#[test]
fn value_preview_shows_range() {
    use vale_app::ui::expr_help::{range_text, value_range};
    use vale_app::ui::pad::classify::EXPRESSION;
    let mut h = pad(BOARDS[0]);
    let places = vector(&h, "Places");
    open_classify(&mut h, "Places");
    scroll_to_control(&mut h, EXPRESSION);
    type_text(&mut h, EXPRESSION, "pop_max / 1000");
    let layer = h.state().doc.layer(places).unwrap();
    let range = value_range(
        layer,
        h.state().doc.project.world.radius_km,
        None,
        "pop_max / 1000",
    )
    .unwrap();
    assert_eq!(range.count, layer.features.len());
    assert!(range.min < range.max);
    let line = range_text(&range);
    assert!(h.query_by_label(&line).is_some(), "{line}");
    // The cache computes the range once for the text.
    let computed = h.state().help_cache.computed();
    h.run_steps(3);
    assert_eq!(h.state().help_cache.computed(), computed);
}

#[test]
fn classify_value_editor_wraps_the_value_from_the_tray() {
    use vale_app::ui::pad::classify::{EXPRESSION, REPLACE_RULES};
    use vale_app::ui::pad::value::{FUNCTIONS_TAB, SEARCH, insert_name};
    let mut h = pad(BOARDS[0]);
    let places = vector(&h, "Places");
    open_classify(&mut h, "Places");
    scroll_to_control(&mut h, EXPRESSION);
    type_text(&mut h, EXPRESSION, "pop_max ");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    scroll_to_control(&mut h, FUNCTIONS_TAB);
    tap(&mut h, FUNCTIONS_TAB);
    type_text(&mut h, SEARCH[1], "round");
    let round = insert_name("round");
    scroll_to_control(&mut h, &round);
    tap(&mut h, &round);
    screenshot::save(&mut h, "pad-value-tray");
    scroll_to_control(&mut h, "Quantiles");
    tap(&mut h, "Quantiles");
    scroll_to_control(&mut h, REPLACE_RULES);
    tap(&mut h, REPLACE_RULES);
    let first = rules(&h, places)[0]
        .filter
        .source()
        .unwrap()
        .text()
        .to_owned();
    assert!(first.starts_with("round(pop_max) < "), "{first}");
}

#[test]
fn the_value_bar_inserts_area_and_classify_uses_the_areas() {
    use vale_app::ui::pad::classify::{EXPRESSION, REPLACE_RULES};
    use vale_app::ui::pad::value::{FUNCTIONS_TAB, bar_name, insert_name};
    let mut h = pad(BOARDS[0]);
    let land = vector(&h, "Land");
    open_classify(&mut h, "Land");
    scroll_to_control(&mut h, EXPRESSION);
    // The typed word filters the functions, and the pick takes its place.
    type_text(&mut h, EXPRESSION, "are");
    tap_bar(&mut h, &bar_name(FUNCTIONS_TAB));
    tap_bar(&mut h, &bar_name(&insert_name("area")));
    scroll_to_control(&mut h, "Quantiles");
    tap(&mut h, "Quantiles");
    scroll_to_control(&mut h, REPLACE_RULES);
    tap(&mut h, REPLACE_RULES);
    let first = rules(&h, land)[0]
        .filter
        .source()
        .unwrap()
        .text()
        .to_owned();
    assert!(first.starts_with("area() < "), "{first}");
}

/// Classifies Places by its value with Quantiles, and returns the filter
/// of the first rule.
fn classify_first_filter(h: &mut Pad) -> String {
    use vale_app::ui::pad::classify::REPLACE_RULES;
    let places = vector(h, "Places");
    scroll_to_control(h, "Quantiles");
    tap(h, "Quantiles");
    scroll_to_control(h, REPLACE_RULES);
    tap(h, REPLACE_RULES);
    rules(h, places)[0]
        .filter
        .source()
        .unwrap()
        .text()
        .to_owned()
}

#[test]
fn add_case_writes_nested_if() {
    use vale_app::ui::pad::cases::ADD_CASE;
    use vale_app::ui::pad::classify::EXPRESSION;
    let mut h = pad(BOARDS[0]);
    open_classify(&mut h, "Places");
    scroll_to_control(&mut h, EXPRESSION);
    type_text(&mut h, EXPRESSION, "if(scalerank < 3, 18, 10)");
    // The nested ifs show as a Cases block.
    scroll_to_control(&mut h, ADD_CASE);
    assert!(control(&h, "Case 1 Field 1").is_some());
    assert!(control(&h, "Otherwise result").is_some());
    tap(&mut h, ADD_CASE);
    screenshot::save(&mut h, "pad-value-cases");
    assert!(control(&h, "Case 2 Field 1").is_some());
    let first = classify_first_filter(&mut h);
    assert!(first.contains("if(scalerank < 3, 18, if("), "{first}");
    assert!(first.contains(", 10, 10))"), "{first}");
}

#[test]
fn a_missing_condition_shows_its_message() {
    use vale_app::ui::pad::classify::EXPRESSION;
    let mut h = pad(BOARDS[0]);
    open_classify(&mut h, "Places");
    scroll_to_control(&mut h, EXPRESSION);
    let text = "if(, 12, 10)";
    type_text(&mut h, EXPRESSION, text);
    // Blocks name the part in words.
    let message = "The first case needs a condition.";
    scroll_to(&mut h, message);
    assert!(h.query_by_label(message).is_some(), "{message}");
    assert!(control(&h, "Case 1 condition 1").is_some());
    screenshot::save(&mut h, "pad-value-cases-error");
    // Code keeps the text of the parser.
    let [_, code] = vale_app::ui::pad::value::view_names(EXPRESSION);
    scroll_to_control(&mut h, &code);
    tap(&mut h, &code);
    let short = vale_style::expr::Expr::parse(text).unwrap_err().short();
    assert!(h.query_by_label(&short).is_some(), "{short}");
}

/// The width of the Layers panel.
fn layers_width(h: &Pad) -> f32 {
    panel(h, Panel::Layers).unwrap().width()
}

#[test]
fn expression_page_widens_panel() {
    use vale_app::ui::pad::expression::PANEL_WIDTH;
    for size in [BOARDS[0], BOARDS[1]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Places");
        let normal = layers_width(&h);
        assert!(normal < PANEL_WIDTH, "{what}");
        open_classify_page(&mut h);
        assert_eq!(layers_width(&h), PANEL_WIDTH, "{what}");
        check_controls(&h, &what);
        tap(&mut h, "Back to Places");
        assert_eq!(layers_width(&h), normal, "{what}");
    }
    // A sheet keeps its width.
    let mut h = pad(BOARDS[3]);
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Places");
    let normal = layers_width(&h);
    open_classify_page(&mut h);
    assert_eq!(layers_width(&h), normal);
}

/// Opens the Classify page from the open panel of a layer.
fn open_classify_page(h: &mut Pad) {
    use vale_app::ui::pad::classify::CLASSIFY;
    scroll_to_control(h, CLASSIFY);
    tap(h, CLASSIFY);
    assert_eq!(h.state().pad.page, Some(Page::Classify));
}

#[test]
fn value_bar_inserts_field() {
    use vale_app::ui::pad::classify::EXPRESSION;
    use vale_app::ui::pad::value::{FUNCTIONS_TAB, OPERATORS_TAB, bar_name, insert_name};
    use vale_app::ui::token_field::formula::op_label;
    use vale_style::expr::editor::Op;
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        open_classify(&mut h, "Places");
        scroll_to_control(&mut h, EXPRESSION);
        type_text(&mut h, EXPRESSION, "pop_max ");
        tap_bar(&mut h, &bar_name(OPERATORS_TAB));
        tap_bar(&mut h, &bar_name(&insert_name(op_label(Op::Div))));
        tap_bar(&mut h, &bar_name(FUNCTIONS_TAB));
        // The typed word filters the functions.
        h.event(egui::Event::Text(" ab".into()));
        h.run_steps(2);
        assert!(
            control(&h, &bar_name(&insert_name("round"))).is_none(),
            "{what}"
        );
        tap_bar(&mut h, &bar_name(&insert_name("abs")));
        tap_bar(&mut h, &bar_name("Fields"));
        h.event(egui::Event::Text("scale".into()));
        h.run_steps(2);
        tap_bar(&mut h, &bar_name(&insert_name("scalerank")));
        screenshot::save(&mut h, &format!("pad-value-bar-{}", size.0));
        let first = classify_first_filter(&mut h);
        assert!(
            first.starts_with("(pop_max / abs(scalerank)) < "),
            "{what}: {first}"
        );
    }
}

#[test]
fn the_bar_hides_with_the_keyboard_while_the_field_keeps_the_focus() {
    use vale_app::ui::pad::classify::EXPRESSION;
    use vale_app::ui::pad::value::{OPERATORS_TAB, bar_name};
    let mut h = pad(BOARDS[0]);
    open_classify(&mut h, "Places");
    scroll_to_control(&mut h, EXPRESSION);
    type_text(&mut h, EXPRESSION, "pop_max ");
    let tab = bar_name(OPERATORS_TAB);
    assert!(control(&h, &tab).is_some());
    // The user dismisses the on-screen keyboard.
    vale_app::keyboard::set_cover(Some(0.0));
    h.run_steps(2);
    assert!(!no_keyboard(&h));
    assert!(control(&h, &tab).is_none());
    // The keyboard comes back.
    vale_app::keyboard::set_cover(Some(398.0));
    h.run_steps(2);
    assert!(control(&h, &tab).is_some());
    vale_app::keyboard::set_cover(None);
}

#[test]
fn the_value_tray_inserts_a_variable() {
    use vale_app::ui::pad::classify::EXPRESSION;
    use vale_app::ui::pad::value::{SEARCH, insert_name};
    let mut h = pad(BOARDS[0]);
    open_classify(&mut h, "Places");
    scroll_to_control(&mut h, EXPRESSION);
    type_text(&mut h, EXPRESSION, "pop_max * ");
    // The search finds a variable with its `@`.
    scroll_to_control(&mut h, SEARCH[0]);
    type_text(&mut h, SEARCH[0], "@la");
    let lat = insert_name("@lat");
    scroll_to_control(&mut h, &lat);
    assert!(control(&h, &insert_name("@lon")).is_none());
    assert!(control(&h, &insert_name("pop_max")).is_none());
    tap(&mut h, &lat);
    screenshot::save(&mut h, "pad-value-tray-variables");
    let first = classify_first_filter(&mut h);
    assert!(first.contains("pop_max * @lat"), "{first}");
}

#[test]
fn a_code_chip_opens_code() {
    use vale_app::ui::pad::classify::EXPRESSION;
    use vale_app::ui::pad::value::{CODE_CHIP, view_names};
    let mut h = pad(BOARDS[0]);
    open_classify(&mut h, "Places");
    let [blocks, code] = view_names(EXPRESSION);
    let text_field = format!("{EXPRESSION} text");
    scroll_to_control(&mut h, &code);
    tap(&mut h, &code);
    type_text(&mut h, &text_field, "round(pop_max) + )");
    tap(&mut h, &blocks);
    let chip = format!("{CODE_CHIP} 1");
    scroll_to_control(&mut h, &chip);
    tap(&mut h, &chip);
    assert!(control(&h, &text_field).is_some());
}

#[test]
fn classify_by_text_gives_a_rule_for_each_value_and_other_values() {
    use vale_app::classify::{MAX_CATEGORIES, OTHER_VALUES};
    use vale_app::ui::pad::classify::REPLACE_RULES;
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    let layer = h.state().doc.layer(rivers).unwrap();
    let mut kinds: Vec<String> = layer
        .features
        .iter()
        .filter_map(|f| f.attributes.get("featurecla")?.label())
        .collect();
    kinds.sort();
    kinds.dedup();
    open_classify(&mut h, "Rivers");
    scroll_to_control(&mut h, "featurecla");
    tap(&mut h, "featurecla");
    scroll_to_control(&mut h, REPLACE_RULES);
    tap(&mut h, REPLACE_RULES);
    let names = rule_names(&h, rivers);
    assert_eq!(
        names.len(),
        kinds.len().min(MAX_CATEGORIES) + 1,
        "{names:?}"
    );
    assert_eq!(names.last().unwrap(), OTHER_VALUES);
    for kind in kinds.iter().take(MAX_CATEGORIES) {
        assert!(names.contains(kind), "{kind}");
    }
    let made = rules(&h, rivers);
    let first = made[0].filter.source().unwrap().text().to_owned();
    assert_eq!(first, format!("featurecla = '{}'", made[0].name));
}

#[test]
fn classify_gives_a_value_the_color_of_its_label() {
    use vale_app::ui::pad::classify::{REPLACE_RULES, summary};
    use vale_app::ui::pad::raster::{IMPORT_RAMP, USE_RAMP};
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    let ramps = &mut h.state_mut().ramps;
    ramps.add("Water", vec![[10, 10, 10], [200, 0, 0]]).unwrap();
    let at = ramps.list().len() - 1;
    ramps.set_label(at, 1, "River").unwrap();
    open_classify(&mut h, "Rivers");
    scroll_to_control(&mut h, "featurecla");
    tap(&mut h, "featurecla");
    // The row of the ramp opens the page of the ramps, and "Use" picks one.
    scroll_to_control(&mut h, "Bold");
    tap(&mut h, "Bold");
    assert_eq!(h.state().pad.page, Some(Page::Ramps));
    tap(&mut h, IMPORT_RAMP);
    assert!(h.state().actions.contains(&Action::ImportRampDialog(None)));
    h.state_mut().actions.clear();
    scroll_to_control(&mut h, "Water");
    tap(&mut h, "Water");
    tap(&mut h, USE_RAMP);
    assert_eq!(h.state().pad.page, Some(Page::Classify));
    scroll_to_control(&mut h, "Water");
    tap(&mut h, "Water");
    tap(&mut h, "Back to Classify");
    assert_eq!(h.state().pad.page, Some(Page::Classify));
    scroll_to_control(&mut h, REPLACE_RULES);
    assert!(h.query_by_label(&summary(2, 1)).is_some());
    tap(&mut h, REPLACE_RULES);
    let made = rules(&h, rivers);
    let river = made.iter().find(|r| r.name == "River").unwrap();
    assert_eq!(
        river.stroke().unwrap().color,
        vale_style::Color::rgb(200, 0, 0)
    );
}

#[test]
fn classify_reads_an_expression() {
    use vale_app::ui::pad::classify::{EXPRESSION, REPLACE_RULES};
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    open_classify(&mut h, "Rivers");
    scroll_to_control(&mut h, EXPRESSION);
    type_text(&mut h, EXPRESSION, "scalerank * 2");
    scroll_to_control(&mut h, "Natural breaks");
    tap(&mut h, "Natural breaks");
    scroll_to_control(&mut h, REPLACE_RULES);
    tap(&mut h, REPLACE_RULES);
    let made = rules(&h, rivers);
    assert!(made.len() >= 2);
    let first = made[0].filter.source().unwrap().text().to_owned();
    assert!(first.starts_with("(scalerank * 2) < "), "{first}");
}

#[test]
fn the_classify_form_fits_a_finger() {
    use vale_app::ui::pad::classify::{REPLACE_RULES, VARY_WIDTH};
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = pad(size);
        open_classify(&mut h, "Rivers");
        check_controls(&h, &what);
        scroll_to_control(&mut h, "scalerank");
        tap(&mut h, "scalerank");
        screenshot::save(&mut h, &format!("pad-classify-top-{}", size.0));
        scroll_to_control(&mut h, VARY_WIDTH);
        tap(&mut h, VARY_WIDTH);
        check_controls(&h, &what);
        screenshot::save(&mut h, &format!("pad-classify-{}", size.0));
        scroll_to_control(&mut h, REPLACE_RULES);
        check_controls(&h, &what);
    }
}

#[test]
fn the_style_section_adds_moves_and_deletes_rules() {
    use vale_app::ui::pad::rules::{ADD_RULE, DELETE_RULE, MOVE_DOWN, MOVE_UP};
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        let rivers = vector(&h, "Rivers");
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Rivers");
        scroll_to_control(&mut h, ADD_RULE);
        tap(&mut h, ADD_RULE);
        save_frames(&mut h);
        assert_eq!(h.state().pad.page, Some(Page::Rule(1)), "{what}");
        tap(&mut h, "Back to Rivers");
        scroll_to_control(&mut h, ADD_RULE);
        tap(&mut h, ADD_RULE);
        save_frames(&mut h);
        assert_eq!(rule_names(&h, rivers), ["Default", "Rule 1", "Rule 2"]);
        // A new rule copies the stroke of the last rule, with a new color.
        let r = rules(&h, rivers);
        let (first, last) = (r[0].stroke().unwrap(), r[2].stroke().unwrap());
        assert_eq!(first.width, last.width, "{what}");
        assert_ne!(first.color, last.color, "{what}");

        // The rule page has no move buttons. A hold and a drag move a rule.
        scroll_to_control(&mut h, DELETE_RULE);
        for name in [MOVE_UP, MOVE_DOWN] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        tap(&mut h, "Back to Rivers");
        hold_drag_rule(&mut h, "Rule 2", "Rule 1");
        save_frames(&mut h);
        assert_eq!(rule_names(&h, rivers), ["Default", "Rule 2", "Rule 1"]);
        assert!(h.state().pad.rules.list.lift.is_none(), "{what}");
        quick_tap(&mut h, "Rule 2");
        assert_eq!(h.state().pad.page, Some(Page::Rule(1)), "{what}");
        scroll_to_control(&mut h, DELETE_RULE);
        tap(&mut h, DELETE_RULE);
        save_frames(&mut h);
        assert_eq!(rule_names(&h, rivers), ["Default", "Rule 1"], "{what}");
        assert_eq!(h.state().pad.page, None, "{what}");

        tap(&mut h, "Undo");
        assert_eq!(rule_names(&h, rivers), ["Default", "Rule 2", "Rule 1"]);
        tap(&mut h, "Undo");
        assert_eq!(rule_names(&h, rivers), ["Default", "Rule 1", "Rule 2"]);
    }
}

#[test]
fn a_rule_page_sets_the_filter_and_the_scale_range() {
    use vale_app::ui::pad::filter::{NO_CONDITION, REMOVE_CONDITION, VIEWS};
    use vale_app::ui::pad::rules::{BAD_RANGE, EXPRESSION, MAX_SCALE, MIN_SCALE};
    for size in [BOARDS[1], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let rivers = vector(&h, "Rivers");
        let rule = |h: &Pad| rules(h, rivers)[0].clone();
        let filter = |h: &Pad| {
            let r = rule(h);
            r.filter.source().map(|s| s.text().to_owned())
        };
        open_rule(&mut h, "Rivers", "Default");

        assert!(h.query_by_label(NO_CONDITION).is_some(), "{what}");
        // A condition on a number: the field menu, the comparison menu, and
        // the keypad.
        add_condition(&mut h, 1, "scalerank");
        pick(&mut h, "Comparison 1", "is less than");
        check_controls(&h, &format!("{what} with a condition"));
        type_scrolled_keys(&mut h, "Value 1", "5");
        assert_eq!(filter(&h).as_deref(), Some("scalerank < 5"), "{what}");

        // A condition on a text: a value of the layer from the menu.
        add_condition(&mut h, 2, "featurecla");
        pick(&mut h, "Value 2", "River");
        let text = "scalerank < 5 and featurecla = 'River'";
        assert_eq!(filter(&h).as_deref(), Some(text), "{what}");
        assert!(rule(&h).filter.error().is_none(), "{what}");

        // A swipe to the left on a condition shows its Delete button, in
        // place of a remove button.
        assert!(
            control(&h, &format!("{REMOVE_CONDITION} 1")).is_none(),
            "{what}"
        );
        swipe_left_from_top(&mut h, "Condition 1");
        tap(&mut h, "Delete condition 1");
        let text = "featurecla = 'River'";
        assert_eq!(filter(&h).as_deref(), Some(text), "{what}");

        // Code takes any filter, and warns about a wrong one.
        scroll_to_control(&mut h, VIEWS[1]);
        tap(&mut h, VIEWS[1]);
        type_text(&mut h, EXPRESSION, "scalerank < 5 and");
        let message = rule(&h).filter.error().unwrap().short();
        assert!(h.query_by_label(&message).is_some(), "{what}");
        type_text(&mut h, EXPRESSION, "scalerank < 5");
        assert!(h.query_by_label(&message).is_none(), "{what}");

        scroll_to_control(&mut h, MIN_SCALE);
        type_scrolled_keys(&mut h, MIN_SCALE, "50000");
        assert_eq!(rule(&h).min_scale, Some(50_000.0), "{what}");
        scroll_to_control(&mut h, MAX_SCALE);
        type_scrolled_keys(&mut h, MAX_SCALE, "1000");
        assert_eq!(rule(&h).max_scale, Some(1000.0), "{what}");
        assert!(h.query_by_label(BAD_RANGE).is_some(), "{what}");
        scroll_to_control(&mut h, MAX_SCALE);
        type_scrolled_keys(&mut h, MAX_SCALE, "1000000");
        assert_eq!(rule(&h).max_scale, Some(1_000_000.0), "{what}");
        assert!(h.query_by_label(BAD_RANGE).is_none(), "{what}");
        assert!(rule(&h).in_scale(100_000.0), "{what}");
        assert!(!rule(&h).in_scale(10_000.0), "{what}");
    }
}

/// Taps the control `menu`, and then the row `choice` of its menu.
fn pick(h: &mut Pad, menu: &str, choice: &str) {
    use vale_app::ui::pad::filter::{SEARCH_FIELDS, SEARCH_VALUES};
    scroll_to_control(h, menu);
    tap(h, menu);
    // A long menu has a search field.
    for search in [SEARCH_FIELDS, SEARCH_VALUES] {
        if control(h, choice).is_none() && control(h, search).is_some() {
            type_text(h, search, choice);
        }
    }
    assert!(control(h, choice).is_some(), "no `{choice}` in `{menu}`");
    tap(h, choice);
}

/// Adds condition `n` of a filter, on field `field`.
fn add_condition(h: &mut Pad, n: usize, field: &str) {
    use vale_app::ui::pad::filter::ADD_CONDITION;
    scroll_to_control(h, ADD_CONDITION);
    tap(h, ADD_CONDITION);
    pick(h, &format!("Field {n}"), field);
}

/// Sets the filter of the first rule of layer `id`.
fn set_filter(h: &mut Pad, id: vale_store::LayerId, text: &str) {
    let entry = h.state_mut().doc.entry_mut(id).unwrap();
    entry.style.style.rules[0].filter = vale_style::expr::Filter::new(text);
    h.run_steps(2);
}

#[test]
fn match_any_writes_or() {
    use vale_app::ui::pad::filter::{ANY, MATCH};
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    open_rule(&mut h, "Rivers", "Default");
    add_condition(&mut h, 1, "scalerank");
    add_condition(&mut h, 2, "featurecla");
    let text = filter_text(&h, rivers).unwrap();
    assert!(text.contains(" and "), "{text}");
    pick(&mut h, MATCH, ANY);
    let text = filter_text(&h, rivers).unwrap();
    assert!(text.starts_with("scalerank = 0 or featurecla = "), "{text}");
    screenshot::save(&mut h, "pad-filter-conditions");
}

#[test]
fn comparison_menu_follows_field_type() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        open_rule(&mut h, "Rivers", "Default");
        add_condition(&mut h, 1, "scalerank");
        scroll_to_control(&mut h, "Comparison 1");
        tap(&mut h, "Comparison 1");
        assert!(control(&h, "is greater than").is_some(), "{what}");
        assert!(control(&h, "is between").is_some(), "{what}");
        assert!(control(&h, "contains").is_none(), "{what}");
        tap(&mut h, "Comparison 1");
        assert!(control(&h, "is greater than").is_none(), "{what}");

        pick(&mut h, "Field 1", "featurecla");
        scroll_to_control(&mut h, "Comparison 1");
        tap(&mut h, "Comparison 1");
        assert!(control(&h, "contains").is_some(), "{what}");
        assert!(control(&h, "starts with").is_some(), "{what}");
        assert!(control(&h, "is greater than").is_none(), "{what}");
    }
}

#[test]
fn text_value_menu_lists_layer_values() {
    use vale_app::ui::pad::filter::{SEARCH_VALUES, use_value};
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    open_rule(&mut h, "Rivers", "Default");
    add_condition(&mut h, 1, "featurecla");
    scroll_to_control(&mut h, "Value 1");
    tap(&mut h, "Value 1");
    assert!(control(&h, "River").is_some());
    assert!(control(&h, SEARCH_VALUES).is_some());
    // The search keeps the values that hold the text, and offers the text.
    type_text(&mut h, SEARCH_VALUES, "lake c");
    assert!(control(&h, "River").is_none());
    let typed = use_value("lake c");
    assert!(control(&h, &typed).is_some());
    tap(&mut h, &typed);
    let text = filter_text(&h, rivers);
    assert_eq!(text.as_deref(), Some("featurecla = 'lake c'"));
}

#[test]
fn add_group_nests_conditions() {
    use vale_app::ui::pad::filter::{ADD_CONDITION, ADD_GROUP, ANY_OF, REMOVE_GROUP};
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    open_rule(&mut h, "Rivers", "Default");
    add_condition(&mut h, 1, "scalerank");
    scroll_to_control(&mut h, ADD_GROUP);
    tap(&mut h, ADD_GROUP);
    assert!(h.query_by_label(ANY_OF).is_some() || control(&h, "Match 2").is_some());
    let in_group = format!("{ADD_CONDITION} 2");
    scroll_to_control(&mut h, &in_group);
    tap(&mut h, &in_group);
    pick(&mut h, "Field 2.2", "featurecla");
    let text = filter_text(&h, rivers).unwrap();
    assert!(text.starts_with("scalerank = 0 and ("), "{text}");
    assert!(text.contains(" or featurecla = "), "{text}");
    screenshot::save(&mut h, "pad-filter-group");
    // A swipe to the left deletes a condition in a group, and a swipe on
    // the group deletes the group.
    assert!(control(&h, &format!("{REMOVE_GROUP} 2")).is_none());
    swipe_left_from_top(&mut h, "Condition 2.1");
    tap(&mut h, "Delete condition 2.1");
    let text = filter_text(&h, rivers).unwrap();
    assert!(
        text.starts_with("scalerank = 0 and featurecla = "),
        "{text}"
    );
    swipe_left_from_top(&mut h, "Group 2");
    tap(&mut h, "Delete group 2");
    assert_eq!(filter_text(&h, rivers).as_deref(), Some("scalerank = 0"));
}

/// A swipe to the left on the row `name`, from near its top right corner,
/// that opens the buttons behind it. The top of a group card is its head.
fn swipe_left_from_top(h: &mut Pad, name: &str) {
    scroll_to_control(h, name);
    let rect = control(h, name).unwrap_or_else(|| panic!("no control `{name}`"));
    let from = rect.right_top() + vec2(-10.0, (rect.height() / 2.0).min(26.0));
    drag(h, from, from - vec2(120.0, 0.0), None);
}

#[test]
fn filter_shows_match_count() {
    use vale_app::ui::expr_help::count_matches;
    use vale_app::ui::pad::filter::matches_text;
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    let layer = h.state().doc.layer(rivers).unwrap();
    let first = layer.features[0].attributes["scalerank"].label().unwrap();
    let text = format!("scalerank = {first}");
    let n = count_matches(layer, h.state().doc.project.world.radius_km, None, &text).unwrap();
    let m = layer.features.len();
    assert!(n > 0 && n <= m);
    set_filter(&mut h, rivers, &text);
    open_rule(&mut h, "Rivers", "Default");
    scroll_to(&mut h, &matches_text(n, m));
    assert!(h.query_by_label(&matches_text(n, m)).is_some());
}

#[test]
fn code_only_filter_opens_in_code() {
    use vale_app::ui::pad::filter::{ADD_CONDITION, CODE_ROW, VIEWS};
    use vale_app::ui::pad::rules::EXPRESSION;
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    set_filter(&mut h, rivers, "upper(name) = 'X'");
    open_rule(&mut h, "Rivers", "Default");
    scroll_to_control(&mut h, EXPRESSION);
    assert!(control(&h, EXPRESSION).is_some());
    assert!(control(&h, ADD_CONDITION).is_none());
    // In Blocks, the text that is not a condition is a row that opens Code.
    tap(&mut h, VIEWS[0]);
    set_filter(&mut h, rivers, "scalerank < 5 and upper(name) = 'X'");
    let row = format!("{CODE_ROW} 2");
    scroll_to_control(&mut h, &row);
    tap(&mut h, &row);
    assert!(control(&h, EXPRESSION).is_some());
}

#[test]
fn a_filter_rule_on_area_takes_a_unit() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let land = vector(&h, "Land");
        open_rule(&mut h, "Land", "Default");
        add_condition(&mut h, 1, "Area");
        assert!(control(&h, "Unit 1").is_some(), "{what}");
        check_controls(&h, &format!("{what} with a measure"));
        pick(&mut h, "Comparison 1", "is greater than");
        pick(&mut h, "Unit 1", "mi²");
        type_scrolled_keys(&mut h, "Value 1", "10000");
        let text = filter_text(&h, land);
        assert_eq!(text.as_deref(), Some("area('mi2') > 10000"), "{what}");
        screenshot::save(&mut h, &format!("pad-filter-measure-{}", size.0));
    }
}

#[test]
fn a_line_layer_offers_length_not_area() {
    use vale_app::ui::pad::filter::{ADD_CONDITION, SEARCH_FIELDS};
    for (word, shown) in [("Area", false), ("Perimeter", false), ("Length", true)] {
        let mut h = pad(BOARDS[0]);
        let rivers = vector(&h, "Rivers");
        open_rule(&mut h, "Rivers", "Default");
        scroll_to_control(&mut h, ADD_CONDITION);
        tap(&mut h, ADD_CONDITION);
        scroll_to_control(&mut h, "Field 1");
        tap(&mut h, "Field 1");
        type_text(&mut h, SEARCH_FIELDS, word);
        assert_eq!(control(&h, word).is_some(), shown, "{word}");
        if shown {
            tap(&mut h, word);
            let text = filter_text(&h, rivers);
            assert_eq!(text.as_deref(), Some("line_length('km') = 0"));
        }
    }
}

#[test]
fn a_measure_filter_opens_in_blocks() {
    use vale_app::ui::pad::filter::CODE_ROW;
    let mut h = pad(BOARDS[0]);
    let land = vector(&h, "Land");
    set_filter(&mut h, land, "area('mi2') > 10000 and @vertices >= 5");
    open_rule(&mut h, "Land", "Default");
    scroll_to_control(&mut h, "Unit 1");
    assert!(control(&h, "Unit 1").is_some());
    assert!(control(&h, "Field 2").is_some());
    assert!(control(&h, "Unit 2").is_none());
    assert!(control(&h, &format!("{CODE_ROW} 1")).is_none());
    assert!(control(&h, &format!("{CODE_ROW} 2")).is_none());
    // The unit menu changes only the unit.
    pick(&mut h, "Unit 1", "ha");
    let text = filter_text(&h, land);
    assert_eq!(
        text.as_deref(),
        Some("area('ha') > 10000 and @vertices >= 5")
    );
}

#[test]
fn the_raster_heading_lists_the_raster_layers_of_the_project() {
    use vale_app::ui::pad::filter::{ADD_CONDITION, SEARCH_FIELDS};
    let mut h = pad(BOARDS[0]);
    let places = vector(&h, "Places");
    open_rule(&mut h, "Places", "Default");
    scroll_to_control(&mut h, ADD_CONDITION);
    tap(&mut h, ADD_CONDITION);
    scroll_to_control(&mut h, "Field 1");
    tap(&mut h, "Field 1");
    type_text(&mut h, SEARCH_FIELDS, "Hei");
    assert!(control(&h, "Height").is_some());
    tap(&mut h, "Height");
    // A point layer has no Stat menu.
    assert!(control(&h, "Stat 1").is_none());
    pick(&mut h, "Comparison 1", "is greater than");
    type_scrolled_keys(&mut h, "Value 1", "3000");
    let text = filter_text(&h, places);
    assert_eq!(text.as_deref(), Some("raster('Height') > 3000"));
}

#[test]
fn a_filter_rule_on_a_raster_layer_takes_a_stat_on_a_polygon_layer() {
    let mut h = pad(BOARDS[0]);
    let land = vector(&h, "Land");
    open_rule(&mut h, "Land", "Default");
    add_condition(&mut h, 1, "Height");
    assert!(control(&h, "Stat 1").is_some());
    check_controls(&h, "with a raster value");
    pick(&mut h, "Stat 1", "Max");
    let text = filter_text(&h, land);
    assert_eq!(text.as_deref(), Some("raster('Height', 'max') = 0"));
    screenshot::save(&mut h, "pad-filter-raster");
}

#[test]
fn the_pad_expression_field_warns_of_an_unknown_raster_layer() {
    use vale_app::ui::expr_help::no_raster;
    use vale_app::ui::pad::filter::VIEWS;
    use vale_app::ui::pad::rules::EXPRESSION;
    let mut h = pad(BOARDS[0]);
    open_rule(&mut h, "Places", "Default");
    scroll_to_control(&mut h, VIEWS[1]);
    tap(&mut h, VIEWS[1]);
    scroll_to_control(&mut h, EXPRESSION);
    type_text(&mut h, EXPRESSION, "raster('Heat') > 3000");
    let warning = no_raster("Heat");
    assert_eq!(warning, "No raster layer is named 'Heat'.");
    assert!(h.query_by_label(&warning).is_some());
    type_text(&mut h, EXPRESSION, "raster('Height') > 3000");
    assert!(h.query_by_label(&warning).is_none());
}

#[test]
fn the_pad_expression_field_shows_the_raster_value_of_a_feature() {
    use vale_app::ui::expr_help::{MATCHES, NO_MATCH};
    use vale_app::ui::pad::filter::VIEWS;
    use vale_app::ui::pad::rules::EXPRESSION;
    let mut h = pad(BOARDS[0]);
    open_rule(&mut h, "Places", "Default");
    scroll_to_control(&mut h, VIEWS[1]);
    tap(&mut h, VIEWS[1]);
    scroll_to_control(&mut h, EXPRESSION);
    type_text(&mut h, EXPRESSION, "raster('Height') > -1000000");
    h.run_steps(4);
    assert!(h.query_by_label(MATCHES).is_some());
    type_text(&mut h, EXPRESSION, "raster('Height') < -1000000");
    h.run_steps(4);
    assert!(h.query_by_label(NO_MATCH).is_some());
}

/// The text of the filter of the first rule of a layer.
fn filter_text(h: &Pad, id: vale_store::LayerId) -> Option<String> {
    let rule = rules(h, id)[0].clone();
    rule.filter.source().map(|s| s.text().to_owned())
}

#[test]
fn the_line_of_an_expression_field_shows_the_result_or_the_error() {
    use vale_app::ui::expr_help::{MATCHES, NO_MATCH};
    use vale_app::ui::pad::filter::VIEWS;
    use vale_app::ui::pad::rules::EXPRESSION;
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    let layer = h.state().doc.layer(rivers).unwrap();
    let rank = |i: usize| layer.features[i].attributes["scalerank"].clone();
    let first = rank(0);
    let other = (1..layer.features.len())
        .find(|&i| rank(i) != first)
        .unwrap();
    let other = FeatureRef {
        layer: rivers,
        uuid: layer.features[other].uuid(),
    };
    let first = first.label().unwrap();
    open_rule(&mut h, "Rivers", "Default");
    scroll_to_control(&mut h, VIEWS[1]);
    tap(&mut h, VIEWS[1]);
    scroll_to_control(&mut h, EXPRESSION);

    // With no selection, the line shows the result for the first feature.
    type_text(&mut h, EXPRESSION, &format!("scalerank = {first}"));
    assert!(h.query_by_label(MATCHES).is_some());
    // The selected feature of the layer comes first.
    h.state_mut().feature_selection = vec![other];
    h.run_steps(2);
    assert!(h.query_by_label(NO_MATCH).is_some());
    assert!(h.query_by_label(MATCHES).is_none());

    type_text(&mut h, EXPRESSION, "shout(name)");
    assert!(h.query_by_label("Unknown function 'shout'.").is_some());
    assert!(h.query_by_label(NO_MATCH).is_none());
}

#[test]
fn a_rule_page_sets_the_stroke_and_the_fill() {
    use vale_app::ui::pad::rules::{FILL, FILL_COLOR, STROKE_COLOR, STROKE_WIDTH};
    use vale_style::Color;
    for size in [BOARDS[1], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let land = vector(&h, "Land");
        let rule = |h: &Pad| rules(h, land)[0].clone();
        open_rule(&mut h, "Land", "Default");

        scroll_to_control(&mut h, STROKE_COLOR);
        tap(&mut h, STROKE_COLOR);
        let hex = format!("{STROKE_COLOR} hex");
        scroll_to_control(&mut h, &hex);
        type_scrolled_keys(&mut h, &hex, "C04020");
        let stroke = rule(&h).stroke().unwrap();
        assert_eq!(stroke.color, Color::rgb(0xc0, 0x40, 0x20), "{what}");
        close_picker(&mut h);

        // The width is in twentieths of a point.
        scrolled_step(&mut h, STROKE_WIDTH, true);
        let width = rule(&h).stroke().unwrap().width;
        assert!(width > stroke.width, "{what}: {width}");
        assert!(
            (width * 20.0 - (width * 20.0).round()).abs() < 1e-9,
            "{what}: {width}"
        );

        scroll_to_control(&mut h, FILL_COLOR);
        tap(&mut h, FILL_COLOR);
        assert!(control(&h, &hex).is_none(), "{what}");
        let hex = format!("{FILL_COLOR} hex");
        scroll_to_control(&mut h, &hex);
        type_scrolled_keys(&mut h, &hex, "E0F0A0");
        assert_eq!(
            rule(&h).fill(),
            Some(Color::rgb(0xe0, 0xf0, 0xa0)),
            "{what}"
        );
        close_picker(&mut h);

        scroll_to_control(&mut h, FILL);
        tap(&mut h, FILL);
        assert_eq!(rule(&h).fill(), None, "{what}");
        assert!(control(&h, FILL_COLOR).is_none(), "{what}");
        tap(&mut h, FILL);
        assert!(rule(&h).fill().is_some(), "{what}");
    }
}

#[test]
fn no_color_row_opens_a_picker_between_its_rows() {
    use vale_app::ui::pad::rules::{FILL_COLOR, STROKE_COLOR, STROKE_WIDTH};
    let hue = format!("{STROKE_COLOR} hue");
    for size in [BOARDS[1], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        open_rule(&mut h, "Land", "Default");
        scroll_to_control(&mut h, STROKE_COLOR);
        let rows = [STROKE_COLOR, STROKE_WIDTH, FILL_COLOR].map(|name| control(&h, name));
        tap(&mut h, STROKE_COLOR);
        assert!(control(&h, &hue).is_some(), "{what}");
        let compact = h.state().pad.rects.unwrap().class == WidthClass::Compact;
        for (name, rect) in [STROKE_COLOR, STROKE_WIDTH, FILL_COLOR].iter().zip(rows) {
            match compact {
                // The page takes the place of all the rows of the rule.
                true => assert!(control(&h, name).is_none(), "{what}: {name}"),
                // The card beside the dock does not move a row.
                false => assert_eq!(control(&h, name), rect, "{what}: {name}"),
            }
        }
        close_picker(&mut h);
        assert!(control(&h, &hue).is_none(), "{what}");
        assert!(control(&h, STROKE_COLOR).is_some(), "{what}");
    }
    // The page of a band takes the place of all the groups of its card.
    use vale_app::ui::pad::raster::{self, BAND_NAME, LINE, STOP_VALUE};
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    open_stops(&mut h);
    let index = h.state().globe.map.bands.sea().unwrap() + 2;
    show_stop(&mut h, index);
    tap_handle(&mut h, index);
    tap(&mut h, raster::FILL_COLOR);
    assert!(control(&h, &format!("{} hue", raster::FILL_COLOR)).is_some());
    for name in [BAND_NAME, STOP_VALUE, raster::FILL_COLOR, LINE] {
        assert!(control(&h, name).is_none(), "{name}");
    }
}

#[test]
fn the_band_card_shows_the_picker_page_in_place_of_its_groups() {
    use vale_app::ui::pad::raster::{BAND_NAME, CUSTOM, FILL_COLOR, LINE, LINE_COLOR};
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    open_stops(&mut h);
    let index = h.state().globe.map.bands.sea().unwrap() + 2;
    show_stop(&mut h, index);
    tap_handle(&mut h, index);
    tap(&mut h, LINE);
    tap(&mut h, CUSTOM);
    let card = |h: &Pad| h.state().pad.style.card.unwrap();
    let row = band_rect(&h, index).center().y;
    let groups = card(&h);
    assert!(groups.top() < row && row < groups.bottom(), "{groups:?}");
    for color in [FILL_COLOR, LINE_COLOR] {
        tap(&mut h, color);
        h.run_steps(30);
        assert!(control(&h, BAND_NAME).is_none(), "{color}");
        assert!(control(&h, &format!("{color} shade")).is_some(), "{color}");
        assert!(control(&h, "Back to Band").is_some(), "{color}");
        let page = card(&h);
        assert_ne!(page.height(), groups.height(), "{color}");
        // The card stays at the row of the band.
        assert!(page.top() < row && row < page.bottom(), "{color}: {page:?}");
        assert_eq!(page.right(), groups.right(), "{color}");
        check_controls(&h, &format!("the picker page of {color} in the band card"));
        close_picker(&mut h);
        h.run_steps(30);
        assert!(control(&h, BAND_NAME).is_some(), "{color}");
        assert!(control(&h, &format!("{color} shade")).is_none(), "{color}");
        assert_eq!(card(&h), groups, "{color}");
    }
}

#[test]
fn the_band_card_opens_on_its_groups() {
    use vale_app::ui::pad::raster::{BAND_NAME, FILL_COLOR};
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    open_stops(&mut h);
    let index = h.state().globe.map.bands.sea().unwrap() + 2;
    show_stop(&mut h, index);
    tap_handle(&mut h, index);
    tap(&mut h, FILL_COLOR);
    assert!(control(&h, &format!("{FILL_COLOR} shade")).is_some());
    tap_handle(&mut h, index + 1);
    assert_eq!(
        h.state().globe.preview.selected.map(|s| s.1),
        Some(index + 1)
    );
    assert!(control(&h, BAND_NAME).is_some());
    assert!(control(&h, &format!("{FILL_COLOR} shade")).is_none());
    assert!(h.state().pad.color_page.open.is_none());
}

#[test]
fn the_opacity_strip_sets_the_alpha_of_a_fill() {
    use vale_app::ui::pad::rules::FILL_COLOR;
    let mut h = pad(BOARDS[1]);
    let land = vector(&h, "Land");
    let fill = |h: &Pad| rules(h, land)[0].fill().unwrap();
    open_rule(&mut h, "Land", "Default");
    scroll_to_control(&mut h, FILL_COLOR);
    tap(&mut h, FILL_COLOR);
    let before = fill(&h);
    assert_eq!(before.a, 255);
    let strip = format!("{FILL_COLOR} opacity");
    scroll_to_control(&mut h, &strip);
    let rect = control(&h, &strip).unwrap();
    // The center of the knob stays 15 points from each end of the strip.
    let quarter = rect.left() + 15.0 + (rect.width() - 30.0) / 4.0;
    finger_tap(&mut h, pos2(quarter, rect.center().y));
    let after = fill(&h);
    assert!((i32::from(after.a) - 64).abs() <= 2, "{after:?}");
    assert_eq!((after.r, after.g, after.b), (before.r, before.g, before.b));
    // The hue strip keeps the alpha.
    let hue = control(&h, &format!("{FILL_COLOR} hue")).unwrap();
    finger_tap(&mut h, pos2(hue.left() + hue.width() / 3.0, hue.center().y));
    let hued = fill(&h);
    assert_ne!((hued.r, hued.g, hued.b), (after.r, after.g, after.b));
    assert_eq!(hued.a, after.a);
    screenshot::save(&mut h, "pad-color-opacity");
}

#[test]
fn the_hex_field_of_a_color_with_alpha_takes_eight_digits() {
    let _clipboard = one_clipboard_test();
    use vale_app::ui::pad::rules::STROKE_COLOR;
    use vale_app::ui::pad::widgets::COPY;
    use vale_style::Color;
    let mut h = pad(BOARDS[1]);
    let land = vector(&h, "Land");
    let stroke = |h: &Pad| rules(h, land)[0].stroke().unwrap().color;
    open_rule(&mut h, "Land", "Default");
    scroll_to_control(&mut h, STROKE_COLOR);
    tap(&mut h, STROKE_COLOR);
    let hex = format!("{STROKE_COLOR} hex");
    let shown = |h: &mut Pad| {
        scroll_to_control(h, &hex);
        long_press(h, &hex);
        tap(h, COPY);
        vale_app::clipboard::get()
    };
    type_scrolled_keys(&mut h, &hex, "C0402080");
    assert_eq!(stroke(&h), Color::rgba(0xc0, 0x40, 0x20, 0x80));
    // The field shows the code with its alpha.
    assert_eq!(shown(&mut h).as_deref(), Some("C0402080"));
    // Six digits give an opaque color, and the field shows six digits.
    type_scrolled_keys(&mut h, &hex, "102030");
    assert_eq!(stroke(&h), Color::rgb(0x10, 0x20, 0x30));
    assert_eq!(shown(&mut h).as_deref(), Some("102030"));
}

#[test]
fn the_width_stepper_of_a_rule_goes_through_the_series_and_takes_a_typed_width() {
    use vale_app::ui::pad::rules::STROKE_WIDTH;
    let mut h = pad(BOARDS[1]);
    let rivers = vector(&h, "Rivers");
    let width = |h: &Pad| rules(h, rivers)[0].stroke().unwrap().width;
    let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
    open_rule(&mut h, "Rivers", "Default");
    set_number(&mut h, STROKE_WIDTH, "1.5");
    assert!(near(width(&h), 1.5), "{}", width(&h));
    // The buttons go through 1, 2, 5, 10, and so on.
    scrolled_step(&mut h, STROKE_WIDTH, true);
    assert!(near(width(&h), 2.0), "{}", width(&h));
    scrolled_step(&mut h, STROKE_WIDTH, true);
    assert!(near(width(&h), 5.0), "{}", width(&h));
    scrolled_step(&mut h, STROKE_WIDTH, false);
    assert!(near(width(&h), 2.0), "{}", width(&h));
    // A typed width takes the nearest twentieth of a point inside the range.
    set_number(&mut h, STROKE_WIDTH, "3.33");
    assert!(near(width(&h), 3.35), "{}", width(&h));
    set_number(&mut h, STROKE_WIDTH, "50");
    assert!(near(width(&h), 20.0), "{}", width(&h));
}

#[test]
fn a_width_drag_and_a_color_drag_redraw_and_are_one_undo_step_each() {
    use vale_app::ui::pad::rules::{STROKE_COLOR, STROKE_WIDTH};
    let size = BOARDS[1];
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(size, dir.path());
    let rivers = vector(&h, "Rivers");
    let stroke = |h: &Pad| rules(h, rivers)[0].stroke().unwrap();
    let before = stroke(&h);
    open_rule(&mut h, "Rivers", "Default");
    save_frames(&mut h);
    let saved = saves(&h);

    // A tap on the plus button of the width changes the style that the map
    // draws, and it saves once.
    scrolled_step(&mut h, STROKE_WIDTH, true);
    save_frames(&mut h);
    let width = stroke(&h).width;
    assert!(width > before.width, "{width}");
    assert_eq!(saves(&h), saved + 1);

    // Each step of a drag changes the style that the map draws, and the
    // drag saves once.
    let held = |h: &mut Pad, name: &str, from: f32, to: f32, value: &dyn Fn(&Pad) -> f64| {
        let rect = control(h, name).unwrap();
        let y = rect.center().y;
        let (from, to) = (pos2(rect.left() + from, y), pos2(rect.left() + to, y));
        touch(h, egui::TouchPhase::Start, from, None);
        step_and_save(h, true);
        let mut values = vec![value(h)];
        for i in 1..=6 {
            let at = from.lerp(to, i as f32 / 6.0);
            touch(h, egui::TouchPhase::Move, at, None);
            step_and_save(h, true);
            values.push(value(h));
        }
        touch(h, egui::TouchPhase::End, to, None);
        save_frames(h);
        values.dedup();
        values
    };
    scroll_to_control(&mut h, STROKE_COLOR);
    tap(&mut h, STROKE_COLOR);
    let shade = format!("{STROKE_COLOR} shade");
    scroll_to_control(&mut h, &shade);
    save_frames(&mut h);
    let saved = saves(&h);
    let rect = control(&h, &shade).unwrap();
    let reds = held(&mut h, &shade, 10.0, rect.width() - 10.0, &|h| {
        f64::from(stroke(h).color.r) + 256.0 * f64::from(stroke(h).color.g)
    });
    assert!(reds.len() >= 4, "{reds:?}");
    assert_eq!(saves(&h), saved + 1);

    tap(&mut h, "Undo");
    assert_eq!(stroke(&h).width, width);
    tap(&mut h, "Undo");
    assert_eq!(stroke(&h), before);
}

#[test]
fn a_rule_page_sets_the_line_type_the_dashes_and_the_taper() {
    use vale_app::ui::pad::rules::{
        BRUSH, DASH_DOT, DASHED, FLAT, LENGTHS, LINE, PATTERN, SOLID, STROKE_WIDTH, TAPER,
        TAPER_START,
    };
    use vale_style::{DashPattern, StrokeKind};
    for size in [BOARDS[1], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let rivers = vector(&h, "Rivers");
        let kind = |h: &Pad| rules(h, rivers)[0].stroke().unwrap().kind;
        open_rule(&mut h, "Rivers", "Default");
        assert_eq!(kind(&h), StrokeKind::Solid, "{what}");
        assert!(control(&h, LENGTHS).is_none(), "{what}");

        scroll_to_control(&mut h, DASHED);
        tap(&mut h, DASHED);
        assert_eq!(kind(&h), StrokeKind::dashed(), "{what}");
        // The field takes a sequence of lengths.
        scroll_to_control(&mut h, LENGTHS);
        type_text(&mut h, LENGTHS, "5, 1 0 1");
        let StrokeKind::Dashed(p) = kind(&h) else {
            panic!("{what}: {:?}", kind(&h));
        };
        assert_eq!(p.lengths(), &[5.0, 1.0, 0.0, 1.0], "{what}");
        assert_eq!(p.preset(), None, "{what}");
        // A text that is not a pattern changes nothing.
        type_text(&mut h, LENGTHS, "5 0");
        assert_eq!(kind(&h), StrokeKind::Dashed(p), "{what}");

        // The Pattern page picks a preset.
        scroll_to_control(&mut h, PATTERN);
        tap(&mut h, PATTERN);
        assert_eq!(
            h.state().pad.page,
            Some(Page::DashPattern(Some(0))),
            "{what}"
        );
        screenshot::save(&mut h, &format!("pad-dash-pattern-{}", size.0));
        tap(&mut h, DASH_DOT);
        assert_eq!(
            kind(&h),
            StrokeKind::Dashed(DashPattern::DASH_DOT),
            "{what}"
        );
        tap(&mut h, "Back to Default");
        assert_eq!(h.state().pad.page, Some(Page::Rule(0)), "{what}");
        scroll_to_control(&mut h, LENGTHS);
        screenshot::save(&mut h, &format!("pad-dash-dot-{}", size.0));
        scroll_to_control(&mut h, FLAT);
        tap(&mut h, FLAT);
        let StrokeKind::Dashed(p) = kind(&h) else {
            panic!("{what}: {:?}", kind(&h));
        };
        assert!(!p.round, "{what}");

        scroll_to_control(&mut h, TAPER);
        tap(&mut h, TAPER);
        assert_eq!(kind(&h), StrokeKind::taper(), "{what}");
        assert!(control(&h, LENGTHS).is_none(), "{what}");
        drag_right(&mut h, TAPER_START);
        let StrokeKind::Taper { start } = kind(&h) else {
            panic!("{what}: {:?}", kind(&h));
        };
        assert!(
            start > StrokeKind::TAPER_START && start <= 1.0,
            "{what}: {start}"
        );
        check_controls(&h, &format!("{what} with a taper"));
        screenshot::save(&mut h, &format!("pad-line-{}", size.0));

        scroll_to_control(&mut h, BRUSH);
        tap(&mut h, BRUSH);
        assert_eq!(kind(&h), StrokeKind::Brush, "{what}");
        assert!(control(&h, TAPER_START).is_none(), "{what}");
        tap(&mut h, SOLID);
        assert_eq!(kind(&h), StrokeKind::Solid, "{what}");
    }

    // A polygon outline has no taper.
    let mut h = pad(BOARDS[1]);
    open_rule(&mut h, "Land", "Default");
    scroll_to_control(&mut h, DASHED);
    assert!(control(&h, DASHED).is_some());
    assert!(control(&h, TAPER).is_none());

    // A marker has no line type.
    let mut h = pad(BOARDS[1]);
    open_rule(&mut h, "Places", "Default");
    let width = format!("{STROKE_WIDTH} value");
    scroll_to_control(&mut h, &width);
    assert!(control(&h, &width).is_some());
    assert!(control(&h, LINE).is_none());
}

/// The test symbols that the symbol tests add to the project.
const TEST_SYMBOLS: [&str; 5] = ["city", "pine", "castle", "tree", "mountain"];

/// Adds the test symbols to the project of the harness.
fn add_test_symbols(h: &mut Pad) {
    common::add_symbols(&mut h.state_mut().doc, &TEST_SYMBOLS);
    h.run_steps(2);
}

/// Makes sure that each tile of a symbol and the "Add symbol…" button are at
/// least the touch size.
fn check_tiles(h: &Pad, what: &str) {
    use vale_app::ui::pad::geometry::TOUCH;
    use vale_app::ui::pad::rules::ADD_SYMBOL;
    for name in TEST_SYMBOLS.iter().chain([&ADD_SYMBOL]) {
        if let Some(tile) = control(h, name) {
            assert!(
                tile.width() >= TOUCH && tile.height() >= TOUCH,
                "{what}: {name} {tile:?}"
            );
        }
    }
}

#[test]
fn a_finger_sets_the_shape_and_the_hatch_of_a_marker() {
    use vale_app::ui::pad::furniture::LINE_COLOR;
    use vale_app::ui::pad::rules::{COLOR, FILL, MARKER_SHAPE, SPACING};
    use vale_style::MarkerShape;
    for size in [BOARDS[1], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let places = vector(&h, "Places");
        let rule = |h: &Pad| rules(h, places)[0].clone();
        open_rule(&mut h, "Places", "Default");
        sheet_up(&mut h);
        assert_eq!(rule(&h).marker_shape(), Some(MarkerShape::Circle), "{what}");

        scroll_to_control(&mut h, MARKER_SHAPE);
        tap(&mut h, MARKER_SHAPE);
        assert_eq!(h.state().pad.page, Some(Page::MarkerShape(0)), "{what}");
        check_controls(&h, &format!("{what} on the shape page"));
        tap(&mut h, "Diamond");
        assert_eq!(
            rule(&h).marker_shape(),
            Some(MarkerShape::Diamond),
            "{what}"
        );
        tap(&mut h, "Back to Default");
        assert_eq!(h.state().pad.page, Some(Page::Rule(0)), "{what}");

        scroll_to_control(&mut h, FILL);
        tap(&mut h, FILL);
        assert_eq!(h.state().pad.page, Some(Page::MarkerFill(0)), "{what}");
        assert!(control(&h, COLOR).is_some(), "{what}");
        assert!(control(&h, SPACING).is_none(), "{what}");
        tap(&mut h, "Cross-hatch");
        let hatch = rule(&h)
            .marker_hatch()
            .unwrap_or_else(|| panic!("{what}: no hatch"));
        assert!(hatch.cross, "{what}");
        assert!(rule(&h).fill().is_some(), "{what}");
        assert!(control(&h, COLOR).is_none(), "{what}");
        assert!(control(&h, LINE_COLOR).is_some(), "{what}");
        check_controls(&h, &format!("{what} on the fill page"));
        let before = hatch.spacing;
        scrolled_step(&mut h, SPACING, true);
        let after = rule(&h).marker_hatch().unwrap().spacing;
        assert!(after > before, "{what}: {before} {after}");

        tap(&mut h, "None");
        assert!(rule(&h).fill().is_none() && rule(&h).marker_hatch().is_none());
        assert!(control(&h, LINE_COLOR).is_none(), "{what}");
        tap(&mut h, "Solid");
        assert!(rule(&h).fill().is_some() && rule(&h).marker_hatch().is_none());
    }
}

#[test]
fn a_rule_page_sets_a_point_symbol() {
    use vale_app::ui::pad::rules::{
        FILL, NO_FIELD, ROTATION, SHAPE, SIZE, SIZE_FIELD, STROKE, SVG_SYMBOL, SYMBOL, TINT,
        TINT_COLOR,
    };
    use vale_style::Symbolizer;
    for size in [BOARDS[1], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        add_test_symbols(&mut h);
        let places = vector(&h, "Places");
        let symbol = |h: &Pad| rules(h, places)[0].symbol().cloned();
        open_rule(&mut h, "Places", "Default");
        assert!(symbol(&h).is_none(), "{what}");
        assert!(control(&h, SYMBOL).is_none(), "{what}");

        // "SVG symbol" opens the symbol page, and the rule changes after a pick.
        scroll_to_control(&mut h, SVG_SYMBOL);
        tap(&mut h, SVG_SYMBOL);
        assert_eq!(h.state().pad.page, Some(Page::Symbols(0)), "{what}");
        assert!(symbol(&h).is_none(), "{what}");
        check_tiles(&h, &what);
        check_controls(&h, &format!("{what} with the symbols"));
        tap(&mut h, "pine");
        assert_eq!(h.state().pad.page, Some(Page::Rule(0)), "{what}");
        let s = symbol(&h).unwrap_or_else(|| panic!("{what}: no symbol"));
        assert_eq!(s.symbol, "pine", "{what}");
        assert_eq!(s.size.fallback, 12.0, "{what}");
        assert!(s.tint.is_none(), "{what}");
        // The symbol takes the place of the circle, with its stroke and its fill.
        let r = &rules(&h, places)[0];
        assert!(
            !r.symbolizers
                .iter()
                .any(|s| matches!(s, Symbolizer::Marker { .. })),
            "{what}"
        );
        assert!(control(&h, STROKE).is_none() && control(&h, FILL).is_none());

        // The Symbol row opens the page again, and a tile picks another symbol.
        scroll_to_control(&mut h, SYMBOL);
        tap(&mut h, SYMBOL);
        assert_eq!(h.state().pad.page, Some(Page::Symbols(0)), "{what}");
        screenshot::save(&mut h, &format!("pad-symbols-{}", size.0));
        tap(&mut h, "castle");
        assert_eq!(h.state().pad.page, Some(Page::Rule(0)), "{what}");
        assert_eq!(symbol(&h).unwrap().symbol, "castle", "{what}");

        set_number(&mut h, SIZE, "40.4");
        let s = symbol(&h).unwrap();
        let points = s.size.fallback;
        assert!((points - 40.4).abs() < 1e-9, "{what}: {points}");

        // A tap at the right of the dial turns the symbol to the east.
        scroll_to_control(&mut h, ROTATION);
        // The dial is round, so the whole dial shows when it is as high as
        // it is wide.
        for _ in 0..4 {
            let dial = control(&h, ROTATION).unwrap();
            let hidden = dial.width() - dial.height();
            if hidden < 1.0 {
                break;
            }
            let card = panel(&h, Panel::Layers).unwrap();
            let from = pos2(card.left() + 6.0, card.top() + 112.0);
            drag(&mut h, from, from + vec2(0.0, hidden + 20.0), None);
        }
        let dial = control(&h, ROTATION).unwrap();
        assert_eq!(dial.width(), dial.height(), "{what}");
        let at = pos2(dial.right() - 12.0, dial.center().y);
        touch(&mut h, egui::TouchPhase::Start, at, None);
        h.step();
        touch(&mut h, egui::TouchPhase::End, at, None);
        h.run_steps(3);
        assert_eq!(symbol(&h).unwrap().rotation.fallback, 90.0, "{what}");

        scroll_to_control(&mut h, SIZE_FIELD);
        tap(&mut h, SIZE_FIELD);
        scroll_to_control(&mut h, "pop_max");
        check_controls(&h, &format!("{what} with the fields"));
        tap(&mut h, "pop_max");
        let s = symbol(&h).unwrap();
        assert_eq!(s.size.source().map(|s| s.text()), Some("pop_max"), "{what}");
        assert_eq!(s.size.fallback, points, "{what}");
        assert!(s.rotation.is_constant(), "{what}");
        assert!(control(&h, "pop_max").is_none(), "{what}");
        scroll_to_control(&mut h, SIZE_FIELD);
        tap(&mut h, SIZE_FIELD);
        scroll_to_control(&mut h, NO_FIELD);
        tap(&mut h, NO_FIELD);
        assert!(symbol(&h).unwrap().size.is_constant(), "{what}");

        // The tint switch turns the tint on and off.
        scroll_to_control(&mut h, TINT);
        assert!(control(&h, TINT_COLOR).is_none(), "{what}");
        tap(&mut h, TINT);
        assert!(symbol(&h).unwrap().tint.is_some(), "{what}");
        assert!(control(&h, TINT_COLOR).is_some(), "{what}");
        tap(&mut h, TINT);
        assert!(symbol(&h).unwrap().tint.is_none(), "{what}");
        check_controls(&h, &what);
        scroll_to_control(&mut h, SYMBOL);
        screenshot::save(&mut h, &format!("pad-symbol-{}", size.0));

        scroll_to_control(&mut h, SHAPE);
        tap(&mut h, SHAPE);
        assert!(symbol(&h).is_none(), "{what}");
        assert!(rules(&h, places)[0].fill().is_some(), "{what}");
    }
}

#[test]
fn the_symbol_page_of_an_empty_library_adds_an_svg_file() {
    use vale_app::ui::pad::geometry::TOUCH;
    use vale_app::ui::pad::rules::{ADD_SYMBOL, NO_SYMBOLS, SVG_SYMBOL, SYMBOL};
    let dir = tempfile::tempdir().unwrap();
    for size in [BOARDS[1], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let places = vector(&h, "Places");
        let symbol = |h: &Pad| rules(h, places)[0].symbol().cloned();
        open_rule(&mut h, "Places", "Default");
        scroll_to_control(&mut h, SVG_SYMBOL);
        tap(&mut h, SVG_SYMBOL);
        assert_eq!(h.state().pad.page, Some(Page::Symbols(0)), "{what}");
        assert!(h.query_by_label(NO_SYMBOLS).is_some(), "{what}");
        let button = control(&h, ADD_SYMBOL).unwrap_or_else(|| panic!("{what}: no button"));
        assert!(button.height() >= TOUCH, "{what}: {button:?}");
        let card = panel(&h, Panel::Layers).unwrap();
        assert!(
            button.left() >= card.left() + 8.0 && button.right() <= card.right() - 8.0,
            "{what}: {button:?} {card:?}"
        );
        check_controls(&h, &format!("{what} with no symbols"));
        screenshot::save(&mut h, &format!("pad-symbols-empty-{}", size.0));
        tap(&mut h, ADD_SYMBOL);
        assert!(
            h.state().actions.contains(&Action::AddSymbolDialog),
            "{what}"
        );
        assert!(symbol(&h).is_none(), "{what}");

        // The file that the user picks shows as a tile, with a note.
        let file = dir.path().join("tree.svg");
        std::fs::write(&file, common::svg("tree")).unwrap();
        h.state_mut().run_action(Action::AddSymbol(file));
        h.run_steps(3);
        assert!(h.query_by_label("Added symbol tree").is_some(), "{what}");
        assert!(h.query_by_label(NO_SYMBOLS).is_none(), "{what}");
        assert!(control(&h, "tree").is_some(), "{what}");
        assert!(symbol(&h).is_none(), "{what}");

        // The back button keeps the circle.
        tap(&mut h, "Back to Default");
        assert_eq!(h.state().pad.page, Some(Page::Rule(0)), "{what}");
        assert!(symbol(&h).is_none(), "{what}");
        assert!(control(&h, SYMBOL).is_none(), "{what}");
    }
}

#[test]
fn a_circle_size_step_is_one_undo_step() {
    use vale_app::ui::pad::rules::{CIRCLE_SIZES, SIZE};
    use vale_style::Symbolizer;
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[1], dir.path());
    let places = vector(&h, "Places");
    let radius = |h: &Pad| {
        rules(h, places)[0]
            .symbolizers
            .iter()
            .find_map(|s| match s {
                Symbolizer::Marker { radius, .. } => Some(radius.fallback),
                _ => None,
            })
    };
    let before = radius(&h).unwrap();
    open_rule(&mut h, "Places", "Default");
    save_frames(&mut h);
    let saved = saves(&h);

    scrolled_step(&mut h, SIZE, true);
    save_frames(&mut h);
    let after = radius(&h).unwrap();
    assert!(after > before, "{after}");
    assert!(2.0 * after <= CIRCLE_SIZES.1, "{after}");
    assert_eq!(saves(&h), saved + 1);

    tap(&mut h, "Undo");
    assert_eq!(radius(&h), Some(before));

    // The stepper goes down through 1, 2, and 5 to the smallest size.
    for _ in 0..20 {
        if 2.0 * radius(&h).unwrap() <= CIRCLE_SIZES.0 + 1e-9 {
            break;
        }
        scrolled_step(&mut h, SIZE, false);
    }
    let smallest = 2.0 * radius(&h).unwrap();
    assert!((smallest - CIRCLE_SIZES.0).abs() < 1e-9, "{smallest}");
    assert!(CIRCLE_SIZES.0 <= 0.1);
}

#[test]
fn a_rule_page_adds_a_scatter() {
    use vale_app::ui::pad::rules::{
        ROTATION_VARIATION, SCATTER, SIZE, SIZE_VARIATION, SPACING, SYMBOL, TINT,
    };
    for size in [BOARDS[1], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        add_test_symbols(&mut h);
        let land = vector(&h, "Land");
        let scatter = |h: &Pad| rules(h, land)[0].scatter().cloned();
        open_rule(&mut h, "Land", "Default");
        scroll_to_control(&mut h, SCATTER);
        assert!(control(&h, SPACING).is_none(), "{what}");

        // The switch opens the symbol page, and the back button adds no scatter.
        tap(&mut h, SCATTER);
        assert_eq!(h.state().pad.page, Some(Page::Symbols(0)), "{what}");
        assert!(scatter(&h).is_none(), "{what}");
        tap(&mut h, "Back to Default");
        assert_eq!(h.state().pad.page, Some(Page::Rule(0)), "{what}");
        assert!(scatter(&h).is_none(), "{what}");
        scroll_to_control(&mut h, SCATTER);
        assert!(control(&h, SPACING).is_none(), "{what}");

        // A pick adds the scatter.
        tap(&mut h, SCATTER);
        check_tiles(&h, &what);
        tap(&mut h, "tree");
        assert_eq!(h.state().pad.page, Some(Page::Rule(0)), "{what}");
        let s = scatter(&h).unwrap_or_else(|| panic!("{what}: no scatter"));
        assert_eq!(s.symbol, "tree", "{what}");
        assert_eq!((s.size.fallback, s.spacing.fallback), (8.0, 10.0), "{what}");
        assert!(s.tint.is_none(), "{what}");

        scroll_to_control(&mut h, SYMBOL);
        tap(&mut h, SYMBOL);
        tap(&mut h, "pine");
        assert_eq!(scatter(&h).unwrap().symbol, "pine", "{what}");

        set_number(&mut h, SPACING, "50");
        let s = scatter(&h).unwrap();
        let spacing = s.spacing.fallback;
        assert!(spacing > 10.0 && spacing <= 100.0, "{what}: {spacing}");
        assert!(spacing >= s.size.fallback, "{what}");

        // A larger size pushes the spacing up with it.
        set_number(&mut h, SIZE, "30");
        let s = scatter(&h).unwrap();
        assert!(s.size.fallback > 8.0 && s.size.fallback <= 48.0, "{what}");
        assert!(s.spacing.fallback >= s.size.fallback, "{what}");

        drag_right(&mut h, SIZE_VARIATION);
        drag_right(&mut h, ROTATION_VARIATION);
        let s = scatter(&h).unwrap();
        assert!(s.size_jitter > 0.2 && s.size_jitter <= 0.5, "{what}");
        assert!(
            s.rotation_jitter > 0.0 && s.rotation_jitter <= 180.0,
            "{what}"
        );
        scroll_to_control(&mut h, TINT);
        check_controls(&h, &what);
        screenshot::save(&mut h, &format!("pad-scatter-{}", size.0));

        scroll_to_control(&mut h, SCATTER);
        tap(&mut h, SCATTER);
        assert!(scatter(&h).is_none(), "{what}");
        assert!(rules(&h, land)[0].fill().is_some(), "{what}");
    }
}

#[test]
fn a_spacing_step_is_one_undo_step() {
    use vale_app::ui::pad::rules::{SCATTER, SPACING};
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[1], dir.path());
    add_test_symbols(&mut h);
    let land = vector(&h, "Land");
    let spacing = |h: &Pad| rules(h, land)[0].scatter().map(|s| s.spacing.fallback);
    open_rule(&mut h, "Land", "Default");
    scroll_to_control(&mut h, SCATTER);
    tap(&mut h, SCATTER);
    tap(&mut h, "tree");
    save_frames(&mut h);
    let saved = saves(&h);
    scrolled_step(&mut h, SPACING, true);
    save_frames(&mut h);
    assert_eq!(spacing(&h), Some(11.0));
    assert_eq!(saves(&h), saved + 1);

    // One undo takes back the step, and the next takes back the scatter.
    tap(&mut h, "Undo");
    assert_eq!(spacing(&h), Some(10.0));
    tap(&mut h, "Undo");
    assert_eq!(spacing(&h), None);
}

#[test]
fn a_start_width_drag_is_one_undo_step() {
    use vale_app::ui::pad::rules::{TAPER, TAPER_START};
    use vale_style::StrokeKind;
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[1], dir.path());
    let rivers = vector(&h, "Rivers");
    let kind = |h: &Pad| rules(h, rivers)[0].stroke().unwrap().kind;
    open_rule(&mut h, "Rivers", "Default");
    scroll_to_control(&mut h, TAPER);
    tap(&mut h, TAPER);
    scroll_to_control(&mut h, TAPER_START);
    save_frames(&mut h);
    let saved = saves(&h);
    let rect = control(&h, TAPER_START).unwrap();
    let y = rect.center().y;
    let (from, to) = (pos2(rect.left() + 100.0, y), pos2(rect.left() + 200.0, y));
    touch(&mut h, egui::TouchPhase::Start, from, None);
    step_and_save(&mut h, true);
    let mut starts = Vec::new();
    for i in 1..=6 {
        touch(
            &mut h,
            egui::TouchPhase::Move,
            from.lerp(to, i as f32 / 6.0),
            None,
        );
        step_and_save(&mut h, true);
        if let StrokeKind::Taper { start } = kind(&h) {
            starts.push(start);
        }
    }
    touch(&mut h, egui::TouchPhase::End, to, None);
    save_frames(&mut h);
    starts.dedup();
    assert!(starts.len() >= 4, "{starts:?}");
    assert!(starts.is_sorted(), "{starts:?}");
    assert_eq!(saves(&h), saved + 1);

    // One undo takes back the whole drag, and the next takes back the taper.
    tap(&mut h, "Undo");
    assert_eq!(kind(&h), StrokeKind::taper());
    tap(&mut h, "Undo");
    assert_eq!(kind(&h), StrokeKind::Solid);
}

#[test]
fn the_style_editor_opens_on_the_globe_and_the_flat_view_and_fits_a_finger() {
    use vale_app::ui::pad::rules::{ADD_RULE, FILL_COLOR, MIN_SCALE, STROKE, STROKE_COLOR};
    for size in BOARDS {
        for view in WORLD_VIEWS {
            let what = format!("{size:?} {view:?}");
            let mut h = pad(size);
            h.state_mut().globe.world_view = view;
            h.run_steps(2);
            open_panel(&mut h, "Layers");
            tap(&mut h, "Open Land");
            scroll_to_control(&mut h, ADD_RULE);
            assert!(control(&h, "Default").is_some(), "{what}");
            check_controls(&h, &format!("{what} with the Style section"));
            quick_tap(&mut h, "Default");
            for name in [STROKE, STROKE_COLOR, FILL_COLOR, "Back to Land"] {
                scroll_to_control(&mut h, name);
                assert!(control(&h, name).is_some(), "{what}: {name}");
            }
            check_controls(&h, &format!("{what} on the page of a rule"));
            scroll_to_control(&mut h, FILL_COLOR);
            tap(&mut h, FILL_COLOR);
            check_controls(&h, &format!("{what} with the color picker"));
            close_picker(&mut h);
            scroll_to_control(&mut h, MIN_SCALE);
            tap(&mut h, MIN_SCALE);
            scroll_to_control(&mut h, &format!("{MIN_SCALE} 5"));
            check_controls(&h, &format!("{what} with the keypad"));
        }
    }
}

/// Taps a control of the form of a new raster layer, after drags on the
/// margin at the left of the rows that scroll the control into the card.
fn form_tap(h: &mut Pad, name: &str) {
    form_scroll_to(h, name);
    tap(h, name);
}

/// Scrolls a control of the form of a new raster layer into the card.
fn form_scroll_to(h: &mut Pad, name: &str) {
    for _ in 0..8 {
        if control(h, name).is_some() {
            break;
        }
        let close = control(h, &format!("Close {}", raster_form::TITLE)).unwrap();
        let width = h.state().pad.rects.unwrap().screen.width();
        let from = pos2(width - close.right() + 4.0, close.bottom() + 260.0);
        drag(h, from, from - vec2(0.0, 200.0), None);
    }
}

/// Writes a 2:1 greyscale PNG with three bands of levels from west to east:
/// `low`, the level halfway, and `high`. `wide`: 16-bit, or else 8-bit.
fn band_image(name: &str, low: u16, high: u16, wide: bool) -> std::path::PathBuf {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/app/test-raster-file");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let (width, height) = (96u32, 48u32);
    let levels = [low, low + (high - low) / 2, high];
    let level = |x: u32| levels[(x * 3 / width) as usize];
    if wide {
        let pixels: Vec<u16> = (0..width * height).map(|i| level(i % width)).collect();
        let image = image::ImageBuffer::<image::Luma<u16>, _>::from_raw(width, height, pixels);
        image.unwrap().save(&path).unwrap();
    } else {
        let pixels: Vec<u8> = (0..width * height)
            .map(|i| level(i % width) as u8)
            .collect();
        let image = image::ImageBuffer::<image::Luma<u8>, _>::from_raw(width, height, pixels);
        image.unwrap().save(&path).unwrap();
    }
    path
}

/// All texels of the heightmap of a raster layer.
fn raster_texels(h: &Pad, id: RasterId) -> Vec<u16> {
    let map = h.state().globe.raster_map(id).unwrap();
    let n = map.face_size();
    let mut out = Vec::new();
    for face in 0..vale_terrain::FACES {
        let full = vale_terrain::TexelRect {
            x0: 0,
            y0: 0,
            x1: n,
            y1: n,
        };
        map.read_rect(face, full, &mut out);
    }
    out
}

/// Opens the form with a small face size, picks a preset, and reads an
/// image as the source.
fn form_with_image(h: &mut Pad, preset: &str, path: std::path::PathBuf) {
    h.state_mut().form_face_size = Some(64);
    open_raster_form(h);
    tap(h, preset);
    tap(h, raster_form::SOURCES[1]);
    // A form with no image opens the file picker at once.
    let actions = std::mem::take(&mut h.state_mut().actions);
    assert_eq!(actions, [Action::RasterImageDialog]);
    h.state_mut().run_action(Action::RasterImage(path));
    h.run_steps(2);
}

#[test]
fn the_form_reads_the_darkest_and_the_brightest_level_of_an_image() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = empty_pad(size);
        open_panel(&mut h, "Layers");
        form_with_image(
            &mut h,
            "Custom",
            band_image("levels16.png", 1000, 60000, true),
        );
        let form = h.state().raster_form.clone().unwrap();
        let probe = form.probe().unwrap();
        assert_eq!((probe.levels, probe.image.bits), ((1000, 60000), 16));
        check_controls(&h, &format!("{what} with the levels of an image"));
        for name in [
            raster_form::IMAGE,
            raster_form::DARKEST_VALUE,
            raster_form::BRIGHTEST_VALUE,
        ] {
            assert!(control(&h, name).is_some(), "{what}: {name}");
        }
        // The tap on the image row opens the file picker again.
        tap(&mut h, raster_form::IMAGE);
        assert_eq!(h.state().actions, [Action::RasterImageDialog]);
        h.state_mut().actions.clear();

        // An 8-bit image shows its levels in 8-bit values.
        h.state_mut().run_action(Action::RasterImage(band_image(
            "levels8.png",
            10,
            200,
            false,
        )));
        h.run_steps(2);
        let form = h.state().raster_form.clone().unwrap();
        let probe = form.probe().unwrap();
        assert_eq!((probe.levels, probe.image.bits), ((10 * 257, 200 * 257), 8));
        assert_eq!(raster_form::level_text(probe.levels.0, 8), "10 of 255");
        assert_eq!(raster_form::level_text(1000, 16), "1,000 of 65,535");
    }
}

#[test]
fn an_image_makes_a_layer_of_each_kind_with_its_levels_at_the_ends_of_the_range() {
    let mut h = empty_pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    let path = band_image("kinds.png", 1000, 60000, true);
    for (index, preset) in PRESETS.iter().enumerate() {
        form_with_image(&mut h, preset.name, path.clone());
        let form = h.state().raster_form.clone().unwrap();
        let (min, max) = preset.range;
        assert_eq!(
            (form.darkest.as_str(), form.brightest.as_str()),
            (&*min.to_string(), &*max.to_string())
        );
        form_tap(&mut h, raster_form::ADD);
        h.run_steps(2);
        assert!(h.state().raster_form.is_none(), "{}", preset.name);
        let raster = h.state().doc.project.rasters()[index].clone();
        assert_eq!(
            (raster.unit.as_str(), raster.value_min, raster.value_max),
            (preset.unit, min, max)
        );
        let texels = raster_texels(&h, raster.id);
        // The darkest level is the minimum, and the brightest level is the
        // maximum.
        assert_eq!(texels.iter().min(), Some(&0), "{}", preset.name);
        assert_eq!(texels.iter().max(), Some(&65535), "{}", preset.name);
        assert!(texels.contains(&32768), "{}", preset.name);
        assert_eq!(h.state().pad.layer, Some(LayerRef::Raster(raster.id)));
    }
}

#[test]
fn the_mapped_values_scale_the_levels_of_the_image() {
    let mut h = empty_pad(BOARDS[3]);
    open_panel(&mut h, "Layers");
    form_with_image(
        &mut h,
        "Precipitation",
        band_image("scale.png", 1000, 61000, true),
    );
    let form = h.state_mut().raster_form.as_mut().unwrap();
    form.darkest = "0".into();
    form.brightest = "3,000".into();
    h.run_steps(1);
    form_tap(&mut h, raster_form::ADD);
    h.run_steps(2);
    let raster = h.state().doc.project.rasters()[0].clone();
    assert_eq!((raster.value_min, raster.value_max), (0.0, 4000.0));
    let texels = raster_texels(&h, raster.id);
    // 0 mm, 1,500 mm, and 3,000 mm in a range of 0 to 4,000 mm.
    let level = |mm: f64| (mm / 4000.0 * 65535.0).round() as u16;
    assert_eq!(texels.iter().min(), Some(&level(0.0)));
    assert_eq!(texels.iter().max(), Some(&level(3000.0)));
    assert!(texels.contains(&level(1500.0)));

    // A value past the range gets the end of the range.
    form_with_image(
        &mut h,
        "Precipitation",
        band_image("scale.png", 1000, 61000, true),
    );
    h.state_mut().raster_form.as_mut().unwrap().brightest = "5000".into();
    h.run_steps(1);
    form_tap(&mut h, raster_form::ADD);
    h.run_steps(2);
    let raster = h.state().doc.project.rasters()[1].clone();
    let texels = raster_texels(&h, raster.id);
    assert_eq!(texels.iter().max(), Some(&65535));
    assert!(texels.contains(&level(2500.0)));
}

#[test]
fn a_file_that_is_not_an_image_makes_no_layer() {
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = empty_pad(size);
        open_panel(&mut h, "Layers");
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/app/test-raster-file");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("notes.png");
        std::fs::write(&path, "these bytes are not an image").unwrap();
        form_with_image(&mut h, "Custom", path);
        let note = h.state().raster_form.as_ref().unwrap().note().unwrap();
        assert_eq!(note, "notes is not a PNG or TIFF image", "{what}");
        assert!(control(&h, raster_form::DARKEST_VALUE).is_none(), "{what}");
        // The add button is off, and the form stays open.
        assert!(
            h.get_by_label(raster_form::ADD)
                .accesskit_node()
                .is_disabled(),
            "{what}"
        );
        assert!(h.state().raster_form.is_some(), "{what}");
        assert!(h.state().doc.project.rasters().is_empty(), "{what}");

        // The empty source makes a layer again.
        tap(&mut h, raster_form::SOURCES[0]);
        assert!(h.state().actions.is_empty(), "{what}");
        form_tap(&mut h, raster_form::ADD);
        assert_eq!(h.state().doc.project.rasters().len(), 1, "{what}");
    }
}

/// Drags the rows of the menu of the new layers up until the row `name` is
/// inside the menu.
fn scroll_menu_to(h: &mut Pad, name: &str) {
    for _ in 0..6 {
        let menu = h.state().pad.add_rect.unwrap();
        if control(h, name).is_some_and(|r| menu.contains_rect(r)) {
            return;
        }
        let low = menu.center_bottom() - vec2(0.0, 30.0);
        drag(h, low, pos2(low.x, menu.top() + 30.0), None);
        h.run_steps(5);
    }
}

#[test]
fn the_menu_of_the_new_layers_asks_for_the_file_of_an_image_layer() {
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = pad(size);
        open_panel(&mut h, "Layers");
        tap(&mut h, ADD_LAYER);
        check_controls(&h, &format!("{what} with the menu of the new layers"));
        scroll_menu_to(&mut h, NEW_IMAGE);
        let row = control(&h, NEW_IMAGE).unwrap_or_else(|| panic!("{what}: no row"));
        let menu = h.state().pad.add_rect.unwrap();
        assert!(menu.contains_rect(row), "{what}: {row:?}");
        assert!(h.state().actions.is_empty());
        tap(&mut h, NEW_IMAGE);
        assert_eq!(h.state().actions, [Action::ImageLayerDialog], "{what}");
        assert!(!h.state().pad.add, "{what}");
    }
}

#[test]
fn the_menu_of_the_new_layers_imports_a_geojson_file() {
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = pad(size);
        open_panel(&mut h, "Layers");
        tap(&mut h, ADD_LAYER);
        check_controls(&h, &format!("{what} with the menu of the new layers"));
        scroll_menu_to(&mut h, NEW_GEOJSON);
        let row = control(&h, NEW_GEOJSON).unwrap_or_else(|| panic!("{what}: no row"));
        let menu = h.state().pad.add_rect.unwrap();
        assert!(menu.contains_rect(row), "{what}: {row:?}");
        tap(&mut h, NEW_GEOJSON);
        assert_eq!(h.state().actions, [Action::GeoJsonDialog], "{what}");
        assert!(!h.state().pad.add, "{what}");
    }
}

#[test]
fn the_menu_of_the_new_layers_puts_the_rows_that_read_a_file_under_import() {
    let mut h = empty_pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    tap(&mut h, ADD_LAYER);
    let top = |name: &str| control(&h, name).unwrap_or_else(|| panic!("{name}")).top();
    let heading = |name: &str| h.get_by_label(name).rect().top();
    let new = heading(vale_app::ui::pad::NEW_SECTION);
    let import = heading(vale_app::ui::pad::IMPORT_SECTION);
    for name in ["Lines", "Points", "Polygons", NEW_RASTER] {
        assert!(new < top(name) && top(name) < import, "{name}");
    }
    for name in [NEW_IMAGE, NEW_GEOJSON, NEW_HEIGHTMAP] {
        assert!(import < top(name), "{name}");
    }
    screenshot::save(&mut h, "pad-add-layer");
}

#[test]
fn a_geojson_file_adds_a_vector_layer_for_each_kind_at_its_longitude_and_latitude() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("coast.geojson");
    let json = r#"{"type":"FeatureCollection","features":[
      {"type":"Feature","properties":{"name":"Port"},"geometry":{"type":"Point","coordinates":[-120.5,45.25]}},
      {"type":"Feature","properties":{},"geometry":{"type":"LineString","coordinates":[[0,0],[10,5]]}}
    ]}"#;
    std::fs::write(&file, json).unwrap();
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    let before = h.state().doc.project.layers().len();
    h.state_mut().run_action(Action::ImportGeoJson(file));
    h.run_steps(2);
    let project = &h.state().doc.project;
    assert_eq!(project.layers().len(), before + 2);
    // The panel of the top new layer opens.
    let top = h.state().pad.layer;
    assert_eq!(h.state().selected_layer, top);
    let Some(LayerRef::Vector(id)) = top else {
        panic!("{top:?}");
    };
    let points = project.layer(id).unwrap();
    assert_eq!(points.kind, LayerKind::Vector(GeometryKind::Point));
    let geometry = &points.features[0].geometry;
    assert_eq!(
        *geometry,
        vale_store::Geometry::Points(vec![[-120.5, 45.25]])
    );
}

#[test]
fn the_layers_panel_tells_of_a_geojson_file_that_fails() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("broken.geojson");
    std::fs::write(&file, "{ not json").unwrap();
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    let before = h.state().doc.project.layers().len();
    h.state_mut().run_action(Action::ImportGeoJson(file));
    h.run_steps(2);
    assert_eq!(h.state().doc.project.layers().len(), before);
    assert!(
        h.query_by_label_contains("Cannot import broken.geojson")
            .is_some()
    );
}

/// The straight RGBA8 pixel of level 0 of an image of a project with no
/// file, at a pixel of the image.
fn image_pixel(h: &Pad, id: vale_store::ImageId, x: u32, y: u32) -> [u8; 4] {
    let tile = vale_store::IMAGE_TILE_SIZE;
    let key = (id, 0, x / tile, y / tile);
    let png = &h.state().image_tiles[&key];
    let (w, _, rgba) = vale_store::decode_tile(png).unwrap();
    let at = (((y % tile) * w + x % tile) * 4) as usize;
    rgba[at..at + 4].try_into().unwrap()
}

#[test]
fn an_image_layer_comes_from_a_png_a_tiff_or_a_psd_with_alpha() {
    let dir = tempfile::tempdir().unwrap();
    let picture = images::half_red(512, 256);
    let files = [
        images::write_png(&dir.path().join("plates.png"), &picture),
        images::write_tiff(&dir.path().join("plates.tif"), &picture),
        images::write_psd(&dir.path().join("plates.psd"), &picture),
    ];
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    for (at, file) in files.into_iter().enumerate() {
        let what = file.display().to_string();
        h.state_mut().run_action(Action::ImportImageLayer(file));
        h.run_steps(2);
        let images = h.state().doc.project.images();
        assert_eq!(images.len(), at + 1, "{what}");
        let image = &images[at];
        let id = image.id;
        assert_eq!((image.width, image.height), (512, 256), "{what}");
        let layer = h.state().doc.project.image_layer(id).unwrap();
        assert_eq!(layer.name, "plates", "{what}");
        let style = vale_style::LayerStyle::from_json(layer.style.as_deref().unwrap()).unwrap();
        assert!(style.image_symbolizer().is_some(), "{what}");
        assert_eq!(image_pixel(&h, id, 100, 50)[3], 0, "{what}");
        assert_eq!(image_pixel(&h, id, 400, 50), [255, 0, 0, 255], "{what}");
        // The panel of the new layer opens with the result.
        assert_eq!(h.state().pad.layer, Some(LayerRef::Image(id)), "{what}");
        let note = h.query_by_label_contains("Imported plates.");
        assert!(note.is_some(), "{what}");
    }
}

#[test]
fn the_panel_of_an_image_layer_works_with_a_finger() {
    use vale_store::BlendMode;
    let dir = tempfile::tempdir().unwrap();
    let file = images::write_png(&dir.path().join("plates.png"), &images::half_red(512, 256));
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        h.state_mut()
            .run_action(Action::ImportImageLayer(file.clone()));
        let id = h.state().doc.project.images()[0].id;
        h.state_mut().pad.layer = None;
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open plates");
        assert_eq!(h.state().pad.layer, Some(LayerRef::Image(id)), "{what}");
        assert_eq!(h.state().selected_layer, Some(LayerRef::Image(id)));
        check_controls(&h, &format!("{what} with the panel of an image layer"));
        let card = panel(&h, Panel::Layers).unwrap();
        for name in [LAYER_NAME, OPACITY, raster::BLEND] {
            let rect = control(&h, name).unwrap_or_else(|| panic!("{what}: no {name}"));
            assert!(card.contains_rect(rect), "{what}: {name} is {rect:?}");
        }
        let texts: Vec<String> = painted_texts(&h).into_iter().map(|t| t.0).collect();
        assert!(
            texts.iter().any(|t| t == "512 × 256 px"),
            "{what}: {texts:?}"
        );
        // An image layer has no color stops and no values.
        assert!(control(&h, raster::COLOR_STOPS).is_none(), "{what}");
        assert!(!texts.iter().any(|t| t == "Values"), "{what}: {texts:?}");
        // The brush paints no image.
        assert!(!h.state().globe.paintable, "{what}");

        // A drag to the left lowers the opacity in whole percents.
        let slider = control(&h, OPACITY).unwrap();
        drag(
            &mut h,
            slider.center(),
            slider.center() - vec2(40.0, 0.0),
            None,
        );
        let opacity = h.state().doc.project.image(id).unwrap().opacity;
        assert!(opacity > 0.0 && opacity < 1.0, "{what}: {opacity}");
        assert_eq!((opacity * 100.0).round() / 100.0, opacity, "{what}");

        tap(&mut h, raster::BLEND);
        assert_eq!(h.state().pad.page, Some(Page::Blend), "{what}");
        check_controls(&h, &format!("{what} with the blend page of an image layer"));
        tap(&mut h, "Blend mode Multiply");
        let image = h.state().doc.project.image(id).unwrap();
        assert_eq!(image.blend, BlendMode::Multiply, "{what}");
        let layer = h.state().doc.project.image_layer(id).unwrap();
        let style = vale_style::LayerStyle::from_json(layer.style.as_deref().unwrap()).unwrap();
        let look = style.image_symbolizer().unwrap();
        assert_eq!((look.opacity, look.blend), (opacity, BlendMode::Multiply));
        tap(&mut h, "Back to plates");
        assert_eq!(h.state().pad.page, None, "{what}");
    }
}

#[test]
fn the_layers_panel_shows_why_an_image_layer_did_not_import() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("notes.png");
    std::fs::write(&file, b"not an image").unwrap();
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    h.state_mut().run_action(Action::ImportImageLayer(file));
    h.run_steps(2);
    assert!(h.state().doc.project.images().is_empty());
    assert!(h.query_by_label_contains("notes").is_some());
}

/// The label text of layer `id`.
fn label_text(h: &Pad, id: vale_store::LayerId) -> String {
    h.state().doc.entry(id).unwrap().style.label.text.clone()
}

/// Opens the Label text page of Places, and gives the token field the
/// focus with a tap at its bottom right, away from the chips.
fn open_label_text(h: &mut Pad) -> vale_store::LayerId {
    use vale_app::ui::pad::label_text::LABEL_TEXT;
    let places = vector(h, "Places");
    open_panel(h, "Layers");
    tap(h, "Open Places");
    scroll_to_control(h, LABEL_TEXT);
    tap(h, LABEL_TEXT);
    assert_eq!(h.state().pad.page, Some(Page::LabelText));
    check_controls(h, "the Label text page");
    let at = control(h, LABEL_TEXT).unwrap().right_bottom() - vec2(16.0, 8.0);
    touch(h, egui::TouchPhase::Start, at, None);
    h.step();
    touch(h, egui::TouchPhase::End, at, None);
    h.run_steps(3);
    places
}

/// Taps the control `name` of the bar above the keyboard, and scrolls the
/// bar to it first.
fn tap_bar(h: &mut Pad, name: &str) {
    use vale_app::ui::new_feature::keyboard_top;
    use vale_app::ui::pad::label_text::BAR;
    use vale_app::ui::pad::value::{FIELDS, FUNCTIONS_TAB, OPERATORS_TAB, bar_name};
    for i in 0..32 {
        if control(h, name).is_some_and(|r| r.width() >= 40.0) {
            break;
        }
        let screen = h.state().pad.rects.unwrap().screen;
        let y = keyboard_top(screen) - BAR / 2.0;
        // Forward first, and then back. A drag that starts on the thumb of
        // the tabs moves the thumb, so the drags start beside it.
        let by = vec2(screen.width() * 0.5, 0.0);
        let tabs = [FIELDS, FUNCTIONS_TAB, OPERATORS_TAB].map(bar_name);
        let thumb = tabs
            .iter()
            .find(|t| toggled(h, t) == Some(true))
            .and_then(|t| control(h, t));
        let (from, to) = match i < 16 {
            true => {
                let from = pos2(screen.right() - 30.0, y);
                (from, from - by)
            }
            false => {
                let left = screen.left() + 30.0;
                let x = thumb.map_or(left, |r| {
                    if r.x_range().contains(left) {
                        r.right() + 10.0
                    } else {
                        left
                    }
                });
                let from = pos2(x, y);
                (from, from + by)
            }
        };
        drag(h, from, to, None);
    }
    tap(h, name);
}

#[test]
fn bar_inserts_field_chip() {
    use vale_app::ui::pad::label_text::{GROUP, LINE_BREAK, insert_name};
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let places = open_label_text(&mut h);
        assert_eq!(label_text(&h, places), "name", "{what}");
        assert!(control(&h, GROUP).is_some(), "{what}");
        assert!(control(&h, LINE_BREAK).is_some(), "{what}");
        tap_bar(&mut h, &insert_name("adm0name"));
        assert_eq!(label_text(&h, places), "concat(name, adm0name)", "{what}");
        screenshot::save(&mut h, &format!("pad-label-text-bar-{}", size.0));
        tap(&mut h, "Back to Places");
        assert_eq!(h.state().pad.page, None, "{what}");
    }
}

#[test]
fn the_label_bar_inserts_length_and_its_popover_sets_the_unit() {
    use vale_app::ui::pad::chip_popover::UNIT_ROW;
    use vale_app::ui::pad::label_text::{LABEL_TEXT, insert_name};
    // Polygon layers have no labels, so the test uses the lines of Rivers.
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    h.state_mut()
        .doc
        .entry_mut(rivers)
        .unwrap()
        .style
        .label
        .text = String::new();
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Rivers");
    scroll_to_control(&mut h, LABEL_TEXT);
    tap(&mut h, LABEL_TEXT);
    assert_eq!(h.state().pad.page, Some(Page::LabelText));
    let at = control(&h, LABEL_TEXT).unwrap().right_bottom() - vec2(16.0, 8.0);
    touch(&mut h, egui::TouchPhase::Start, at, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, at, None);
    h.run_steps(3);
    // A line layer has no Area chip.
    assert!(control(&h, &insert_name("Area")).is_none());
    tap_bar(&mut h, &insert_name("Length"));
    let text = "format_number(line_length('km'), 0)";
    assert_eq!(label_text(&h, rivers), text);
    let lay = label_layout(&h, text);
    let chip = lay.rect_of(&[0]).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, chip, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, chip, None);
    h.run_steps(3);
    // The Unit row shows each unit of a length.
    for unit in ["km", "mi", "m"] {
        assert!(control(&h, unit).is_some(), "{UNIT_ROW}: {unit}");
    }
    screenshot::save(&mut h, "pad-label-text-measure");
    tap(&mut h, "mi");
    assert_eq!(
        label_text(&h, rivers),
        "format_number(line_length('mi'), 0)"
    );
}

#[test]
fn the_label_bar_inserts_a_raster_chip_and_its_popover_sets_the_stat() {
    use vale_app::ui::pad::chip_popover::STAT_ROW;
    use vale_app::ui::pad::label_text::{LABEL_TEXT, insert_name};
    let mut h = pad(BOARDS[0]);
    let rivers = vector(&h, "Rivers");
    h.state_mut()
        .doc
        .entry_mut(rivers)
        .unwrap()
        .style
        .label
        .text = String::new();
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Rivers");
    scroll_to_control(&mut h, LABEL_TEXT);
    tap(&mut h, LABEL_TEXT);
    assert_eq!(h.state().pad.page, Some(Page::LabelText));
    let at = control(&h, LABEL_TEXT).unwrap().right_bottom() - vec2(16.0, 8.0);
    touch(&mut h, egui::TouchPhase::Start, at, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, at, None);
    h.run_steps(3);
    tap_bar(&mut h, &insert_name("Height"));
    let text = "format_number(raster('Height'), 0)";
    assert_eq!(label_text(&h, rivers), text);
    let lay = label_layout(&h, text);
    let chip = lay.rect_of(&[0]).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, chip, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, chip, None);
    h.run_steps(3);
    // The Stat row shows each stat.
    for stat in ["Mean", "Min", "Max"] {
        assert!(control(&h, stat).is_some(), "{STAT_ROW}: {stat}");
    }
    tap(&mut h, "Max");
    assert_eq!(
        label_text(&h, rivers),
        "format_number(raster('Height', 'max'), 0)"
    );
}

#[test]
fn typed_text_stays_text() {
    let mut h = pad(BOARDS[0]);
    let places = open_label_text(&mut h);
    h.event(egui::Event::Text(" km".into()));
    h.run_steps(2);
    assert_eq!(label_text(&h, places), "concat(name, ' km')");
    // A word that is the name of a field stays text.
    h.event(egui::Event::Text(" name".into()));
    h.run_steps(2);
    assert_eq!(label_text(&h, places), "concat(name, ' km name')");
}

#[test]
fn group_writes_optional_text() {
    use vale_app::ui::pad::label_text::{GROUP, LINE_BREAK, insert_name};
    let mut h = pad(BOARDS[0]);
    let places = open_label_text(&mut h);
    tap_bar(&mut h, LINE_BREAK);
    assert_eq!(label_text(&h, places), "concat(name, '\n')");
    h.event(egui::Event::Text("Pop ".into()));
    h.run_steps(2);
    tap_bar(&mut h, &insert_name("pop_max"));
    tap_bar(&mut h, GROUP);
    assert_eq!(
        label_text(&h, places),
        "concat(name, '\n', 'Pop ' || pop_max)"
    );
    screenshot::save(&mut h, "pad-label-text-group");
}

#[test]
fn label_preview_has_no_marker() {
    fn visit(shape: &egui::Shape, out: &mut Vec<egui::Shape>) {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| visit(s, out)),
            s => out.push(s.clone()),
        }
    }
    let mut h = pad(BOARDS[0]);
    open_label_text(&mut h);
    let area = h.get_by_label("Vatican City").rect();
    let mut shapes = Vec::new();
    for clipped in &h.output().shapes {
        visit(&clipped.shape, &mut shapes);
    }
    let inside = |s: &egui::Shape| area.intersects(s.visual_bounding_rect());
    let circles = (shapes.iter()).filter(|s| inside(s) && matches!(s, egui::Shape::Circle(_)));
    assert_eq!(circles.count(), 0);
    // The label is a picture in the look of the labels.
    let picture = (shapes.iter()).filter(|s| inside(s)).any(|s| match s {
        egui::Shape::Mesh(m) => m.texture_id != egui::TextureId::default(),
        _ => false,
    });
    assert!(picture);
    screenshot::save(&mut h, "pad-label-preview");
}

#[test]
fn manual_label_text_boxes() {
    use vale_app::ui::pad::label_text::LABEL_TEXT;
    let text = "concat(upper(name), '\n', 'Pop ' || round(pop_max / 1000, 1) || ' k', ' ', \
                'Rank ' || scalerank, ' ', max(abs(pop_min - pop_max), 2 * scalerank))";
    for size in [BOARDS[0], BOARDS[3]] {
        let mut h = pad(size);
        let places = vector(&h, "Places");
        h.state_mut()
            .doc
            .entry_mut(places)
            .unwrap()
            .style
            .label
            .text = text.into();
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Places");
        scroll_to_control(&mut h, LABEL_TEXT);
        tap(&mut h, LABEL_TEXT);
        h.run_steps(2);
        screenshot::save(&mut h, &format!("pad-label-text-boxes-{}", size.0));
    }
}

#[test]
fn manual_value_boxes() {
    use vale_app::ui::pad::classify::EXPRESSION;
    let text = "max(abs(pop_min - pop_max), round(scalerank / 2, 1), floor(abs(pop_other))) ";
    for size in [BOARDS[0], BOARDS[3]] {
        let mut h = pad(size);
        open_classify(&mut h, "Places");
        scroll_to_control(&mut h, EXPRESSION);
        type_text(&mut h, EXPRESSION, text);
        screenshot::save(&mut h, &format!("pad-value-boxes-focus-{}", size.0));
        // A tap on the title of the field takes the focus away.
        let at = control(&h, EXPRESSION).unwrap().left_top() - vec2(0.0, 24.0);
        touch(&mut h, egui::TouchPhase::Start, at, None);
        h.step();
        touch(&mut h, egui::TouchPhase::End, at, None);
        h.run_steps(3);
        screenshot::save(&mut h, &format!("pad-value-boxes-{}", size.0));
    }
}

#[test]
fn blocks_and_code_edit_one_text() {
    use vale_app::ui::pad::label_text::{BLOCKS, CODE, LABEL_TEXT};
    let mut h = pad(BOARDS[0]);
    let places = vector(&h, "Places");
    // Text in a form that Blocks would write in another way.
    let odd = "concat(name,'  x')";
    h.state_mut()
        .doc
        .entry_mut(places)
        .unwrap()
        .style
        .label
        .text = odd.into();
    open_label_text(&mut h);
    // Blocks do not write text that the user does not edit.
    h.key_press(egui::Key::ArrowLeft);
    h.run_steps(2);
    assert_eq!(label_text(&h, places), odd);
    tap(&mut h, CODE);
    let code = format!("{LABEL_TEXT} code");
    assert!(control(&h, &code).is_some());
    type_text(&mut h, &code, "upper(name)");
    assert_eq!(label_text(&h, places), "upper(name)");
    tap(&mut h, BLOCKS);
    assert!(control(&h, &code).is_none());
    tap(&mut h, LABEL_TEXT);
    h.event(egui::Event::Text("!".into()));
    h.run_steps(2);
    assert_eq!(label_text(&h, places), "concat(upper(name), '!')");
}

/// Opens the Label text page of Places with label text `text`, and taps
/// the first chip of the field, which opens its popover.
fn open_chip(h: &mut Pad, text: &str) -> vale_store::LayerId {
    use vale_app::ui::pad::label_text::LABEL_TEXT;
    let places = vector(h, "Places");
    h.state_mut()
        .doc
        .entry_mut(places)
        .unwrap()
        .style
        .label
        .text = text.into();
    open_label_text(h);
    let field = control(h, LABEL_TEXT).unwrap();
    let pos = field.min + vec2(12.0 + 24.0, 12.0 + 16.0);
    touch(h, egui::TouchPhase::Start, pos, None);
    h.step();
    touch(h, egui::TouchPhase::End, pos, None);
    h.run_steps(3);
    places
}

/// Opens the Label text page of Places with label text `text`, and gives
/// the field the focus.
fn open_label(h: &mut Pad, text: &str) -> vale_store::LayerId {
    let places = vector(h, "Places");
    h.state_mut()
        .doc
        .entry_mut(places)
        .unwrap()
        .style
        .label
        .text = text.into();
    open_label_text(h);
    places
}

/// The layout of the label text field with text `text`, on the screen.
fn label_layout(h: &Pad, text: &str) -> vale_app::ui::token_field::Layout {
    use vale_app::ui::expr_help::ExprHelp;
    use vale_app::ui::pad::label_text::LABEL_TEXT;
    use vale_app::ui::token_field::{Metrics, layout, template};
    use vale_style::expr::editor::Template;
    let rect = control(h, LABEL_TEXT).unwrap();
    let m = Metrics::pad();
    let field = template::field_of(&Template::from_text(text), &ExprHelp::empty());
    let mut measure = |s: &str, font: &egui::FontId| {
        h.ctx
            .fonts_mut(|f| s.chars().map(|c| f.glyph_width(font, c)).sum::<f32>())
    };
    let mut lay = layout(&field.nodes, &m, rect.width() - 2.0 * m.pad.x, &mut measure);
    lay.translate((rect.min + m.pad).to_vec2());
    lay
}

/// The middle of the caret at `index` of the list at `path`.
fn stop(lay: &vale_app::ui::token_field::Layout, path: &[usize], index: usize) -> Pos2 {
    use vale_app::ui::token_field::Caret;
    let caret = Caret::new(path.to_vec(), index);
    lay.caret_rect(&caret).unwrap().center()
}

/// Holds a finger still at `from` for a long press, drags it to `to`, and
/// lifts it. `shot` names a picture of the drag before the lift.
fn long_press_drag(h: &mut Pad, from: Pos2, to: Pos2, shot: Option<&str>) {
    touch(h, egui::TouchPhase::Start, from, None);
    h.step();
    h.step();
    for i in 1..=6 {
        let at = from.lerp(to, i as f32 / 6.0);
        touch(h, egui::TouchPhase::Move, at, None);
        h.step();
    }
    if let Some(name) = shot {
        screenshot::save(h, name);
    }
    touch(h, egui::TouchPhase::End, to, None);
    h.run_steps(3);
}

#[test]
fn long_press_drags_chip_to_new_place() {
    use vale_app::ui::pad::chip_popover::DECIMAL_PLACES;
    let mut h = pad(BOARDS[0]);
    let text = "concat(name, ' ', round(pop_max, 1))";
    let places = open_label(&mut h, text);
    let lay = label_layout(&h, text);
    let pop = lay.rect_of(&[2]).unwrap().center();
    long_press_drag(&mut h, pop, stop(&lay, &[], 0), Some("pad-label-text-drag"));
    assert_eq!(
        label_text(&h, places),
        "concat(round(pop_max, 1), name, ' ')"
    );
    // The long press does not open the popover, and the keyboard stays.
    assert!(control(&h, &format!("Increase {DECIMAL_PLACES}")).is_none());
    assert!(h.output().platform_output.ime.is_some());
}

#[test]
fn drag_into_group_moves_chip_inside() {
    let mut h = pad(BOARDS[0]);
    let text = "concat(name, 'Pop ' || pop_max)";
    let places = open_label(&mut h, text);
    let lay = label_layout(&h, text);
    let name = lay.rect_of(&[0]).unwrap().center();
    long_press_drag(&mut h, name, stop(&lay, &[1], 0), None);
    assert_eq!(label_text(&h, places), "name || 'Pop ' || pop_max");
}

#[test]
fn drag_moves_a_group_by_its_frame() {
    let mut h = pad(BOARDS[0]);
    let text = "concat(name, 'Pop ' || pop_max)";
    let places = open_label(&mut h, text);
    let lay = label_layout(&h, text);
    let frame = lay.rect_of(&[1]).unwrap();
    let edge = pos2(frame.right() - 2.0, frame.center().y);
    long_press_drag(&mut h, edge, stop(&lay, &[], 0), None);
    assert_eq!(label_text(&h, places), "concat('Pop ' || pop_max, name)");
}

#[test]
fn drag_cancels_outside_field() {
    use vale_app::ui::pad::label_text::LABEL_TEXT;
    let mut h = pad(BOARDS[0]);
    let text = "concat(name, ' ', pop_max)";
    let places = open_label(&mut h, text);
    let lay = label_layout(&h, text);
    let pop = lay.rect_of(&[2]).unwrap().center();
    let below = control(&h, LABEL_TEXT).unwrap().center_bottom() + vec2(0.0, 80.0);
    long_press_drag(&mut h, pop, below, None);
    assert_eq!(label_text(&h, places), text);
}

#[test]
fn tap_still_opens_popover() {
    use vale_app::ui::pad::chip_popover::DECIMAL_PLACES;
    let mut h = pad(BOARDS[0]);
    let text = "concat(name, ' ', pop_max)";
    let places = open_label(&mut h, text);
    let lay = label_layout(&h, text);
    let pop = lay.rect_of(&[2]).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, pop, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, pop, None);
    h.run_steps(3);
    assert!(control(&h, &format!("Increase {DECIMAL_PLACES}")).is_some());
    assert_eq!(label_text(&h, places), text);
}

/// Scrolls the open popover until its control `name` shows, and taps it.
fn tap_in_popover(h: &mut Pad, name: &str) {
    use vale_app::ui::pad::popover;
    for _ in 0..10 {
        let card = popover::rect(&h.ctx).expect("a popover");
        if control(h, name).is_some_and(|r| card.contains_rect(r)) {
            break;
        }
        let from = card.center_bottom() - vec2(0.0, 30.0);
        drag(h, from, from - vec2(0.0, 100.0), None);
    }
    tap(h, name);
}

#[test]
fn copy_field_and_paste_keep_chip_format() {
    use vale_app::ui::pad::chip_popover::{COPY_FIELD, CUT_FIELD};
    use vale_app::ui::pad::widgets::PASTE;
    let _clipboard = one_clipboard_test();
    let mut h = pad(BOARDS[0]);
    let text = "concat(round(pop_max, 1), ' ', name)";
    let places = open_label(&mut h, text);
    let lay = label_layout(&h, text);
    let pop = lay.rect_of(&[0]).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, pop, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, pop, None);
    h.run_steps(3);
    tap_in_popover(&mut h, COPY_FIELD);
    assert_eq!(
        vale_app::clipboard::get().as_deref(),
        Some("round(pop_max, 1)")
    );
    // A long press in empty space at the end opens the edit menu.
    let end = stop(&lay, &[], 3) + vec2(60.0, 0.0);
    touch(&mut h, egui::TouchPhase::Start, end, None);
    h.run_steps(3);
    touch(&mut h, egui::TouchPhase::End, end, None);
    h.run_steps(3);
    tap(&mut h, PASTE);
    assert_eq!(
        label_text(&h, places),
        "concat(round(pop_max, 1), ' ', name, round(pop_max, 1))"
    );
    // Cut field takes the chip away, and the clipboard keeps its text.
    touch(&mut h, egui::TouchPhase::Start, pop, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, pop, None);
    h.run_steps(3);
    tap(&mut h, CUT_FIELD);
    assert_eq!(
        label_text(&h, places),
        "concat(' ', name, round(pop_max, 1))"
    );
    assert_eq!(
        vale_app::clipboard::get().as_deref(),
        Some("round(pop_max, 1)")
    );
}

#[test]
fn tap_on_expression_chip_opens_edit_menu() {
    use vale_app::ui::pad::widgets::CUT;
    let _clipboard = one_clipboard_test();
    let mut h = pad(BOARDS[0]);
    let text = "concat(name, pop_max * 2, pop_max)";
    let places = open_label(&mut h, text);
    let lay = label_layout(&h, text);
    let brk = lay.rect_of(&[1]).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, brk, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, brk, None);
    h.run_steps(3);
    tap(&mut h, CUT);
    assert_eq!(label_text(&h, places), "concat(name, pop_max)");
}

#[test]
fn decimal_places_write_round() {
    use vale_app::ui::pad::chip_popover::DECIMAL_PLACES;
    let mut h = pad(BOARDS[0]);
    let places = open_chip(&mut h, "pop_max");
    let plus = format!("Increase {DECIMAL_PLACES}");
    tap(&mut h, &plus);
    assert_eq!(label_text(&h, places), "round(pop_max)");
    tap(&mut h, &plus);
    assert_eq!(label_text(&h, places), "round(pop_max, 1)");
    screenshot::save(&mut h, "pad-label-text-popover");
    tap(&mut h, &format!("Decrease {DECIMAL_PLACES}"));
    tap(&mut h, &format!("Decrease {DECIMAL_PLACES}"));
    assert_eq!(label_text(&h, places), "pop_max");
}

#[test]
fn label_field_and_popover_stay_above_bar() {
    use vale_app::ui::pad::chip_popover::DECIMAL_PLACES;
    use vale_app::ui::pad::label_text::{LABEL_TEXT, bar_top};
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        open_chip(&mut h, "pop_max");
        let floor = bar_top(&h.ctx);
        let field = control(&h, LABEL_TEXT).unwrap();
        assert!(field.bottom() <= floor, "{what}: {field:?} {floor}");
        let plus = control(&h, &format!("Increase {DECIMAL_PLACES}"));
        assert!(plus.unwrap().bottom() <= floor, "{what}");
    }
}

#[test]
fn thousands_separator_writes_format_number() {
    use vale_app::ui::pad::chip_popover::THOUSANDS;
    let mut h = pad(BOARDS[0]);
    let places = open_chip(&mut h, "pop_max");
    tap(&mut h, THOUSANDS);
    assert_eq!(label_text(&h, places), "format_number(pop_max, 0)");
}

#[test]
fn case_writes_upper() {
    use vale_app::ui::pad::chip_popover::CASES;
    let mut h = pad(BOARDS[0]);
    let places = open_chip(&mut h, "concat(name, ' x')");
    tap(&mut h, CASES[1]);
    assert_eq!(label_text(&h, places), "concat(upper(name), ' x')");
}

#[test]
fn when_empty_uses_another_field() {
    use vale_app::ui::pad::chip_popover::{WHEN_EMPTY, use_field};
    let mut h = pad(BOARDS[0]);
    let places = open_chip(&mut h, "name");
    tap(&mut h, WHEN_EMPTY);
    tap_in_popover(&mut h, &use_field("adm0name"));
    assert_eq!(label_text(&h, places), "coalesce(name, adm0name)");
}

#[test]
fn remove_field_deletes_chip() {
    use vale_app::ui::pad::chip_popover::REMOVE_FIELD;
    let mut h = pad(BOARDS[0]);
    let places = open_chip(&mut h, "concat(name, ' x')");
    tap_in_popover(&mut h, REMOVE_FIELD);
    assert_eq!(label_text(&h, places), "' x'");
    assert!(control(&h, REMOVE_FIELD).is_none());
}

#[test]
fn the_font_row_asks_for_the_font_picker() {
    use vale_app::ui::pad::fonts::FONT;
    let font = |h: &Pad, id| h.state().doc.entry(id).unwrap().style.label.font.clone();
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let places = vector(&h, "Places");
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Places");
        scroll_to_control(&mut h, FONT);
        check_controls(&h, &what);
        tap(&mut h, FONT);
        assert!(
            h.state()
                .actions
                .contains(&Action::PickFont(FontTarget::Layer(places))),
            "{what}"
        );
        assert_eq!(h.state().pad.page, None, "{what}");

        // The picker gives a family.
        let pick = |h: &mut Pad, family: &str| {
            h.state_mut()
                .run_action(Action::SetFont(FontTarget::Layer(places), family.into()));
            h.run_steps(3);
        };
        pick(&mut h, "Noto Sans");
        assert_eq!(font(&h, places), None, "{what}");
        // A family that the device does not have gives a warning.
        pick(&mut h, "Lora");
        assert_eq!(font(&h, places).as_deref(), Some("Lora"), "{what}");
        scroll_to_control(&mut h, FONT);
        let warning = "Font Lora is missing. Labels use Noto Sans.";
        assert!(h.query_by_label(warning).is_some(), "{what}");
        screenshot::save(&mut h, &format!("pad-font-row-{}", size.0));
    }
}

/// The screens of the Measure tool, and their safe areas: the bands at the
/// top, the right, the bottom, and the left.
fn measure_screens() -> Vec<((f32, f32), [f32; 4])> {
    let mut screens: Vec<_> = BOARDS.iter().map(|&size| (size, [0.0; 4])).collect();
    screens.push(((1133.0, 744.0), [0.0; 4]));
    screens.extend(IPHONES.map(|((w, h), safe)| ((w as f32, h as f32), safe)));
    screens
}

/// The layout of a world with a height layer, on a screen with a safe area.
fn safe_pad(size: (f32, f32), [top, right, bottom, left]: [f32; 4]) -> Pad {
    let mut h = pad(size);
    let insets = egui::epaint::MarginF32 {
        left,
        right,
        top,
        bottom,
    };
    h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(insets));
    h.run_steps(3);
    h
}

fn toggled(h: &Pad, name: &str) -> Option<bool> {
    let node = h.query_by_label(name)?;
    Some(node.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True))
}

fn disabled(h: &Pad, name: &str) -> bool {
    h.get_by_label(name).accesskit_node().is_disabled()
}

/// Makes sure that each control is inside the safe area.
fn check_safe(h: &Pad, size: (f32, f32), [top, right, bottom, left]: [f32; 4], what: &str) {
    let top = top.max(BANDS.0);
    let bottom = size.1 - bottom.max(BANDS.1);
    for c in &h.state().pad.controls {
        let r = c.rect;
        let inside = r.top() >= top
            && r.bottom() <= bottom
            && r.left() >= left
            && r.right() <= size.0 - right;
        assert!(inside, "{what}: {} is {r:?}", c.name);
    }
}

/// Scrolls the tool strip down, and then up, until a cell shows in full.
/// Scrolls the tool column of a short screen to its end, where the
/// controls of the tool are.
fn scroll_column_to_end(h: &mut Pad) {
    for _ in 0..4 {
        let rects = h.state().pad.rects.unwrap();
        if rects.row || rects.column_content <= rects.tools.height() + 0.5 {
            return;
        }
        // The column holds its cells to the right of the band of the
        // system.
        let column = rects.tools;
        let from = pos2(column.right() - 28.0, column.bottom() - 10.0);
        drag(h, from, pos2(from.x, column.top() + 10.0), None);
    }
}

fn scroll_strip_to(h: &mut Pad, name: &str) {
    for i in 0..10 {
        let rects = h.state().pad.rects.unwrap();
        let strip = rects.tools;
        if control(h, name).is_some_and(|r| strip.contains_rect(r)) {
            return;
        }
        let d = if i < 5 { -120.0 } else { 120.0 };
        // A row scrolls from side to side.
        let along = if rects.row {
            vec2(d, 0.0)
        } else {
            vec2(0.0, d)
        };
        // The strip at the left edge holds its cells to the right of the
        // band of the system.
        let middle = pos2(strip.right() - strip.height().min(30.0), strip.center().y);
        let middle = if rects.row { strip.center() } else { middle };
        let from = middle - along / 2.0;
        drag(h, from, from + along, None);
    }
}

#[test]
fn the_measure_cell_of_the_tool_strip_opens_the_tool_with_any_layer_on_each_screen() {
    use vale_store::GeometryKind;
    for (size, safe) in measure_screens() {
        let mut h = safe_pad(size, safe);
        let height = h.state().doc.project.rasters()[0].id;
        let mut layers = vec![None, Some(LayerRef::Raster(height))];
        for kind in [
            GeometryKind::Line,
            GeometryKind::Point,
            GeometryKind::Polygon,
        ] {
            let id = h.state_mut().doc.add_layer(kind);
            layers.push(Some(LayerRef::Vector(id)));
        }
        for layer in layers {
            let what = format!("{size:?} with {layer:?}");
            h.state_mut().select(layer);
            h.run_steps(2);
            assert!(!h.state().globe.measuring(), "{what}");
            scroll_strip_to(&mut h, MEASURE);
            let strip = h.state().pad.rects.unwrap().tools;
            let cell = control(&h, MEASURE).unwrap_or_else(|| panic!("{what}"));
            assert!(strip.contains_rect(cell), "{what}");
            assert!(cell.width() >= 44.0 && cell.height() >= 44.0, "{what}");
            // The cell comes after Move.
            if let Some(pan) = control(&h, "Pan") {
                let row = h.state().pad.rects.unwrap().row;
                let after = if row {
                    pan.right() <= cell.left()
                } else {
                    pan.bottom() <= cell.top()
                };
                assert!(after, "{what}");
            }
            assert!(!disabled(&h, MEASURE), "{what}");
            quick_tap(&mut h, MEASURE);
            assert!(h.state().globe.measuring(), "{what}");
            assert_eq!(toggled(&h, MEASURE), Some(true), "{what}");
            // No other cell of the tool strip is active.
            for name in ["Pan", SCULPT, TERRAIN, VECTOR] {
                assert_ne!(toggled(&h, name), Some(true), "{what}: {name}");
            }
            // A disabled cell is not in the list of the controls, so the
            // path gets three points.
            let center = pos2(size.0 / 2.0, size.1 / 2.0);
            for offset in [vec2(-50.0, -40.0), vec2(50.0, -40.0), vec2(0.0, 50.0)] {
                finger_tap(&mut h, center + offset);
            }
            assert_eq!(h.state().measure.points.len(), 3, "{what}");
            scroll_column_to_end(&mut h);
            let card = context_card(&h);
            for name in [SNAP, CLEAR_PATH] {
                let rect = control(&h, name).unwrap_or_else(|| panic!("{what}: {name}"));
                assert!(card.contains_rect(rect), "{what}");
            }
            for name in ["Close path", "Remove point"] {
                assert!(control(&h, name).is_none(), "{what}: {name}");
            }
            check_controls(&h, &format!("{what} with Measure"));
            check_safe(&h, size, safe, &what);
            let screen = Rect::from_min_size(Pos2::ZERO, size.into());
            for card in cards(&h) {
                assert!(screen.contains_rect(card), "{what}: {card:?}");
            }
            // Move leaves the tool and clears the path.
            scroll_strip_to(&mut h, "Pan");
            quick_tap(&mut h, "Pan");
            assert!(!h.state().globe.measuring(), "{what}");
            assert_eq!(h.state().globe.tool, Tool::Pan, "{what}");
            assert!(h.state().measure.is_empty(), "{what}");
        }
    }
}

#[test]
fn the_cells_of_the_measure_card_act_on_the_path() {
    let screens = [
        (BOARDS[0], [0.0; 4]),
        ((393.0, 852.0), [59.0, 0.0, 34.0, 0.0]),
        ((852.0, 393.0), [0.0, 59.0, 21.0, 59.0]),
    ];
    for (size, safe) in screens {
        let what = format!("{size:?}");
        let mut h = safe_pad(size, safe);
        h.state_mut().select(None);
        h.run_steps(2);
        scroll_strip_to(&mut h, MEASURE);
        quick_tap(&mut h, MEASURE);
        // With no points, the readout is the readout of the place.
        let value = h.state().readout_value();
        let place = readout_text(h.state().cursor_lonlat, value.as_deref());
        assert_eq!(readout_line(h.state()), place, "{what}");
        assert!(disabled(&h, CLEAR_PATH), "{what}");
        let center = pos2(size.0 / 2.0, size.1 / 2.0);
        for offset in [vec2(-50.0, -40.0), vec2(50.0, -40.0), vec2(0.0, 50.0)] {
            finger_tap(&mut h, center + offset);
        }
        assert_eq!(h.state().measure.points.len(), 3, "{what}");
        let text = readout_line(h.state());
        assert!(text.starts_with("Length "), "{what}: {text}");
        assert_eq!(Some(text), h.state().measure_readout(), "{what}");

        // A tap on the first point closes the path.
        finger_tap(&mut h, center + vec2(-50.0, -40.0));
        assert!(h.state().measure.closed, "{what}");
        let text = readout_line(h.state());
        assert!(text.starts_with("Perimeter "), "{what}: {text}");
        // Undo reopens the path and removes a point, and redo puts them
        // back.
        tap(&mut h, "Undo");
        assert!(!h.state().measure.closed, "{what}");
        tap(&mut h, "Undo");
        assert_eq!(h.state().measure.points.len(), 2, "{what}");
        tap(&mut h, "Redo");
        tap(&mut h, "Redo");
        assert!(h.state().measure.closed, "{what}");
        assert!(disabled(&h, "Redo"), "{what}");
        scroll_strip_to(&mut h, CLEAR_PATH);
        tap(&mut h, CLEAR_PATH);
        assert!(h.state().measure.is_empty(), "{what}");
        assert!(disabled(&h, CLEAR_PATH), "{what}");
        tap(&mut h, "Undo");
        assert!(h.state().measure.closed, "{what}");

        let snap = h.state().globe.snap.on;
        scroll_strip_to(&mut h, SNAP);
        quick_tap(&mut h, SNAP);
        assert_eq!(h.state().globe.snap.on, !snap, "{what}");
        quick_tap(&mut h, SNAP);

        // A cell of the tool strip leaves the tool and clears the path.
        let height = h.state().doc.project.rasters()[0].id;
        h.state_mut().select(Some(LayerRef::Raster(height)));
        finger_tap(&mut h, center);
        assert!(!h.state().measure.is_empty(), "{what}");
        scroll_strip_to(&mut h, SCULPT);
        quick_tap(&mut h, SCULPT);
        assert!(!h.state().globe.measuring(), "{what}");
        assert!(h.state().measure.is_empty(), "{what}");
    }
}

#[test]
fn a_crossing_path_shows_the_perimeter_and_no_area_or_hint() {
    let mut h = safe_pad(BOARDS[0], [0.0; 4]);
    h.state_mut().select(None);
    h.state_mut().globe.snap.on = false;
    quick_tap(&mut h, MEASURE);
    let center = pos2(597.0, 417.0);
    let bow = [
        vec2(-60.0, -60.0),
        vec2(60.0, 60.0),
        vec2(60.0, -60.0),
        vec2(-60.0, 60.0),
    ];
    for offset in bow.into_iter().chain([bow[0]]) {
        finger_tap(&mut h, center + offset);
    }
    assert!(h.state().measure.closed);
    let text = readout_line(h.state());
    assert!(text.starts_with("Perimeter "), "{text}");
    assert!(!text.contains("Area") && !text.contains('·'), "{text}");
    assert!(h.query_by_label_contains("crosses").is_none());
}

#[test]
fn the_brush_button_of_the_measure_card_opens_the_snap_hint() {
    use vale_app::ui::pad::SNAP_HINT;
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let points = h.state_mut().doc.add_layer(vale_store::GeometryKind::Point);
        h.state_mut().select(Some(LayerRef::Vector(points)));
        h.run_steps(2);
        scroll_strip_to(&mut h, MEASURE);
        quick_tap(&mut h, MEASURE);
        tap(&mut h, "Brush settings");
        assert!(h.state().pad.is_open(Panel::Brush), "{what}");
        assert!(h.query_by_label(SNAP_HINT).is_some(), "{what}");
        for name in [SNAPPING, SNAP_DISTANCE, "Brush size"] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        check_controls(&h, &format!("{what} with the Brush panel"));
    }
}

#[test]
fn the_brush_panel_has_no_snap_settings() {
    use vale_app::ui::pad::SNAP_HINT;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let check = |h: &mut Pad, hint: bool, what: &str| {
        h.state_mut().pad.open(Panel::Brush);
        h.run_steps(2);
        for name in [SNAPPING, SNAP_DISTANCE] {
            assert!(control(h, name).is_none(), "{what}: {name}");
        }
        assert_eq!(h.query_by_label(SNAP_HINT).is_some(), hint, "{what}");
    };
    select_layer(&mut h, picks.line.layer);
    quick_tap(&mut h, VECTOR);
    check(&mut h, false, "the line tool");
    select_layer(&mut h, picks.polygon.layer);
    check(&mut h, false, "the polygon tool");
    choose_split(&mut h);
    check(&mut h, false, "Split");
    choose_vertex(&mut h);
    check(&mut h, false, "Vertex");
    select_layer(&mut h, picks.point.layer);
    quick_tap(&mut h, VECTOR);
    assert!(h.state().globe.placing());
    check(&mut h, true, "the point tool");
    h.state_mut().pad.close(Panel::Brush);
    h.run_steps(2);
    scroll_strip_to(&mut h, MEASURE);
    quick_tap(&mut h, MEASURE);
    check(&mut h, true, "Measure");
}

/// Two cells of a strip are in order: in a column, or in a row.
fn in_order(a: Rect, b: Rect) -> bool {
    a.bottom() <= b.top() || a.right() <= b.left()
}

#[test]
fn the_measure_cell_and_card_fit_in_the_atlas_on_each_screen() {
    use vale_app::ui::atlas::AtlasTool;
    for (size, safe) in measure_screens() {
        let what = format!("Atlas {size:?}");
        let mut h = safe_pad(size, safe);
        h.state_mut().workspace = Workspace::Atlas;
        vale_app::ui::atlas::add_frame(h.state_mut());
        h.run_steps(3);
        lower_sheet(&mut h);
        let strip = h.state().pad.rects.unwrap().tools;
        let names = ["Frame tool", "Select", "Vertex", "Pan", "Move", MEASURE];
        for name in names {
            scroll_strip_to(&mut h, name);
            let cell = control(&h, name).unwrap_or_else(|| panic!("{what}: {name}"));
            assert!(strip.contains_rect(cell), "{what}: {name}");
        }
        // On a short screen, the strip scrolls, and only some cells show.
        let cells: Vec<_> = names.iter().filter_map(|name| control(&h, name)).collect();
        assert!(cells.len() > 1, "{what}");
        for pair in cells.windows(2) {
            assert!(in_order(pair[0], pair[1]), "{what}");
        }
        quick_tap(&mut h, MEASURE);
        assert!(h.state().measuring(), "{what}");
        assert_eq!(h.state().atlas.tool, AtlasTool::Measure, "{what}");
        assert_eq!(toggled(&h, MEASURE), Some(true), "{what}");
        for name in ["Frame tool", "Select", "Vertex", "Pan", "Move"] {
            assert_ne!(toggled(&h, name), Some(true), "{what}: {name}");
        }
        assert!(!readout_line(h.state()).starts_with("Length"), "{what}");
        // On a short screen, the card scrolls, and the Brush button is
        // below its end. The tool column scrolls to its end.
        scroll_column_to_end(&mut h);
        let card = context_card(&h);
        let rects = h.state().pad.rects.unwrap();
        let all = rects.card_cells == 3 || !rects.row;
        let names: &[&str] = if all {
            &[SNAP, "Brush settings"]
        } else {
            &[SNAP]
        };
        for name in names {
            let rect = control(&h, name).unwrap_or_else(|| panic!("{what}: {name}"));
            assert!(card.contains_rect(rect), "{what}: {name}");
        }
        assert!(disabled(&h, CLEAR_PATH), "{what}");
        check_safe(&h, size, safe, &what);
        let screen = Rect::from_min_size(Pos2::ZERO, size.into());
        let r = h.state().pad.rects.unwrap();
        // The tool column holds the cells of the tool. In the row layout,
        // the two rows are in one card, and the cells of a row are `PAD`
        // inside it.
        let cells = |row: Rect| row.shrink2(vec2(0.0, 4.0));
        let card = if r.row { cells(card) } else { card };
        let mut cards = vec![r.workspace, r.actions, card];
        if r.row {
            cards.push(cells(r.tools));
        } else {
            assert!(r.tools.contains_rect(card), "{what}");
        }
        for (i, a) in cards.iter().enumerate() {
            assert!(screen.contains_rect(*a), "{what}: {a:?}");
            for b in &cards[i + 1..] {
                assert!(!a.intersects(*b), "{what}: {a:?} {b:?}");
            }
        }
        for c in &h.state().pad.controls {
            let r = c.rect;
            assert!(
                r.width() >= 44.0 && r.height() >= 44.0,
                "{what}: {}",
                c.name
            );
        }
        if all {
            tap(&mut h, "Brush settings");
            assert!(h.state().pad.is_open(Panel::Brush), "{what}");
            let hint = vale_app::ui::pad::SNAP_HINT;
            assert!(h.query_by_label(hint).is_some(), "{what}");
            check_safe(&h, size, safe, &format!("{what} with the Brush panel"));
        }
        // Frame leaves the tool.
        lower_sheet(&mut h);
        scroll_strip_to(&mut h, "Frame tool");
        quick_tap(&mut h, "Frame tool");
        assert_eq!(h.state().atlas.tool, AtlasTool::Frame, "{what}");
    }
}

#[test]
fn the_vertex_cell_and_card_fit_in_the_atlas_on_each_screen() {
    use vale_app::ui::atlas::AtlasTool;
    use vale_app::ui::pad::atlas::{SNAP_TO_LAYOUT, VERTEX};
    use vale_app::ui::pad::{DELETE_VERTEX, DESELECT};
    for (size, safe) in measure_screens() {
        let what = format!("Atlas {size:?}");
        let mut h = safe_pad(size, safe);
        h.state_mut().workspace = Workspace::Atlas;
        vale_app::ui::atlas::add_frame(h.state_mut());
        h.run_steps(3);
        lower_sheet(&mut h);
        scroll_strip_to(&mut h, VERTEX);
        quick_tap(&mut h, VERTEX);
        assert_eq!(h.state().atlas.tool, AtlasTool::Vertex, "{what}");
        assert_eq!(toggled(&h, VERTEX), Some(true), "{what}");
        h.state_mut().atlas.vertices = vec![(0, 0)];
        h.run_steps(2);
        lower_sheet(&mut h);
        scroll_column_to_end(&mut h);
        let names = [SNAP_TO_LAYOUT, DELETE_VERTEX, DESELECT];
        let cells = names.map(|name| control(&h, name).unwrap_or_else(|| panic!("{what}: {name}")));
        for pair in cells.windows(2) {
            assert!(in_order(pair[0], pair[1]), "{what}");
        }
        let card = cells[0].union(cells[2]);
        let r = h.state().pad.rects.unwrap();
        let mut cards = vec![r.workspace, r.actions];
        // In the row layout, the cells of the strip are `PAD` inside its
        // row.
        if r.row {
            cards.push(r.tools.shrink2(vec2(0.0, 4.0)));
        } else {
            assert!(r.tools.contains_rect(card), "{what}");
        }
        cards.extend(h.state().atlas.panel_rect);
        for other in cards {
            assert!(!card.intersects(other), "{what}: {card:?} {other:?}");
        }
        for c in &h.state().pad.controls {
            let r = c.rect;
            assert!(
                r.width() >= 44.0 && r.height() >= 44.0,
                "{what}: {}",
                c.name
            );
        }
        check_safe(&h, size, safe, &what);
        tap(&mut h, DELETE_VERTEX);
        assert!(h.state().atlas.vertices.is_empty(), "{what}");
        assert!(
            matches!(
                h.state().atlas.frame().and_then(|id| h.state().doc.project.atlas.frame(id)),
                Some(f) if f.shape.rings()[0].len() == 3
            ),
            "{what}"
        );
    }
}

#[test]
fn the_frame_strip_fits_in_the_atlas_on_each_screen() {
    use vale_app::ui::atlas::{AtlasSelection, AtlasTool};
    use vale_app::ui::pad::DESELECT;
    use vale_app::ui::select::DELETE;
    for (size, safe) in measure_screens() {
        let what = format!("Atlas {size:?}");
        let mut h = safe_pad(size, safe);
        h.state_mut().workspace = Workspace::Atlas;
        vale_app::ui::atlas::add_frame(h.state_mut());
        h.run_steps(3);
        lower_sheet(&mut h);
        h.state_mut().atlas.tool = AtlasTool::Frame;
        h.run_steps(3);
        scroll_column_to_end(&mut h);
        let names = [DELETE, DESELECT, "Cut", "Copy"];
        let cells = names.map(|name| control(&h, name).unwrap_or_else(|| panic!("{what}: {name}")));
        for pair in cells.windows(2) {
            assert!(in_order(pair[0], pair[1]), "{what}");
        }
        let card = cells[0].union(cells[3]);
        let r = h.state().pad.rects.unwrap();
        let mut cards = vec![r.workspace, r.actions];
        // In the row layout, the cells of the strip are `PAD` inside its
        // row.
        if r.row {
            cards.push(r.tools.shrink2(vec2(0.0, 4.0)));
        } else {
            assert!(r.tools.contains_rect(card), "{what}");
        }
        cards.extend(h.state().atlas.panel_rect);
        for other in cards {
            assert!(!card.intersects(other), "{what}: {card:?} {other:?}");
        }
        for c in &h.state().pad.controls {
            let r = c.rect;
            assert!(
                r.width() >= 44.0 && r.height() >= 44.0,
                "{what}: {}",
                c.name
            );
        }
        check_safe(&h, size, safe, &what);
        tap(&mut h, DELETE);
        assert_eq!(h.state().atlas.selection, AtlasSelection::None, "{what}");
        assert!(control(&h, DELETE).is_none(), "{what}");
        assert!(control(&h, DESELECT).is_none(), "{what}");
    }
}

/// The features of `select_pad`.
struct Picks {
    point: FeatureRef,
    /// A second point in the point layer, above and left of `point`.
    second: FeatureRef,
    line: FeatureRef,
    polygon: FeatureRef,
}

/// A world with a project file, one new layer of each geometry kind, and
/// the Select tool in the point layer. The other vector layers are hidden.
/// The point is at the middle of the canvas, the line is above it, and the
/// polygon is below it.
fn select_pad(view: WorldView, dir: &std::path::Path) -> (Pad, Picks) {
    use vale_store::{Feature, Geometry};
    let mut h = saved_pad(BOARDS[0], dir);
    let state = h.state_mut();
    let shown: Vec<_> = state.doc.project.layers().iter().map(|l| l.id).collect();
    for id in shown {
        state.doc.project.set_layer_visible(id, false);
    }
    let mut add = |id: Option<vale_store::LayerId>, kind, geometry| {
        let id = id.unwrap_or_else(|| state.doc.add_layer(kind));
        let feature = Feature::new(geometry, Default::default());
        let uuid = feature.uuid();
        assert!(state.doc.project.add_feature(id, feature));
        FeatureRef { layer: id, uuid }
    };
    let point = add(
        None,
        GeometryKind::Point,
        Geometry::Points(vec![[0.0, 0.0]]),
    );
    let second = add(
        Some(point.layer),
        GeometryKind::Point,
        Geometry::Points(vec![[-2.0, 2.0]]),
    );
    let line = add(
        None,
        GeometryKind::Line,
        Geometry::Lines(vec![vec![[-8.0, 10.0], [8.0, 10.0]]]),
    );
    let square = vec![[-10.0, -25.0], [10.0, -25.0], [10.0, -12.0], [-10.0, -12.0]];
    let polygon = add(
        None,
        GeometryKind::Polygon,
        Geometry::Polygons(vec![vec![square]]),
    );
    state.select(Some(LayerRef::Vector(point.layer)));
    state.globe.world_view = view;
    state.save_waiting().unwrap();
    h.run_steps(2);
    quick_tap(&mut h, select::TOOL);
    assert_eq!(h.state().globe.tool, Tool::Select);
    let center = h.state().globe.rect.center();
    let at = screen_at(&h, 0.0, 0.0);
    h.state_mut().globe.move_place(at, center);
    h.run_steps(2);
    let picks = Picks {
        point,
        second,
        line,
        polygon,
    };
    (h, picks)
}

/// The screen position of a place.
fn screen_at(h: &Pad, lon: f64, lat: f64) -> Pos2 {
    let dir = vale_app::globe::math::lonlat_to_dir(lon, lat);
    let pos = h.state().globe.project(dir);
    pos.unwrap_or_else(|| panic!("{lon}, {lat} does not show"))
}

fn finger_tap_at(h: &mut Pad, pos: Pos2) {
    touch(h, egui::TouchPhase::Start, pos, None);
    h.step();
    touch(h, egui::TouchPhase::End, pos, None);
    h.run_steps(3);
}

fn select_layer(h: &mut Pad, id: vale_store::LayerId) {
    h.state_mut().select(Some(LayerRef::Vector(id)));
    h.run_steps(2);
}

fn selection(h: &Pad) -> Vec<FeatureRef> {
    h.state().feature_selection.clone()
}

fn geometry_of(h: &Pad, f: FeatureRef) -> vale_store::Geometry {
    let layer = h.state().doc.project.layer(f.layer).unwrap();
    let feature = layer.features.iter().find(|x| x.uuid() == f.uuid).unwrap();
    feature.geometry.clone()
}

fn inside_polygon(g: &vale_store::Geometry, lon: f64, lat: f64) -> bool {
    use vale_app::globe::{math::lonlat_to_dir, vector};
    let vale_store::Geometry::Polygons(polygons) = g else {
        panic!("not a polygon");
    };
    polygons.iter().any(|p| {
        let rings: Vec<_> = (p.iter().enumerate())
            .map(|(i, r)| vector::ring(r, i > 0))
            .collect();
        vector::contains(&rings, lonlat_to_dir(lon, lat))
    })
}

/// A pen stroke through places.
fn pen_way(h: &mut Pad, way: &[[f64; 2]]) {
    let path: Vec<Pos2> = way.iter().map(|p| screen_at(h, p[0], p[1])).collect();
    pen_path(h, &path);
}

#[test]
fn a_stroke_from_an_outline_reshapes_the_polygon_in_one_undo_step() {
    use vale_app::ui::pad::RESHAPE;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    select_layer(&mut h, picks.polygon.layer);
    quick_tap(&mut h, VECTOR);
    assert_eq!(h.state().globe.tool, Tool::Polygon);
    assert!(!h.state().globe.line.reshape);
    tap(&mut h, RESHAPE);
    assert!(h.state().globe.line.reshape);
    assert_eq!(toggled(&h, RESHAPE), Some(true));
    check_controls(&h, "the polygon tool with Reshape");
    screenshot::save(&mut h, "pad-reshape-switch");
    h.state_mut().globe.snap.on = false;
    // The styles of the new layers go in the file first.
    step_and_save(&mut h, false);
    h.state_mut().save_waiting().unwrap();
    let before = geometry_of(&h, picks.polygon);
    let saved = saves(&h);

    // A bump out of the south side.
    pen_way(
        &mut h,
        &[[-4.0, -25.0], [-4.0, -29.0], [4.0, -29.0], [4.0, -25.0]],
    );
    for _ in 0..3 {
        step_and_save(&mut h, false);
    }
    assert_eq!(line_features(&h, picks.polygon.layer).len(), 1);
    let after = geometry_of(&h, picks.polygon);
    assert!(inside_polygon(&after, 0.0, -27.0));
    assert!(inside_polygon(&after, 0.0, -18.0));
    assert!(!inside_polygon(&before, 0.0, -27.0));
    assert_eq!(saves(&h), saved + 1);

    tap(&mut h, "Undo");
    assert_eq!(geometry_of(&h, picks.polygon), before);
    tap(&mut h, "Redo");
    assert_eq!(geometry_of(&h, picks.polygon), after);
}

#[test]
fn a_reshape_moves_a_shared_border_in_one_undo_step_while_shared_borders_is_on() {
    use vale_app::ui::pad::{RESHAPE, SHARED_BORDERS_SWITCH};
    use vale_store::{Feature, Geometry};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    // A neighbor south of the square shares its south side.
    let south = vec![[-10.0, -35.0], [10.0, -35.0], [10.0, -25.0], [-10.0, -25.0]];
    let feature = Feature::new(Geometry::Polygons(vec![vec![south]]), Default::default());
    let neighbor = FeatureRef {
        layer: picks.polygon.layer,
        uuid: feature.uuid(),
    };
    assert!(
        h.state_mut()
            .doc
            .project
            .add_feature(neighbor.layer, feature)
    );
    select_layer(&mut h, picks.polygon.layer);
    quick_tap(&mut h, VECTOR);
    tap(&mut h, RESHAPE);
    tap(&mut h, "Brush settings");
    assert_eq!(toggled(&h, SHARED_BORDERS_SWITCH), Some(true));
    assert!(!disabled(&h, SHARED_BORDERS_SWITCH));
    tap(&mut h, "Brush settings");
    h.state_mut().globe.snap.on = false;
    step_and_save(&mut h, false);
    h.state_mut().save_waiting().unwrap();
    let before = (geometry_of(&h, picks.polygon), geometry_of(&h, neighbor));
    let saved = saves(&h);

    // A bump out of the south side, into the neighbor.
    let bump = [[-4.0, -25.0], [-4.0, -29.0], [4.0, -29.0], [4.0, -25.0]];
    pen_way(&mut h, &bump);
    for _ in 0..3 {
        step_and_save(&mut h, false);
    }
    let after = (geometry_of(&h, picks.polygon), geometry_of(&h, neighbor));
    assert!(inside_polygon(&after.0, 0.0, -27.0));
    assert!(!inside_polygon(&after.1, 0.0, -27.0));
    assert!(inside_polygon(&after.1, 0.0, -32.0));
    assert!(inside_polygon(&after.1, -7.0, -26.0));
    assert_eq!(saves(&h), saved + 1);
    tap(&mut h, "Undo");
    assert_eq!(
        (geometry_of(&h, picks.polygon), geometry_of(&h, neighbor)),
        before
    );
    tap(&mut h, "Redo");
    assert_eq!(
        (geometry_of(&h, picks.polygon), geometry_of(&h, neighbor)),
        after
    );

    // With the switch off, only one of the two polygons changes. The
    // stroke starts on the shared border, so either can change.
    tap(&mut h, "Brush settings");
    tap(&mut h, SHARED_BORDERS_SWITCH);
    assert!(!h.state().globe.line.reshape_shared);
    tap(&mut h, "Brush settings");
    let bump = [[-8.0, -25.0], [-8.0, -27.0], [-6.0, -27.0], [-6.0, -25.0]];
    pen_way(&mut h, &bump);
    for _ in 0..3 {
        step_and_save(&mut h, false);
    }
    let changed = [
        geometry_of(&h, picks.polygon) != after.0,
        geometry_of(&h, neighbor) != after.1,
    ];
    assert_eq!(changed.iter().filter(|&&c| c).count(), 1, "{changed:?}");
}

#[test]
fn the_flyout_of_the_mode_cell_chooses_the_mode_of_the_polygon_tool_on_each_board() {
    use vale_app::globe::combine::PolygonMode;
    use vale_app::ui::pad::{POLYGON_MODE, POLYGON_MODES, RESHAPE};
    for size in BOARDS {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
        h.set_size(egui::vec2(size.0, size.1));
        h.run_steps(2);
        select_layer(&mut h, picks.polygon.layer);
        quick_tap(&mut h, VECTOR);
        assert_eq!(toggled(&h, POLYGON_MODE), Some(false), "{what}");
        let mode = |h: &Pad| h.state().globe.line.polygon_mode;
        let open = |h: &Pad| h.state().pad.flyouts.open == Some(Flyout::PolygonMode);
        let cell = |h: &Pad| control(h, POLYGON_MODE).unwrap().center();
        let row = |h: &Pad, name: &str| {
            control(h, name)
                .unwrap_or_else(|| panic!("{what}: no {name}"))
                .center()
        };

        // A finger opens the flyout and chooses a mode.
        let at = cell(&h);
        finger_tap_at(&mut h, at);
        assert!(open(&h), "{what}");
        let flyout = h.state().pad.flyouts.rect.unwrap();
        for (name, ..) in POLYGON_MODES {
            assert!(
                flyout.contains_rect(control(&h, name).unwrap()),
                "{what}: {name}"
            );
        }
        check_controls(&h, &format!("{what}: the flyout of the polygon modes"));
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-polygon-modes");
        }
        let at = row(&h, "Add");
        finger_tap_at(&mut h, at);
        assert_eq!(mode(&h), PolygonMode::Add, "{what}");
        assert!(!open(&h), "{what}");
        assert_eq!(toggled(&h, POLYGON_MODE), Some(true), "{what}");

        // The pen.
        let at = cell(&h);
        pen_path(&mut h, &[at]);
        assert!(open(&h), "{what}");
        let at = row(&h, "Subtract");
        pen_path(&mut h, &[at]);
        assert_eq!(mode(&h), PolygonMode::Subtract, "{what}");
        // Reshape works in the New mode only.
        assert_eq!(toggled(&h, RESHAPE), Some(false), "{what}");

        // The mouse.
        click(&mut h, POLYGON_MODE);
        assert!(open(&h), "{what}");
        click(&mut h, "New");
        assert_eq!(mode(&h), PolygonMode::New, "{what}");

        // A second tap on the cell and a tap outside close the flyout.
        quick_tap(&mut h, POLYGON_MODE);
        assert!(open(&h), "{what}");
        quick_tap(&mut h, POLYGON_MODE);
        assert!(!open(&h), "{what}");
        quick_tap(&mut h, POLYGON_MODE);
        assert!(open(&h), "{what}");
        let away = h.state().globe.rect.center();
        finger_tap_at(&mut h, away);
        assert!(!open(&h), "{what}");
        assert_eq!(mode(&h), PolygonMode::New, "{what}");
    }
}

#[test]
fn the_context_strip_shows_only_the_controls_of_the_tool() {
    use vale_app::ui::pad::{POLYGON_MODE, RESHAPE};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let all = [
        SMOOTHING,
        SNAP,
        RESHAPE,
        TERRAIN_FIT,
        POLYGON_MODE,
        "Brush settings",
        STRIP_SIZE,
        STRIP_STRENGTH,
    ];
    let check = |h: &Pad, shown: &[&str], what: &str| {
        for name in all {
            let want = shown.contains(&name);
            assert_eq!(control(h, name).is_some(), want, "{what}: {name}");
        }
    };
    select_layer(&mut h, picks.polygon.layer);
    assert_eq!(h.state().globe.tool, Tool::Select);
    check(&h, &[], "the Select tool");
    quick_tap(&mut h, VECTOR);
    let polygon = [SMOOTHING, SNAP, RESHAPE, POLYGON_MODE, "Brush settings"];
    check(&h, &polygon, "the polygon tool");
    // The list of the modes stays open.
    quick_tap(&mut h, POLYGON_MODE);
    h.run_steps(5);
    assert_eq!(h.state().pad.flyouts.open, Some(Flyout::PolygonMode));
    quick_tap(&mut h, POLYGON_MODE);
    select_layer(&mut h, picks.line.layer);
    assert!(h.state().globe.lining());
    let line = [SMOOTHING, SNAP, RESHAPE, TERRAIN_FIT, "Brush settings"];
    check(&h, &line, "the line tool");
    select_layer(&mut h, picks.point.layer);
    quick_tap(&mut h, VECTOR);
    assert!(h.state().globe.placing());
    check(&h, &[SNAP, "Brush settings"], "the point tool");
    quick_tap(&mut h, "Pan");
    check(&h, &[], "the Move tool");
}

#[test]
fn the_selection_shows_in_each_tool() {
    use vale_app::ui::pad::MEASURE;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    select_layer(&mut h, picks.polygon.layer);
    h.state_mut().feature_selection = vec![picks.polygon];
    h.run_steps(2);
    // The wide gray line on the outline.
    let highlight = |h: &Pad| {
        painted_shapes(h).iter().any(|s| {
            matches!(s, egui::Shape::Path(p)
                if p.stroke.width == 3.0
                    && p.stroke.color == egui::epaint::ColorMode::Solid(theme::OUTLINE))
        })
    };
    assert!(highlight(&h), "the Select tool");
    for name in [VECTOR, "Pan", MEASURE] {
        quick_tap(&mut h, name);
        assert_eq!(h.state().feature_selection, vec![picks.polygon], "{name}");
        assert!(highlight(&h), "{name}");
    }
}

#[test]
fn the_context_strip_has_deselect_in_each_tool_while_features_are_selected() {
    use vale_app::ui::pad::{DESELECT, MEASURE};
    for size in BOARDS {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
        h.set_size(egui::vec2(size.0, size.1));
        select_layer(&mut h, picks.polygon.layer);
        // With no selection, there is no Deselect, and Move has no context
        // strip.
        assert!(control(&h, DESELECT).is_none(), "{what}");
        quick_tap(&mut h, "Pan");
        let r = h.state().pad.rects.unwrap();
        let tools_only = 12.0 + TOOLS as f32 * 44.0 + 0.5;
        assert!(
            r.brush.is_none() && (r.row || r.column_content <= tools_only),
            "{what}"
        );
        for name in [select::TOOL, "Pan", VECTOR, MEASURE] {
            quick_tap(&mut h, name);
            h.state_mut().feature_selection = vec![picks.polygon];
            h.run_steps(2);
            assert!(control(&h, DESELECT).is_some(), "{what}: {name}");
            check_controls(&h, &format!("{what}: Deselect in {name}"));
        }
        quick_tap(&mut h, VECTOR);
        tap(&mut h, DESELECT);
        assert!(h.state().feature_selection.is_empty(), "{what}");
        assert!(control(&h, DESELECT).is_none(), "{what}");
        assert_eq!(h.state().globe.tool, Tool::Polygon, "{what}");
    }
}

#[test]
fn a_hold_on_the_mode_cell_opens_the_flyout() {
    use vale_app::ui::pad::POLYGON_MODE;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    select_layer(&mut h, picks.polygon.layer);
    quick_tap(&mut h, VECTOR);
    hold_cell(&mut h, POLYGON_MODE);
    // The end of the hold is not a tap, so the flyout stays open.
    assert_eq!(h.state().pad.flyouts.open, Some(Flyout::PolygonMode));
}

#[test]
fn add_grows_only_the_polygon_that_the_stroke_reaches_first() {
    use vale_app::globe::combine::PolygonMode;
    use vale_store::{Feature, Geometry};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let id = picks.polygon.layer;
    // A second polygon east of the square.
    let east = vec![[20.0, -25.0], [30.0, -25.0], [30.0, -12.0], [20.0, -12.0]];
    let feature = Feature::new(Geometry::Polygons(vec![vec![east]]), Default::default());
    let east = FeatureRef {
        layer: id,
        uuid: feature.uuid(),
    };
    assert!(h.state_mut().doc.project.add_feature(id, feature));
    select_layer(&mut h, id);
    quick_tap(&mut h, VECTOR);
    h.state_mut().globe.line.polygon_mode = PolygonMode::Add;
    h.state_mut().globe.snap.on = false;
    let before = geometry_of(&h, east);
    // From the gap, west into the square, and then east into the other
    // polygon.
    pen_way(
        &mut h,
        &[
            [15.0, -20.0],
            [5.0, -20.0],
            [5.0, -17.0],
            [25.0, -17.0],
            [25.0, -20.0],
        ],
    );
    h.run_steps(3);
    assert!(inside_polygon(&geometry_of(&h, picks.polygon), 15.0, -18.5));
    assert_eq!(geometry_of(&h, east), before);
    assert_eq!(line_features(&h, id).len(), 2);
}

#[test]
fn add_and_subtract_change_polygons_in_one_undo_step_each() {
    use vale_app::globe::combine::PolygonMode;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    select_layer(&mut h, picks.polygon.layer);
    quick_tap(&mut h, VECTOR);
    h.state_mut().globe.line.polygon_mode = PolygonMode::Add;
    h.state_mut().globe.snap.on = false;
    step_and_save(&mut h, false);
    h.state_mut().save_waiting().unwrap();
    let before = geometry_of(&h, picks.polygon);
    let stroke = |h: &mut Pad, way: &[[f64; 2]]| {
        let saved = saves(h);
        pen_way(h, way);
        for _ in 0..3 {
            step_and_save(h, false);
        }
        assert_eq!(saves(h), saved + 1);
        assert_eq!(line_features(h, picks.polygon.layer).len(), 1);
        geometry_of(h, picks.polygon)
    };
    let undo_redo = |h: &mut Pad, before: &vale_store::Geometry, after: &vale_store::Geometry| {
        tap(h, "Undo");
        assert_eq!(&geometry_of(h, picks.polygon), before);
        tap(h, "Redo");
        assert_eq!(&geometry_of(h, picks.polygon), after);
    };

    // Add, from the east into the square and back out. The stroke starts
    // away from the polygon.
    let added = stroke(
        &mut h,
        &[[16.0, -18.0], [5.0, -18.0], [5.0, -14.0], [16.0, -14.0]],
    );
    assert!(inside_polygon(&added, 13.0, -16.0));
    assert!(inside_polygon(&added, -5.0, -20.0));
    undo_redo(&mut h, &before, &added);

    // Subtract, through the polygon.
    h.state_mut().globe.line.polygon_mode = PolygonMode::Subtract;
    let cut = stroke(
        &mut h,
        &[[-2.0, -28.0], [2.0, -28.0], [2.0, -9.0], [-2.0, -9.0]],
    );
    let vale_store::Geometry::Polygons(parts) = &cut else {
        panic!("not a polygon");
    };
    assert_eq!(parts.len(), 2);
    assert!(!inside_polygon(&cut, 0.0, -18.0));
    assert!(inside_polygon(&cut, -6.0, -18.0));
    undo_redo(&mut h, &added, &cut);

    // Subtract inside the polygon cuts a hole.
    let holed = stroke(
        &mut h,
        &[[-8.0, -22.0], [-4.0, -22.0], [-4.0, -16.0], [-8.0, -16.0]],
    );
    let vale_store::Geometry::Polygons(parts) = &holed else {
        panic!("not a polygon");
    };
    assert_eq!(parts.iter().map(|p| p.len()).sum::<usize>(), 3);
    assert!(!inside_polygon(&holed, -6.0, -19.0));
    assert!(inside_polygon(&holed, -9.0, -19.0));
    undo_redo(&mut h, &cut, &holed);
}

#[test]
fn with_reshape_a_stroke_from_a_line_reshapes_it_and_other_strokes_draw_lines() {
    use vale_app::ui::pad::RESHAPE;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    select_layer(&mut h, picks.line.layer);
    quick_tap(&mut h, VECTOR);
    tap(&mut h, RESHAPE);
    h.state_mut().globe.snap.on = false;
    pen_way(
        &mut h,
        &[[-4.0, 10.0], [-4.0, 14.0], [4.0, 14.0], [4.0, 10.0]],
    );
    step_and_save(&mut h, false);
    assert_eq!(line_features(&h, picks.line.layer).len(), 1);
    let vale_store::Geometry::Lines(parts) = geometry_of(&h, picks.line) else {
        panic!("not a line");
    };
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0][0], [-8.0, 10.0]);
    assert_eq!(parts[0][parts[0].len() - 1], [8.0, 10.0]);
    assert!(parts[0].iter().any(|p| p[1] > 13.5));
    let reshaped = geometry_of(&h, picks.line);

    // A stroke away from the line draws a new line.
    pen_way(&mut h, &[[-4.0, 20.0], [4.0, 20.0]]);
    step_and_save(&mut h, false);
    assert_eq!(line_features(&h, picks.line.layer).len(), 2);

    // With Reshape off, a stroke from the line draws a new line too.
    tap(&mut h, RESHAPE);
    assert!(!h.state().globe.line.reshape);
    pen_way(&mut h, &[[0.0, 10.0], [0.0, 17.0]]);
    step_and_save(&mut h, false);
    assert_eq!(line_features(&h, picks.line.layer).len(), 3);
    assert_eq!(geometry_of(&h, picks.line), reshaped);
}

#[test]
fn a_finger_tap_selects_a_small_point_a_line_and_a_polygon_in_each_view() {
    for view in WORLD_VIEWS {
        let dir = tempfile::tempdir().unwrap();
        let (mut h, picks) = select_pad(view, dir.path());
        let point = screen_at(&h, 0.0, 0.0);
        // A finger reaches farther than a pen.
        let off = point + vec2(18.0, 0.0);
        pen_tap_at(&mut h, off);
        assert_eq!(selection(&h), [], "{view:?}");
        finger_tap_at(&mut h, off);
        assert_eq!(selection(&h), [picks.point], "{view:?}");
        // A tap selects in the selected layer only.
        let line = screen_at(&h, 2.0, 10.0) - vec2(0.0, 10.0);
        finger_tap_at(&mut h, line);
        assert_eq!(selection(&h), [], "{view:?}");
        select_layer(&mut h, picks.line.layer);
        finger_tap_at(&mut h, line);
        assert_eq!(selection(&h), [picks.line], "{view:?}");
        // Another layer clears the selection.
        select_layer(&mut h, picks.polygon.layer);
        assert_eq!(selection(&h), [], "{view:?}");
        let inside = screen_at(&h, -2.0, -18.0);
        finger_tap_at(&mut h, inside);
        assert_eq!(selection(&h), [picks.polygon], "{view:?}");
        // A tap on empty ground clears the selection.
        let empty = screen_at(&h, 30.0, 0.0);
        finger_tap_at(&mut h, empty);
        assert_eq!(selection(&h), [], "{view:?}");
    }
}

#[test]
fn a_pen_drag_makes_a_box_and_a_finger_drag_moves_the_view() {
    for view in WORLD_VIEWS {
        let dir = tempfile::tempdir().unwrap();
        let (mut h, picks) = select_pad(view, dir.path());
        // The box holds the two points and crosses the line between its
        // vertices.
        let (from, to) = (screen_at(&h, -3.0, 14.0), screen_at(&h, 3.0, -3.0));
        drag(&mut h, from, to, Some(0.5));
        let mut found = selection(&h);
        found.sort_by_key(|f| f.uuid);
        let mut points = [picks.point, picks.second];
        points.sort_by_key(|f| f.uuid);
        assert_eq!(found, points, "{view:?}");
        select_layer(&mut h, picks.line.layer);
        drag(&mut h, from, to, Some(0.5));
        assert_eq!(selection(&h), [picks.line], "{view:?}");
        let before = screen_at(&h, 0.0, 0.0);
        drag(&mut h, from, from + vec2(80.0, 0.0), None);
        assert_ne!(screen_at(&h, 0.0, 0.0), before, "{view:?}");
        assert_eq!(selection(&h), [picks.line], "{view:?}");
    }
}

#[test]
fn a_pen_drag_on_a_selected_point_moves_it_in_one_undo_step() {
    use vale_store::Geometry;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let point = screen_at(&h, 0.0, 0.0);
    finger_tap_at(&mut h, point);
    assert_eq!(selection(&h), [picks.point]);
    let saved = saves(&h);
    let to = point + vec2(60.0, 30.0);
    drag(&mut h, point, to, Some(0.5));
    assert_eq!(saves(&h), saved + 1);
    let features = line_features(&h, picks.point.layer);
    assert_eq!(features.len(), 2);
    assert_eq!(features[0].uuid(), picks.point.uuid);
    let Geometry::Points(points) = &features[0].geometry else {
        panic!("not a point");
    };
    let p = points[0];
    let moved = screen_at(&h, p[0], p[1]);
    assert!(moved.distance(to) < 0.5, "{moved:?} {to:?}");
    // The move made no box, so the selection stays.
    assert_eq!(selection(&h), [picks.point]);
    h.state_mut().undo();
    h.run_steps(2);
    let features = line_features(&h, picks.point.layer);
    assert_eq!(features[0].geometry, Geometry::Points(vec![[0.0, 0.0]]));
}

#[test]
fn a_selection_opens_no_card_over_the_canvas() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let at = screen_at(&h, 0.0, 0.0);
    finger_tap_at(&mut h, at);
    assert_eq!(selection(&h), [picks.point]);
    assert!(h.state().pad.panels.is_empty());
    assert!(h.state().selection_form.is_none());
    assert!(control(&h, "name").is_none());
    assert!(control(&h, SHOW_IN_TABLE).is_none());
    // The one control of the selection is in the card below the strip.
    let card = context_card(&h);
    assert!(card.contains_rect(control(&h, select::DELETE).unwrap()));
}

#[test]
fn the_select_card_has_delete_selection_and_it_is_off_with_no_selection() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    assert!(disabled(&h, select::DELETE));
    let (from, to) = (screen_at(&h, -3.0, 14.0), screen_at(&h, 3.0, -3.0));
    drag(&mut h, from, to, Some(0.5));
    assert_eq!(selection(&h).len(), 2);
    assert!(!disabled(&h, select::DELETE));
    check_controls(&h, "the card of the Select tool");
    let saved = saves(&h);
    tap(&mut h, select::DELETE);
    assert_eq!(saves(&h), saved + 1);
    assert!(line_features(&h, picks.point.layer).is_empty());
    assert_eq!(line_features(&h, picks.line.layer).len(), 1);
    assert_eq!(selection(&h), []);
    assert!(disabled(&h, select::DELETE));
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(line_features(&h, picks.point.layer).len(), 2);
    // The other tools have no Delete selection.
    quick_tap(&mut h, "Pan");
    assert!(h.query_by_label(select::DELETE).is_none());
}

#[test]
fn merge_joins_two_provinces_into_the_feature_that_you_choose_in_one_undo_step() {
    use std::collections::HashSet;
    use vale_store::{Feature, Field, FieldType, Geometry, Value};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let id = picks.polygon.layer;
    let small = {
        let state = h.state_mut();
        let ring = vec![[10.0, -25.0], [16.0, -25.0], [16.0, -12.0], [10.0, -12.0]];
        let feature = Feature::new(Geometry::Polygons(vec![vec![ring]]), Default::default());
        let uuid = feature.uuid();
        let project = &mut state.doc.project;
        assert!(project.add_feature(id, feature));
        assert!(project.add_field(id, Field::new("name", FieldType::Text)));
        for (u, name) in [(picks.polygon.uuid, "Big"), (uuid, "Small")] {
            let one = HashSet::from([u]);
            let value = Value::Text(name.into());
            assert_eq!(project.set_attribute_of(id, &one, "name", &value), 1);
        }
        state.doc.entry_mut(id).unwrap().style.label.text = "'Isle ' || name".into();
        state.save_waiting().unwrap();
        uuid
    };
    select_layer(&mut h, id);
    assert!(disabled(&h, select::MERGE));
    h.state_mut().set_feature_selection(vec![FeatureRef {
        layer: id,
        uuid: small,
    }]);
    h.run_steps(2);
    assert!(disabled(&h, select::MERGE));
    let (from, to) = (screen_at(&h, -14.0, -8.0), screen_at(&h, 20.0, -28.0));
    drag(&mut h, from, to, Some(0.5));
    assert_eq!(selection(&h).len(), 2);
    assert!(!disabled(&h, select::MERGE));
    tap(&mut h, select::MERGE);
    // The list names each feature by the label text, the largest first.
    let big_row = control(&h, "Isle Big").unwrap();
    let small_row = control(&h, "Isle Small").unwrap();
    assert!(big_row.top() < small_row.top());
    let card = context_card(&h);
    assert!(big_row.left() > card.right());
    check_controls(&h, "the list of Merge");
    screenshot::save(&mut h, "pad-merge");
    let saved = saves(&h);
    tap(&mut h, "Isle Small");
    assert_eq!(saves(&h), saved + 1);
    assert!(!h.state().merging);
    let features = line_features(&h, id);
    assert_eq!(features.len(), 1);
    assert_eq!(features[0].uuid(), small);
    assert_eq!(
        features[0].attributes.get("name"),
        Some(&Value::Text("Small".into()))
    );
    let Geometry::Polygons(p) = &features[0].geometry else {
        panic!("not a polygon");
    };
    // The border between the two goes away.
    assert_eq!((p.len(), p[0].len()), (1, 1), "{p:?}");
    assert_eq!(
        selection(&h),
        [FeatureRef {
            layer: id,
            uuid: small
        }]
    );
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(line_features(&h, id).len(), 2);
}

#[test]
fn a_touch_outside_the_list_of_merge_closes_it() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    set_ranks(&mut h, &picks, [1.0, 2.0]);
    h.state_mut()
        .set_feature_selection(vec![picks.point, picks.second]);
    h.run_steps(2);
    tap(&mut h, select::MERGE);
    assert!(h.state().merging);
    assert!(control(&h, "Feature 1").is_some());
    let at = h.state().globe.rect.right_bottom() - vec2(40.0, 40.0);
    finger_tap_at(&mut h, at);
    assert!(!h.state().merging);
    assert!(control(&h, "Feature 1").is_none());
    assert_eq!(line_features(&h, picks.point.layer).len(), 2);
}

#[test]
fn merge_does_not_ask_when_the_features_have_the_same_attributes() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    set_ranks(&mut h, &picks, [3.0, 3.0]);
    h.state_mut()
        .set_feature_selection(vec![picks.second, picks.point]);
    h.run_steps(2);
    let saved = saves(&h);
    tap(&mut h, select::MERGE);
    assert!(!h.state().merging);
    assert!(control(&h, select::MERGE_TITLE).is_none());
    assert_eq!(saves(&h), saved + 1);
    let features = line_features(&h, picks.point.layer);
    assert_eq!(features.len(), 1);
    // The two points are of one size, so the first in the draw order stays.
    assert_eq!(features[0].uuid(), picks.point.uuid);
    assert_eq!(
        features[0].attributes.get("rank"),
        Some(&vale_store::Value::Number(3.0))
    );
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(line_features(&h, picks.point.layer).len(), 2);
}

/// Gives the two points of `select_pad` a field "rank" with two values.
fn set_ranks(h: &mut Pad, picks: &Picks, ranks: [f64; 2]) {
    use std::collections::HashSet;
    use vale_store::{Field, FieldType, Value};
    let id = picks.point.layer;
    let state = h.state_mut();
    let project = &mut state.doc.project;
    assert!(project.add_field(id, Field::new("rank", FieldType::Real)));
    for (f, rank) in [picks.point, picks.second].into_iter().zip(ranks) {
        let one = HashSet::from([f.uuid]);
        let value = Value::Number(rank);
        assert_eq!(project.set_attribute_of(id, &one, "rank", &value), 1);
    }
    state.save_waiting().unwrap();
    h.run_steps(2);
}

#[test]
fn the_attributes_button_opens_and_closes_the_inspector_and_it_stays_open_in_each_tool() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let open = |h: &Pad| panel(h, Panel::Attributes).is_some();
    open_panel(&mut h, select::ATTRIBUTES);
    assert!(open(&h));
    assert!(h.state().pad.is_open(Panel::Attributes));
    check_controls(&h, "the Attributes panel");
    // Select.
    let at = screen_at(&h, 0.0, 0.0);
    finger_tap_at(&mut h, at);
    assert!(open(&h));
    assert_eq!(
        h.state().selection_form.as_ref().unwrap().features,
        [picks.point]
    );
    // Draw: the line tool draws a line.
    select_layer(&mut h, picks.line.layer);
    quick_tap(&mut h, VECTOR);
    assert_eq!(h.state().globe.tool, Tool::Line);
    let lines = line_features(&h, picks.line.layer).len();
    let (from, to) = (screen_at(&h, -6.0, -4.0), screen_at(&h, 6.0, -4.0));
    drag(&mut h, from, to, Some(0.5));
    h.run_steps(4);
    assert_eq!(line_features(&h, picks.line.layer).len(), lines + 1);
    assert!(open(&h));
    // Paint: the brush paints the height layer.
    let raster = h.state().doc.project.rasters()[0].id;
    let layers = h.state().doc.project.layers();
    let height = layers.iter().find(|l| l.kind == LayerKind::Raster(raster));
    let height = height.unwrap().id;
    h.state_mut().doc.project.set_layer_visible(height, true);
    h.state_mut().select(Some(LayerRef::Raster(raster)));
    h.run_steps(2);
    quick_tap(&mut h, SCULPT);
    assert_eq!(h.state().globe.tool, Tool::Brush);
    drag(&mut h, from, to, Some(0.5));
    assert!(open(&h));
    open_panel(&mut h, select::ATTRIBUTES);
    assert!(!open(&h));
}

#[test]
fn with_one_feature_the_inspector_edits_each_attribute_in_one_undo_step() {
    use vale_store::{Field, FieldType, Value};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let id = picks.point.layer;
    let field = Field::new("people", FieldType::Integer);
    assert!(h.state_mut().doc.project.add_field(id, field));
    h.state_mut().save_waiting().unwrap();
    open_panel(&mut h, select::ATTRIBUTES);
    let at = screen_at(&h, 0.0, 0.0);
    finger_tap_at(&mut h, at);
    // A new point layer has a name field.
    let form = h.state().selection_form.as_ref().expect("no form");
    assert_eq!(form.features, [picks.point]);
    let names: Vec<_> = form.fields.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["name", "people"]);
    let saved = saves(&h);
    tap(&mut h, "name");
    h.event(egui::Event::Text("Avalon".into()));
    h.run_steps(2);
    // The change is one undo step when the field loses the focus.
    assert_eq!(saves(&h), saved);
    tap(&mut h, "people");
    assert_eq!(saves(&h), saved + 1);
    let attributes = |h: &Pad| line_features(h, id)[0].attributes.clone();
    assert_eq!(attributes(&h)["name"], Value::Text("Avalon".into()));
    // A value that is not of the field type has the warning color, and it
    // does not go in the feature.
    h.event(egui::Event::Text("many".into()));
    h.run_steps(2);
    let warned = painted_shapes(&h).iter().any(|shape| match shape {
        egui::Shape::Text(text) => {
            text.galley.text() == "many"
                && text
                    .galley
                    .job
                    .sections
                    .iter()
                    .all(|s| s.format.color == theme::WARN)
        }
        _ => false,
    });
    assert!(warned);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(saves(&h), saved + 1);
    assert_eq!(attributes(&h)["people"], Value::Null);
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(attributes(&h)["name"], Value::Null);
    let form = h.state().selection_form.as_ref().unwrap();
    assert_eq!(form.fields[0].text, "");
}

/// Adds point features far from the picks, with these names.
fn add_named_points(h: &mut Pad, id: vale_store::LayerId, names: &[&str]) {
    use vale_store::{Feature, Geometry, Value};
    for (i, name) in names.iter().enumerate() {
        let at = [40.0 + i as f64, -40.0];
        let attributes = [("name".to_owned(), Value::Text((*name).into()))];
        let feature = Feature::new(Geometry::Points(vec![at]), attributes.into());
        assert!(h.state_mut().doc.project.add_feature(id, feature));
    }
    h.state_mut().save_waiting().unwrap();
    h.run_steps(2);
}

#[test]
fn a_field_lists_the_values_of_the_layer_and_a_tap_on_a_value_is_one_undo_step() {
    use vale_store::Value;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let id = picks.point.layer;
    add_named_points(&mut h, id, &["small", "large", "Medium", "small"]);
    open_panel(&mut h, select::ATTRIBUTES);
    let at = screen_at(&h, 0.0, 0.0);
    finger_tap_at(&mut h, at);
    let form = h.state().selection_form.as_ref().expect("no form");
    assert_eq!(form.choices[0], ["large", "Medium", "small"]);
    let button = vale_app::ui::pad::widgets::choices_name("name");
    assert!(control(&h, &button).is_some());
    assert!(control(&h, "name: small").is_none());
    // The menu opens below the field.
    tap(&mut h, &button);
    let field = control(&h, "name").unwrap();
    let rows = ["name: large", "name: Medium", "name: small"].map(|r| control(&h, r).unwrap());
    assert!(rows.windows(2).all(|w| w[0].top() < w[1].top()));
    assert!(rows[0].top() >= field.bottom());
    check_controls(&h, "the list of values");
    assert_eq!(toggled(&h, "name: Medium"), Some(false));
    let saved = saves(&h);
    tap(&mut h, "name: Medium");
    let name = |h: &Pad| {
        let features = line_features(h, id);
        let feature = features.iter().find(|f| f.uuid() == picks.point.uuid);
        feature.unwrap().attributes["name"].clone()
    };
    assert_eq!(name(&h), Value::Text("Medium".into()));
    assert_eq!(saves(&h), saved + 1);
    assert!(control(&h, "name: small").is_none());
    // The mark shows the current value.
    tap(&mut h, &button);
    assert_eq!(toggled(&h, "name: Medium"), Some(true));
    assert_eq!(toggled(&h, "name: small"), Some(false));
    screenshot::save(&mut h, "pad-field-values");
    // A tap outside the menu closes it.
    tap(&mut h, "name");
    assert!(control(&h, "name: small").is_none());
    assert!(h.state().selection_form.as_ref().unwrap().open.is_none());
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(name(&h), Value::Null);
}

#[test]
fn a_field_with_no_values_or_with_too_many_values_has_no_list() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    open_panel(&mut h, select::ATTRIBUTES);
    let at = screen_at(&h, 0.0, 0.0);
    finger_tap_at(&mut h, at);
    let button = vale_app::ui::pad::widgets::choices_name("name");
    assert!(control(&h, "name").is_some());
    assert!(control(&h, &button).is_none());
    let names: Vec<String> = (0..=select::CHOICES).map(|i| format!("Town {i}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    add_named_points(&mut h, picks.point.layer, &names);
    finger_tap_at(&mut h, at);
    assert!(h.state().selection_form.as_ref().unwrap().choices[0].is_empty());
    assert!(control(&h, &button).is_none());
}

#[test]
fn the_inspector_shows_the_count_of_a_selection_and_an_empty_state() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _) = select_pad(WorldView::Globe, dir.path());
    open_panel(&mut h, select::ATTRIBUTES);
    assert!(h.query_by_label(select::NO_SELECTION).is_some());
    let (from, to) = (screen_at(&h, -3.0, 14.0), screen_at(&h, 3.0, -3.0));
    drag(&mut h, from, to, Some(0.5));
    assert_eq!(selection(&h).len(), 2);
    assert!(h.query_by_label(&select::title(2)).is_some());
    assert!(h.query_by_label(select::NO_SELECTION).is_none());
    assert!(control(&h, "name").is_some());
    tap(&mut h, DESELECT);
    assert!(h.query_by_label(select::NO_SELECTION).is_some());
}

#[test]
fn with_many_features_an_edit_of_a_field_sets_it_in_each_feature_in_one_undo_step() {
    use vale_store::{Field, FieldType, Value};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let id = picks.point.layer;
    let project = &mut h.state_mut().doc.project;
    assert!(project.add_field(id, Field::new("size", FieldType::Text)));
    for (f, name) in [(picks.point, "Avalon"), (picks.second, "Brook")] {
        let values = [
            ("name".to_owned(), Value::Text(name.into())),
            ("size".to_owned(), Value::Text("small".into())),
        ];
        assert!(project.set_attributes(id, f.uuid, values));
    }
    h.state_mut().save_waiting().unwrap();
    open_panel(&mut h, select::ATTRIBUTES);
    let (from, to) = (screen_at(&h, -3.0, 14.0), screen_at(&h, 3.0, -3.0));
    drag(&mut h, from, to, Some(0.5));
    assert_eq!(selection(&h).len(), 2);
    // A field with different values is empty and shows "Mixed".
    let form = h.state().selection_form.as_ref().expect("no form");
    assert_eq!(form.features.len(), 2);
    assert_eq!(
        (form.fields[0].text.as_str(), form.fields[0].mixed),
        ("", true)
    );
    assert_eq!(
        (form.fields[1].text.as_str(), form.fields[1].mixed),
        ("small", false)
    );
    let mixed = painted_shapes(&h).iter().any(|shape| match shape {
        egui::Shape::Text(text) => text.galley.text() == select::MIXED,
        _ => false,
    });
    assert!(mixed);
    screenshot::save(&mut h, "pad-mixed-field");
    let values = |h: &Pad, name: &str| -> Vec<Value> {
        let features = line_features(h, id);
        [picks.point, picks.second]
            .iter()
            .map(|f| features.iter().find(|x| x.uuid() == f.uuid).unwrap())
            .map(|x| x.attributes[name].clone())
            .collect()
    };
    // A mixed field that loses the focus with no edit changes nothing.
    let saved = saves(&h);
    tap(&mut h, "name");
    tap(&mut h, "size");
    assert_eq!(saves(&h), saved);
    let names = [Value::Text("Avalon".into()), Value::Text("Brook".into())];
    assert_eq!(values(&h, "name"), names);
    tap(&mut h, "name");
    h.event(egui::Event::Text("Camelot".into()));
    h.run_steps(2);
    tap(&mut h, "size");
    assert_eq!(saves(&h), saved + 1);
    assert_eq!(values(&h, "name"), vec![Value::Text("Camelot".into()); 2]);
    assert_eq!(values(&h, "size"), vec![Value::Text("small".into()); 2]);
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(values(&h, "name"), names);
}

#[test]
fn after_an_edit_a_tap_on_another_feature_puts_the_focus_in_the_same_field() {
    use vale_store::Value;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let id = picks.point.layer;
    open_panel(&mut h, select::ATTRIBUTES);
    let at = screen_at(&h, 0.0, 0.0);
    pen_tap_at(&mut h, at);
    tap(&mut h, "name");
    h.event(egui::Event::Text("Avalon".into()));
    h.run_steps(2);
    let name = |h: &Pad, f: FeatureRef| {
        let features = line_features(h, id);
        let feature = features.iter().find(|x| x.uuid() == f.uuid).unwrap();
        feature.attributes["name"].clone()
    };
    for (f, text) in [(picks.second, "Lyonesse"), (picks.point, "Ys")] {
        let [lon, lat] = if f == picks.point {
            [0.0, 0.0]
        } else {
            [-2.0, 2.0]
        };
        let at = screen_at(&h, lon, lat);
        pen_tap_at(&mut h, at);
        assert_eq!(selection(&h), [f]);
        assert!(h.ctx.memory(|m| m.focused()).is_some(), "{text}");
        h.event(egui::Event::Text(text.into()));
        h.run_steps(2);
    }
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(name(&h, picks.second), Value::Text("Lyonesse".into()));
    assert_eq!(name(&h, picks.point), Value::Text("AvalonYs".into()));
    // An empty selection ends the run of edits.
    tap(&mut h, DESELECT);
    let at = screen_at(&h, -2.0, 2.0);
    pen_tap_at(&mut h, at);
    assert!(no_keyboard(&h));
}

#[test]
fn below_600_points_the_inspector_is_a_sheet() {
    for size in BOARDS {
        let dir = tempfile::tempdir().unwrap();
        let (mut h, _) = select_pad(WorldView::Globe, dir.path());
        h.set_size(vec2(size.0, size.1));
        h.run_steps(3);
        open_panel(&mut h, select::ATTRIBUTES);
        let rects = h.state().pad.rects.unwrap();
        let rect = panel(&h, Panel::Attributes).expect("no panel");
        if size.0 < 600.0 {
            assert_eq!(rect, sheet_panel(&rects), "{size:?}");
        } else {
            assert!(rects.sheet.is_none(), "{size:?}");
            assert_eq!(rect.right(), rects.screen.right(), "{size:?}");
        }
        check_controls(&h, &format!("{size:?}: Attributes"));
    }
}

#[test]
#[ignore = "gpu"]
fn manual_the_number_controls_of_the_brush_panel() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Raise");
    tap(&mut h, "Brush floor");
    tap(&mut h, "Brush ceiling");
    screenshot::save(&mut h, "numbers-limits");
    // A drag that moves away from the track is slower.
    let from = control(&h, "Brush size").unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, from, None);
    h.step();
    for at in [vec2(20.0, 0.0), vec2(40.0, 0.0), vec2(60.0, 200.0)] {
        touch(&mut h, egui::TouchPhase::Move, from + at, None);
        h.step();
    }
    screenshot::save(&mut h, "numbers-drag");
    touch(
        &mut h,
        egui::TouchPhase::End,
        from + vec2(60.0, 200.0),
        None,
    );
    h.run_steps(3);
    tap(&mut h, "Brush size value");
    screenshot::save(&mut h, "numbers-keypad");
    tap(&mut h, "Brush size value");
    // The bubble of the card goes past the open Brush panel.
    let from = control(&h, STRIP_SIZE).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, from, None);
    h.step();
    for at in [vec2(0.0, -20.0), vec2(0.0, -40.0)] {
        touch(&mut h, egui::TouchPhase::Move, from + at, None);
        h.step();
    }
    screenshot::save(&mut h, "numbers-card-drag");
    touch(&mut h, egui::TouchPhase::End, from + vec2(0.0, -40.0), None);
    h.run_steps(3);
}

#[test]
#[ignore = "gpu"]
fn manual_the_glass_knob_of_a_held_slider() {
    let mut h = gpu_pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    h.run_steps(3);
    screenshot::save(&mut h, "slider-rest");
    for (name, step) in [
        ("Brush size", vec2(-30.0, 0.0)),
        (STRIP_SIZE, vec2(0.0, 30.0)),
    ] {
        let from = control(&h, name).unwrap().center();
        touch(&mut h, egui::TouchPhase::Start, from, None);
        h.step();
        touch(&mut h, egui::TouchPhase::Move, from + step, None);
        h.run_steps(12);
        let file = if name == STRIP_SIZE {
            "slider-held-card"
        } else {
            "slider-held"
        };
        screenshot::save(&mut h, file);
        touch(&mut h, egui::TouchPhase::End, from + step, None);
        h.run_steps(12);
    }
}

#[test]
fn the_vector_cell_lists_the_tools_of_the_kind_of_the_selected_layer() {
    use vale_app::ui::pad::{POINT, SPLIT, VERTEX, vector_tools};
    let names = |kind| {
        vector_tools(kind)
            .iter()
            .map(|t| t.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(names(GeometryKind::Line), [LINE, VERTEX, SPLIT]);
    let brush = vale_app::ui::pad::POLYGON_BRUSH;
    assert_eq!(
        names(GeometryKind::Polygon),
        [POLYGON, brush, VERTEX, SPLIT]
    );
    assert_eq!(names(GeometryKind::Point), [POINT]);
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    for (layer, kind) in [
        (picks.line.layer, GeometryKind::Line),
        (picks.polygon.layer, GeometryKind::Polygon),
    ] {
        select_layer(&mut h, layer);
        quick_tap(&mut h, "Pan");
        quick_tap(&mut h, VECTOR);
        assert_eq!(h.state().pad.flyouts.open, None, "{kind:?}");
        // A second tap opens the list, with a row for each tool.
        quick_tap(&mut h, VECTOR);
        assert_eq!(h.state().pad.flyouts.open, Some(Flyout::Vector));
        screenshot::save(&mut h, &format!("pad-vector-{kind:?}"));
        let list = h.state().pad.flyouts.rect.expect("a list");
        for name in names(kind) {
            let row = control(&h, name).unwrap_or_else(|| panic!("{name}"));
            assert!(list.contains(row.center()), "{kind:?}: {name}");
        }
        tap(&mut h, SPLIT);
        assert_eq!(h.state().globe.tool, Tool::Split, "{kind:?}");
        assert_eq!(h.state().pad.flyouts.open, None);
        assert_eq!(h.state().pad.vector_face, Some(SPLIT));
        assert_eq!(toggled(&h, VECTOR), Some(true));
        // A hold opens the list too, and the tool that draws is in it.
        hold_cell(&mut h, VECTOR);
        assert_eq!(h.state().pad.flyouts.open, Some(Flyout::Vector));
        tap(&mut h, names(kind)[0]);
        assert_eq!(h.state().pad.vector_face, Some(names(kind)[0]));
    }
    // A point layer has one tool and no list.
    select_layer(&mut h, picks.point.layer);
    quick_tap(&mut h, VECTOR);
    quick_tap(&mut h, VECTOR);
    assert_eq!(h.state().globe.tool, Tool::Point);
    assert_eq!(h.state().pad.flyouts.open, None);
}

/// Chooses Split in the list of the Vector cell.
fn choose_split(h: &mut Pad) {
    use vale_app::ui::pad::SPLIT;
    hold_cell(h, VECTOR);
    tap(h, SPLIT);
    assert_eq!(h.state().globe.tool, Tool::Split);
}

#[test]
fn split_stays_the_tool_in_a_layer_that_has_it() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    select_layer(&mut h, picks.line.layer);
    choose_split(&mut h);
    select_layer(&mut h, picks.polygon.layer);
    assert_eq!(h.state().globe.tool, Tool::Split);
    // A point layer has no Split, so its tool that draws is the tool.
    select_layer(&mut h, picks.point.layer);
    assert_eq!(h.state().globe.tool, Tool::Point);
    select_layer(&mut h, picks.line.layer);
    assert_eq!(h.state().globe.tool, Tool::Line);
}

#[test]
fn the_context_strip_of_split_has_smoothing_and_snap() {
    use vale_app::ui::pad::{RESHAPE, SPLIT};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    select_layer(&mut h, picks.polygon.layer);
    choose_split(&mut h);
    for name in [SMOOTHING, SNAP] {
        assert!(control(&h, name).is_some(), "{name}");
    }
    for name in [RESHAPE, vale_app::ui::pad::POLYGON_MODE] {
        assert!(control(&h, name).is_none(), "{name}");
    }
    check_controls(&h, SPLIT);
}

#[test]
fn split_cuts_each_feature_that_the_stroke_crosses_in_one_undo_step() {
    use vale_store::{Feature, Field, FieldType, Geometry, Value};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let id = picks.polygon.layer;
    let state = h.state_mut();
    let project = &mut state.doc.project;
    assert!(project.add_field(id, Field::new("name", FieldType::Text)));
    let named = |name: &str| [("name".to_string(), Value::Text(name.into()))];
    assert!(project.set_attributes(id, picks.polygon.uuid, named("Vale")));
    let east = vec![vec![
        [12.0, -25.0],
        [20.0, -25.0],
        [20.0, -12.0],
        [12.0, -12.0],
    ]];
    let other = Feature::new(Geometry::Polygons(vec![east]), named("Ost").into());
    assert!(project.add_feature(id, other));
    // A third polygon away from the stroke stays.
    let away = vec![vec![
        [-30.0, -25.0],
        [-20.0, -25.0],
        [-20.0, -12.0],
        [-30.0, -12.0],
    ]];
    assert!(project.add_feature(
        id,
        Feature::new(Geometry::Polygons(vec![away]), named("Far").into())
    ));
    state.save_waiting().unwrap();
    select_layer(&mut h, id);
    choose_split(&mut h);
    h.state_mut().globe.snap.on = false;
    // The selection does not limit the split.
    h.state_mut().feature_selection = vec![picks.polygon];
    step_and_save(&mut h, false);
    let before = line_features(&h, id);
    assert_eq!(before.len(), 3);
    let saved = saves(&h);
    // From south to north across the two polygons in the east.
    pen_way(&mut h, &[[0.0, -28.0], [16.0, -18.0], [16.0, -9.0]]);
    for _ in 0..3 {
        step_and_save(&mut h, false);
    }
    assert_eq!(saves(&h), saved + 1);
    let after = line_features(&h, id);
    assert_eq!(after.len(), 5);
    let olds: Vec<_> = before.iter().map(|f| f.uuid()).collect();
    let new: Vec<_> = after.iter().filter(|f| !olds.contains(&f.uuid())).collect();
    assert_eq!(new.len(), 4);
    let names: Vec<_> = new.iter().map(|f| f.attributes["name"].clone()).collect();
    for name in ["Vale", "Ost"] {
        let n = names
            .iter()
            .filter(|v| **v == Value::Text(name.into()))
            .count();
        assert_eq!(n, 2, "{name}");
    }
    assert!(
        after
            .iter()
            .any(|f| f.attributes["name"] == Value::Text("Far".into()))
    );
    // The parts become the selection.
    let selected: Vec<_> = h.state().feature_selection.iter().map(|f| f.uuid).collect();
    let parts: Vec<_> = new.iter().map(|f| f.uuid()).collect();
    assert_eq!(selected, parts);
    // The two parts of the square share the cut.
    let vale: Vec<_> = (new.iter())
        .filter(|f| f.attributes["name"] == Value::Text("Vale".into()))
        .collect();
    let probes = [[-9.0, -24.0], [9.0, -13.0], [5.0, -20.0], [9.0, -24.0]];
    for p in probes {
        let n = vale
            .iter()
            .filter(|f| inside_polygon(&f.geometry, p[0], p[1]))
            .count();
        assert_eq!(n, 1, "{p:?}");
    }
    tap(&mut h, "Undo");
    assert_eq!(line_features(&h, id), before);
    tap(&mut h, "Redo");
    assert_eq!(line_features(&h, id), after);
}

#[test]
fn a_held_finger_adds_a_second_tap_makes_the_key_and_subtract_cuts_in_one_undo_step() {
    use vale_app::ui::select::{ADD_TO_SELECTION, SUBTRACT, Selectable};
    use vale_store::{Feature, Geometry};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let country = picks.polygon;
    let state = h.state_mut();
    let water = state.doc.add_layer(GeometryKind::Polygon);
    let lake = vec![vec![
        [-4.0, -21.0],
        [4.0, -21.0],
        [4.0, -16.0],
        [-4.0, -16.0],
    ]];
    let lake = Feature::new(Geometry::Polygons(vec![lake]), Default::default());
    let uuid = lake.uuid();
    assert!(state.doc.project.add_feature(water, lake));
    let lake = FeatureRef { layer: water, uuid };
    state.selectable = Selectable::Layers([country.layer, water].into());
    state.save_waiting().unwrap();
    step_and_save(&mut h, false);
    let on_lake = screen_at(&h, 0.0, -18.0);
    let pos = screen_at(&h, -8.0, -14.0);
    finger_tap_at(&mut h, pos);
    assert_eq!(selection(&h), [country]);
    assert!(disabled(&h, SUBTRACT));
    // A finger holds still, and a tap of the pen adds the lake.
    let held = screen_at(&h, 40.0, 30.0);
    finger(&mut h, 7, egui::TouchPhase::Start, held);
    h.run_steps(40);
    pen_tap_at(&mut h, on_lake);
    finger(&mut h, 7, egui::TouchPhase::End, held);
    h.run_steps(3);
    assert_eq!(selection(&h), [country, lake]);
    assert_eq!(h.state().key_feature(), None);
    // A second tap on the lake makes it the key.
    pen_tap_at(&mut h, on_lake);
    assert_eq!(selection(&h), [country, lake]);
    assert_eq!(h.state().key_feature(), Some(lake));
    assert!(!disabled(&h, SUBTRACT));
    screenshot::save(&mut h, "pad-select-key");
    let before = geometry_of(&h, country);
    let lake_before = geometry_of(&h, lake);
    let saved = saves(&h);
    tap(&mut h, SUBTRACT);
    for _ in 0..3 {
        step_and_save(&mut h, false);
    }
    assert_eq!(saves(&h), saved + 1);
    let after = geometry_of(&h, country);
    assert!(!inside_polygon(&after, 0.0, -18.0));
    assert!(inside_polygon(&after, -8.0, -18.0));
    assert_eq!(geometry_of(&h, lake), lake_before);
    tap(&mut h, "Undo");
    assert_eq!(geometry_of(&h, country), before);
    tap(&mut h, "Redo");
    assert_eq!(geometry_of(&h, country), after);
    // With Add, a tap takes a selected feature out.
    tap(&mut h, ADD_TO_SELECTION);
    assert!(h.state().select_add);
    finger_tap_at(&mut h, on_lake);
    assert_eq!(selection(&h), [country]);
    assert_eq!(h.state().key_feature(), None);
}

#[test]
fn undo_of_subtract_selects_the_key_and_the_cut_polygon_again() {
    use vale_app::ui::select::{SUBTRACT, Selectable};
    use vale_store::{Feature, Geometry};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let country = picks.polygon;
    let state = h.state_mut();
    let water = state.doc.add_layer(GeometryKind::Polygon);
    let lake = vec![vec![
        [-4.0, -21.0],
        [4.0, -21.0],
        [4.0, -16.0],
        [-4.0, -16.0],
    ]];
    let lake = Feature::new(Geometry::Polygons(vec![lake]), Default::default());
    let uuid = lake.uuid();
    assert!(state.doc.project.add_feature(water, lake));
    let lake = FeatureRef { layer: water, uuid };
    state.selectable = Selectable::Layers([country.layer, water].into());
    state.set_feature_selection(vec![country, lake]);
    state.key = Some(lake);
    step_and_save(&mut h, false);
    // The styles of the new layer wait for their save.
    h.state_mut().save_waiting().unwrap();
    let before = geometry_of(&h, country);
    tap(&mut h, SUBTRACT);
    step_and_save(&mut h, false);
    assert_ne!(geometry_of(&h, country), before);
    h.state_mut().set_feature_selection(Vec::new());
    step_and_save(&mut h, false);
    tap(&mut h, "Undo");
    step_and_save(&mut h, false);
    assert_eq!(geometry_of(&h, country), before);
    assert_eq!(selection(&h), [country, lake]);
    assert_eq!(h.state().key_feature(), Some(lake));
}

#[test]
fn split_cuts_a_line_into_two_lines_at_the_crossing() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let id = picks.line.layer;
    select_layer(&mut h, id);
    choose_split(&mut h);
    h.state_mut().globe.snap.on = false;
    step_and_save(&mut h, false);
    // A stroke that does not reach the line changes nothing, and the
    // selection stays.
    h.state_mut().feature_selection = vec![picks.line];
    pen_way(&mut h, &[[0.0, 2.0], [0.0, 6.0]]);
    step_and_save(&mut h, false);
    assert_eq!(line_features(&h, id).len(), 1);
    assert_eq!(h.state().feature_selection, vec![picks.line]);
    pen_way(&mut h, &[[0.0, 6.0], [0.0, 14.0]]);
    step_and_save(&mut h, false);
    let lines = line_features(&h, id);
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().all(|f| f.uuid() != picks.line.uuid));
    assert_eq!(h.state().feature_selection.len(), 2);
    let vale_store::Geometry::Lines(a) = &lines[0].geometry else {
        panic!("not a line");
    };
    let end = a[a.len() - 1].last().unwrap();
    // The line is an arc of a great circle, so it bends north of the
    // parallel.
    assert!(
        end[0].abs() < 0.05 && (end[1] - 10.0).abs() < 0.2,
        "{end:?}"
    );
    tap(&mut h, "Undo");
    assert_eq!(line_features(&h, id).len(), 1);
}

/// Chooses Vertex in the list of the Vector cell.
fn choose_vertex(h: &mut Pad) {
    use vale_app::ui::pad::VERTEX;
    hold_cell(h, VECTOR);
    tap(h, VERTEX);
    assert_eq!(h.state().globe.tool, Tool::Vertex);
}

/// `select_pad` with the Vertex tool in the polygon layer, with no
/// snapping, and the square of the layer as the edited feature.
fn vertex_pad(dir: &std::path::Path) -> (Pad, Picks) {
    let (mut h, picks) = select_pad(WorldView::Globe, dir);
    select_layer(&mut h, picks.polygon.layer);
    choose_vertex(&mut h);
    h.state_mut().globe.snap.on = false;
    let inside = screen_at(&h, 0.0, -18.0);
    finger_tap_at(&mut h, inside);
    assert_eq!(selection(&h), [picks.polygon]);
    (h, picks)
}

/// The distinct vertices of the outer ring of the first polygon.
fn outer_ring(g: &vale_store::Geometry) -> Vec<[f64; 2]> {
    let vale_store::Geometry::Polygons(p) = g else {
        panic!("not a polygon");
    };
    let mut ring = p[0][0].clone();
    if ring.len() > 1 && ring.first() == ring.last() {
        ring.pop();
    }
    ring
}

fn near(a: [f64; 2], b: [f64; 2], tolerance: f64) -> bool {
    (a[0] - b[0]).abs() <= tolerance && (a[1] - b[1]).abs() <= tolerance
}

/// A drag of the mouse from one screen point to another.
fn mouse_drag(h: &mut Pad, from: Pos2, to: Pos2) {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.event(egui::Event::PointerMoved(from));
    h.event(button(from, true));
    h.step();
    for i in 1..=6 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 6.0)));
        h.step();
    }
    h.event(button(to, false));
    h.run_steps(3);
}

#[test]
fn vertex_stays_the_tool_between_line_and_polygon_layers() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    select_layer(&mut h, picks.line.layer);
    choose_vertex(&mut h);
    assert!(h.state().globe.vertexing());
    select_layer(&mut h, picks.polygon.layer);
    assert_eq!(h.state().globe.tool, Tool::Vertex);
    select_layer(&mut h, picks.point.layer);
    assert_eq!(h.state().globe.tool, Tool::Point);
}

#[test]
fn the_card_of_vertex_has_its_buttons_at_touch_size() {
    use vale_app::ui::pad::{DELETE_VERTEX, MOVE_SHARED, SMOOTH_VERTICES};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _) = vertex_pad(dir.path());
    // Delete vertex and Smooth vertices are off with no selected vertex.
    assert!(control(&h, DELETE_VERTEX).is_none());
    let corner = screen_at(&h, 10.0, -12.0);
    finger_tap_at(&mut h, corner);
    assert_eq!(h.state().vertex_selection, [[10.0, -12.0]]);
    assert!(control(&h, SMOOTH_VERTICES).is_none());
    for name in [SNAP, MOVE_SHARED, DELETE_VERTEX] {
        assert!(control(&h, name).is_some(), "{name}");
    }
    check_controls(&h, "the Vertex tool");
    screenshot::save(&mut h, "pad-vertex");
    // The switch is on by default, and a tap turns it off.
    assert!(h.state().globe.vertex.shared);
    assert_eq!(toggled(&h, MOVE_SHARED), Some(true));
    tap(&mut h, MOVE_SHARED);
    assert!(!h.state().globe.vertex.shared);
    // The Brush panel has the smoothing, and the Snap panel has the snap
    // settings.
    tap(&mut h, "Brush settings");
    assert!(row_of(&h, "Line smoothing").is_some());
    assert!(row_of(&h, SNAPPING).is_none());
    long_press(&mut h, SNAP);
    for name in [SNAPPING, SNAP_DISTANCE] {
        assert!(row_of(&h, name).is_some(), "{name}");
    }
    check_controls(&h, "the Vertex tool with the Snap panel");
}

#[test]
fn a_finger_a_pen_and_the_mouse_move_a_vertex_in_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = vertex_pad(dir.path());
    let corners: [[f64; 2]; 3] = [[10.0, -12.0], [-10.0, -12.0], [10.0, -25.0]];
    for (i, (corner, pointer)) in corners
        .into_iter()
        .zip(["finger", "pen", "mouse"])
        .enumerate()
    {
        let before = geometry_of(&h, picks.polygon);
        let to = [corner[0] + 3.0 * corner[0].signum(), corner[1] + 2.0];
        let (from, end) = (
            screen_at(&h, corner[0], corner[1]),
            screen_at(&h, to[0], to[1]),
        );
        let saved = saves(&h);
        match i {
            0 => drag(&mut h, from, end, None),
            1 => drag(&mut h, from, end, Some(0.5)),
            _ => mouse_drag(&mut h, from, end),
        }
        assert_eq!(saves(&h), saved + 1, "{pointer}");
        let ring = outer_ring(&geometry_of(&h, picks.polygon));
        assert!(!ring.contains(&corner), "{pointer}: {ring:?}");
        assert!(
            ring.iter().any(|&v| near(v, to, 0.3)),
            "{pointer}: {ring:?}"
        );
        assert_eq!(ring.len(), 4, "{pointer}");
        h.state_mut().undo();
        h.run_steps(2);
        assert_eq!(geometry_of(&h, picks.polygon), before, "{pointer}");
    }
}

#[test]
fn a_finger_drag_away_from_a_handle_moves_the_view() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = vertex_pad(dir.path());
    let before = geometry_of(&h, picks.polygon);
    let (from, to) = (screen_at(&h, 0.0, -18.0), screen_at(&h, 5.0, -10.0));
    drag(&mut h, from, to, None);
    assert_eq!(geometry_of(&h, picks.polygon), before);
    assert!(screen_at(&h, 0.0, -18.0).distance(from) > 20.0);
}

#[test]
fn a_tap_on_an_edge_adds_a_vertex_and_delete_vertex_deletes_it() {
    use vale_app::ui::pad::DELETE_VERTEX;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = vertex_pad(dir.path());
    for pointer in ["finger", "pen"] {
        let saved = saves(&h);
        let edge = screen_at(&h, 0.0, -25.0);
        match pointer {
            "finger" => finger_tap_at(&mut h, edge),
            _ => pen_tap_at(&mut h, edge),
        }
        assert_eq!(saves(&h), saved + 1, "{pointer}");
        let ring = outer_ring(&geometry_of(&h, picks.polygon));
        assert_eq!(ring.len(), 5, "{pointer}");
        let added = ring.iter().copied().find(|&v| near(v, [0.0, -25.0], 0.5));
        let added = added.unwrap_or_else(|| panic!("{pointer}: {ring:?}"));
        assert_eq!(h.state().vertex_selection, [added]);
        tap(&mut h, DELETE_VERTEX);
        assert_eq!(saves(&h), saved + 2, "{pointer}");
        assert_eq!(outer_ring(&geometry_of(&h, picks.polygon)).len(), 4);
        assert!(h.state().vertex_selection.is_empty());
    }
}

#[test]
fn a_handle_takes_a_touch_of_44_points() {
    use vale_app::ui::vertex::HANDLE_REACH;
    assert_eq!(2.0 * HANDLE_REACH, 44.0);
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _) = vertex_pad(dir.path());
    // Away from the square, on the diagonal from its corner.
    let out = vec2(1.0, -1.0).normalized();
    let corner = screen_at(&h, 10.0, -12.0);
    finger_tap_at(&mut h, corner + out * 21.0);
    assert_eq!(h.state().vertex_selection, [[10.0, -12.0]]);
    finger_tap_at(&mut h, corner + out * 23.0);
    assert!(h.state().vertex_selection.is_empty());
    pen_tap_at(&mut h, corner + out * 21.0);
    assert_eq!(h.state().vertex_selection, [[10.0, -12.0]]);
}

#[test]
fn a_pen_box_selects_vertices_and_delete_vertex_deletes_them() {
    use vale_app::ui::pad::DELETE_VERTEX;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = vertex_pad(dir.path());
    let corner = screen_at(&h, 10.0, -12.0);
    drag(
        &mut h,
        corner + vec2(40.0, -40.0),
        corner + vec2(-30.0, 30.0),
        Some(0.5),
    );
    assert_eq!(h.state().vertex_selection, [[10.0, -12.0]]);
    let saved = saves(&h);
    tap(&mut h, DELETE_VERTEX);
    assert_eq!(saves(&h), saved + 1);
    let ring = outer_ring(&geometry_of(&h, picks.polygon));
    assert_eq!(ring.len(), 3);
    assert!(!ring.contains(&[10.0, -12.0]));
}

/// Adds a feature to a layer, and gives the app the frames to see it.
fn add_feature(
    h: &mut Pad,
    layer: vale_store::LayerId,
    geometry: vale_store::Geometry,
) -> FeatureRef {
    let feature = vale_store::Feature::new(geometry, Default::default());
    let uuid = feature.uuid();
    let state = h.state_mut();
    assert!(state.doc.project.add_feature(layer, feature));
    state.touch();
    state.save_waiting().unwrap();
    h.run_steps(2);
    FeatureRef { layer, uuid }
}

#[test]
fn a_move_of_a_shared_vertex_moves_both_polygons_with_the_switch_on() {
    use vale_app::ui::pad::MOVE_SHARED;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = vertex_pad(dir.path());
    let east = vec![[10.0, -25.0], [30.0, -25.0], [30.0, -12.0], [10.0, -12.0]];
    let east = add_feature(
        &mut h,
        picks.polygon.layer,
        vale_store::Geometry::Polygons(vec![vec![east]]),
    );
    let saved = saves(&h);
    let (from, to) = (screen_at(&h, 10.0, -12.0), screen_at(&h, 12.0, -8.0));
    drag(&mut h, from, to, None);
    assert_eq!(saves(&h), saved + 1, "one undo step");
    let (west_g, east_g) = (geometry_of(&h, picks.polygon), geometry_of(&h, east));
    let moved = outer_ring(&west_g)
        .into_iter()
        .find(|&v| near(v, [12.0, -8.0], 0.3))
        .expect("the moved vertex");
    assert!(outer_ring(&east_g).contains(&moved), "the same position");
    assert!(!outer_ring(&east_g).contains(&[10.0, -12.0]));
    // Each side of the new border is in one polygon.
    for (lon, lat, west) in [
        (10.5, -14.0, true),
        (12.0, -14.0, false),
        (11.0, -9.5, true),
    ] {
        assert_eq!(inside_polygon(&west_g, lon, lat), west, "{lon}, {lat}");
        assert_eq!(inside_polygon(&east_g, lon, lat), !west, "{lon}, {lat}");
    }
    // With the switch off, only the edited polygon changes.
    tap(&mut h, MOVE_SHARED);
    let east_before = geometry_of(&h, east);
    let (from, to) = (screen_at(&h, 10.0, -25.0), screen_at(&h, 8.0, -28.0));
    drag(&mut h, from, to, None);
    assert_eq!(geometry_of(&h, east), east_before);
    let ring = outer_ring(&geometry_of(&h, picks.polygon));
    assert!(!ring.contains(&[10.0, -25.0]));
}

#[test]
fn a_vertex_snaps_to_a_vertex_and_an_edge_and_the_targets_apply() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = vertex_pad(dir.path());
    h.state_mut().globe.vertex.shared = false;
    let east = vec![[14.0, -25.0], [30.0, -25.0], [30.0, -12.0], [14.0, -12.0]];
    add_feature(
        &mut h,
        picks.polygon.layer,
        vale_store::Geometry::Polygons(vec![vec![east]]),
    );
    h.state_mut().globe.snap.on = true;
    let corner = [10.0, -12.0];
    let cases = [
        // To the corner of the other square.
        ([14.0, -12.0], true, true, Some([14.0, -12.0])),
        ([14.0, -12.0], false, false, None),
        // To its west edge.
        ([14.0, -18.0], false, true, Some([14.0, -18.0])),
        ([14.0, -18.0], false, false, None),
    ];
    for (target, vertices, edges, want) in cases {
        let layer = picks.polygon.layer;
        let types = vale_store::SnapTypes {
            vertices,
            edges,
            stops: false,
        };
        h.state_mut().set_snap_target(layer, layer, types);
        let before = geometry_of(&h, picks.polygon);
        let from = screen_at(&h, corner[0], corner[1]);
        let to = screen_at(&h, target[0], target[1]) + vec2(-4.0, 3.0);
        drag(&mut h, from, to, Some(0.5));
        let ring = outer_ring(&geometry_of(&h, picks.polygon));
        let moved = ring
            .iter()
            .copied()
            .find(|v| !outer_ring(&before).contains(v))
            .unwrap();
        match want {
            Some(w) if vertices => assert_eq!(moved, w),
            Some(w) => {
                assert!((moved[0] - w[0]).abs() < 1e-6, "{moved:?} is on the edge");
                assert!(near(moved, w, 1.0), "{moved:?}");
            }
            None => assert!(
                (moved[0] - target[0]).abs() > 0.05,
                "{moved:?} did not snap"
            ),
        }
        h.state_mut().undo();
        h.run_steps(2);
    }
}

#[test]
fn smooth_vertices_changes_only_the_selected_part_in_one_undo_step() {
    use vale_app::ui::pad::SMOOTH_VERTICES;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    let zigzag: Vec<[f64; 2]> = (0..=8)
        .map(|i| [-8.0 + 2.0 * i as f64, if i % 2 == 0 { 10.0 } else { 12.0 }])
        .collect();
    let state = h.state_mut();
    let line = vale_store::Geometry::Lines(vec![zigzag.clone()]);
    assert!(
        state
            .doc
            .project
            .set_geometry(picks.line.layer, picks.line.uuid, line)
    );
    state.touch();
    h.run_steps(2);
    select_layer(&mut h, picks.line.layer);
    choose_vertex(&mut h);
    let on_line = screen_at(&h, -7.0, 11.0);
    finger_tap_at(&mut h, on_line);
    assert_eq!(selection(&h), [picks.line]);
    // A box around the vertices from (-2, 12) to (2, 12).
    let (a, b) = (screen_at(&h, -2.0, 12.0), screen_at(&h, 2.0, 12.0));
    // The box starts away from the handles.
    drag(&mut h, a + vec2(-6.0, -40.0), b + vec2(6.0, 4.0), Some(0.5));
    assert_eq!(h.state().vertex_selection.len(), 2);
    let before = geometry_of(&h, picks.line);
    tap(&mut h, SMOOTH_VERTICES);
    let vale_store::Geometry::Lines(parts) = geometry_of(&h, picks.line) else {
        panic!("not a line");
    };
    let out = &parts[0];
    assert_eq!(out[..4], zigzag[..4]);
    assert_eq!(out[out.len() - 3..], zigzag[6..]);
    assert!(!out.contains(&zigzag[4]), "the middle vertex moved");
    // One undo takes the smooth away.
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(geometry_of(&h, picks.line), before);
}

#[test]
fn a_drag_of_a_selected_vertex_moves_all_the_selected_vertices() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = vertex_pad(dir.path());
    let (top, bottom) = ([10.0, -12.0], [10.0, -25.0]);
    for (i, pointer) in ["finger", "pen", "mouse"].into_iter().enumerate() {
        let before = geometry_of(&h, picks.polygon);
        // A box around the two corners at the east side.
        let (a, b) = (
            screen_at(&h, top[0], top[1]),
            screen_at(&h, bottom[0], bottom[1]),
        );
        drag(
            &mut h,
            a + vec2(40.0, -40.0),
            b + vec2(-30.0, 30.0),
            Some(0.5),
        );
        assert_eq!(h.state().vertex_selection.len(), 2, "{pointer}");
        let saved = saves(&h);
        let (from, to) = (a, screen_at(&h, 13.0, -10.0));
        match i {
            0 => drag(&mut h, from, to, None),
            1 => drag(&mut h, from, to, Some(0.5)),
            _ => mouse_drag(&mut h, from, to),
        }
        assert_eq!(saves(&h), saved + 1, "{pointer}: one undo step");
        let ring = outer_ring(&geometry_of(&h, picks.polygon));
        assert_eq!(ring.len(), 4, "{pointer}: {ring:?}");
        assert!(
            !ring.contains(&top) && !ring.contains(&bottom),
            "{pointer}: {ring:?}"
        );
        assert!(ring.contains(&[-10.0, -12.0]) && ring.contains(&[-10.0, -25.0]));
        let moved: Vec<_> = ring.iter().filter(|v| v[0] > 11.0).collect();
        assert_eq!(moved.len(), 2, "{pointer}: {ring:?}");
        assert!(
            moved.iter().any(|&&v| near(v, [13.0, -10.0], 0.3)),
            "{pointer}"
        );
        assert_eq!(h.state().vertex_selection.len(), 2, "{pointer}");
        h.state_mut().undo();
        h.run_steps(2);
        assert_eq!(geometry_of(&h, picks.polygon), before, "{pointer}");
    }
    // A drag of a vertex that is not selected moves it alone.
    let (a, b) = (
        screen_at(&h, top[0], top[1]),
        screen_at(&h, bottom[0], bottom[1]),
    );
    drag(
        &mut h,
        a + vec2(40.0, -40.0),
        b + vec2(-30.0, 30.0),
        Some(0.5),
    );
    assert_eq!(h.state().vertex_selection.len(), 2);
    let (from, to) = (screen_at(&h, -10.0, -12.0), screen_at(&h, -13.0, -10.0));
    drag(&mut h, from, to, Some(0.5));
    let ring = outer_ring(&geometry_of(&h, picks.polygon));
    assert!(ring.contains(&top) && ring.contains(&bottom), "{ring:?}");
    assert!(!ring.contains(&[-10.0, -12.0]));
    assert_eq!(h.state().vertex_selection.len(), 1);
}

#[test]
#[ignore = "gpu"]
fn a_held_ocean_ridge_has_its_buttons_on_the_canvas() {
    use vale_app::globe::math::lonlat_to_dir;
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state(), (1194.0, 834.0), 2.0, setup);
    // The GPU does the work of the ridge when a frame renders.
    h.set_render_every_step(true);
    h.state_mut().add_height();
    h.state_mut()
        .globe
        .map
        .fill(Elevation::default().level(-4000.0));
    h.run_steps(4);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Ocean ridge");
    h.state_mut().globe.brush.ridge_crest_m = -2500.0;
    h.state_mut().globe.pen_down();
    for i in 0..=30 {
        let t = f64::from(i);
        let sample = vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(-25.0 + 1.6 * t, (t - 15.0).abs() * 0.8 - 6.0)),
            flow: 0.5,
            radius: 0.08,
        };
        h.state_mut()
            .globe
            .pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    for _ in 0..400 {
        h.step();
        if h.state().globe.held_idle() {
            break;
        }
    }
    h.run_steps(4);
    assert!(h.state().globe.holding().is_some());
    assert!(h.query_by_label(panels::HELD_HINT).is_some());
    // A stroke across the line draws a fracture zone, and the ridge stays
    // held.
    h.state_mut().globe.pen_down();
    for i in 0..=20 {
        let sample = vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(-1.0, -11.0 + 0.5 * f64::from(i))),
            flow: 0.5,
            radius: 0.08,
        };
        h.state_mut()
            .globe
            .pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    for _ in 0..400 {
        h.step();
        if h.state().globe.held_idle() {
            break;
        }
    }
    h.run_steps(4);
    assert!(h.state().globe.holding().is_some());
    assert_eq!(h.state().globe.fracture_preview().len(), 1);
    screenshot::save(&mut h, "pad-held-ridge");
    // The buttons are on the canvas, beside the open panel.
    let (_, panel) = h.state().pad.panels[0];
    for name in [panels::APPLY, panels::DISCARD] {
        let rect = control(&h, name).unwrap();
        assert!(!panel.intersects(rect), "{name}: {rect:?}");
    }
    check_controls(&h, "a held ocean ridge");
    tap(&mut h, panels::APPLY);
    for _ in 0..400 {
        h.step();
        if !h.state().globe.busy() {
            break;
        }
    }
    assert!(h.state().globe.holding().is_none());
    assert!(h.state().globe.can_undo());
}

/// Draws a line through these places with the pen API, one sample in each
/// frame.
fn pen_places(h: &mut Pad, places: impl IntoIterator<Item = (f64, f64)>) {
    use vale_app::globe::math::lonlat_to_dir;
    h.state_mut().globe.pen_down();
    for (lon, lat) in places {
        let sample = vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(lon, lat)),
            flow: 0.5,
            radius: 0.05,
        };
        h.state_mut()
            .globe
            .pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    for _ in 0..400 {
        h.step();
        if !h.state().globe.busy() || h.state().globe.held_idle() {
            break;
        }
    }
    h.run_steps(4);
}

#[test]
#[ignore = "gpu"]
fn a_held_basin_has_its_buttons_and_they_fit() {
    let _gpu = one_gpu_test();
    let ((width, height), safe) = IPHONES[0];
    let sizes = BOARDS.map(|size| (size, [0.0; 4]));
    for (size, [top, right, bottom, left]) in sizes
        .into_iter()
        .chain([((width as f32, height as f32), safe)])
    {
        let mut h = gpu_pad(size);
        let insets = egui::epaint::MarginF32 {
            left,
            right,
            top,
            bottom,
        };
        h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(insets));
        let globe = &mut h.state_mut().globe;
        globe.map.fill(Elevation::default().level(300.0));
        globe.tool = Tool::Brush;
        globe.brush.mode = Mode::Basin;
        h.run_steps(3);
        // The area alone makes a held basin with no rivers.
        pen_places(&mut h, (0..=20).map(|i| (-15.0 + 1.5 * f64::from(i), 0.0)));
        assert_eq!(h.state().globe.holding(), Some(Mode::Basin), "{size:?}");
        assert_eq!(h.state().globe.basin_rivers(), 0, "{size:?}");
        h.state_mut().globe.brush.area_paint = AreaPaint::River;
        pen_places(&mut h, (0..=16).map(|i| (-12.0 + 1.5 * f64::from(i), 0.0)));
        let globe = &h.state().globe;
        assert_eq!(globe.holding(), Some(Mode::Basin), "{size:?}");
        assert_eq!(globe.basin_rivers(), 1, "{size:?}");
        for name in [panels::DISCARD, panels::APPLY] {
            let rect = control(&h, name).unwrap_or_else(|| panic!("{size:?}: {name}"));
            assert!(rect.height() >= 44.0, "{size:?}: {name} is {rect:?}");
        }
        check_controls(&h, &format!("{size:?} with a held basin"));
        screenshot::save(&mut h, &format!("pad-held-basin-{}", size.0));
        // An undo takes the river back, and the basin of the area stays
        // held.
        assert!(h.state_mut().globe.undo());
        h.run_steps(2);
        assert_eq!(h.state().globe.basin_rivers(), 0, "{size:?}");
        assert_eq!(h.state().globe.holding(), Some(Mode::Basin), "{size:?}");
    }
}

#[test]
fn the_smallest_lake_slider_sets_the_size_of_the_smallest_lake() {
    for size in BOARDS {
        let mut h = painted_pad(size);
        open_height(&mut h);
        scroll_to_control(&mut h, raster::SMALLEST_LAKE);
        slide_to_end(&mut h, raster::SMALLEST_LAKE, true);
        assert_eq!(h.state().globe.preview.lake_km2, 1_000_000.0, "{size:?}");
        slide_to_end(&mut h, raster::SMALLEST_LAKE, false);
        assert_eq!(h.state().globe.preview.lake_km2, 100.0, "{size:?}");
    }
}

#[test]
fn the_river_sliders_set_a_thin_width_and_the_opacity() {
    for size in BOARDS {
        let mut h = painted_pad(size);
        open_height(&mut h);
        scroll_to_control(&mut h, raster::RIVER_OPACITY);
        slide_to_end(&mut h, raster::RIVER_WIDTH, false);
        assert_eq!(h.state().globe.preview.river_width, 0.05, "{size:?}");
        slide_to_end(&mut h, raster::RIVER_OPACITY, false);
        assert_eq!(h.state().globe.preview.river_opacity, 0.0, "{size:?}");
        slide_to_end(&mut h, raster::RIVER_OPACITY, true);
        assert_eq!(h.state().globe.preview.river_opacity, 1.0, "{size:?}");
        check_controls(&h, "the river sliders");
        screenshot::save(&mut h, &format!("pad-river-sliders-{}", size.0));
    }
}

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
fn the_apply_mask_switches_of_a_rule_show_only_with_a_mask_and_undo() {
    use vale_app::ui::pad::rules::{FILL_MASK, STROKE_COLOR, STROKE_MASK};
    use vale_style::Mask;
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        let land = vector(&h, "Land");
        let height = vector(&h, "Height");
        let rule = |h: &Pad| rules(h, land)[0].clone();
        open_rule(&mut h, "Land", "Default");
        // With no mask, the rule has no switch.
        scroll_to_control(&mut h, STROKE_COLOR);
        assert!(control(&h, STROKE_MASK).is_none(), "{what}");
        assert!(control(&h, FILL_MASK).is_none(), "{what}");

        let entry = h.state_mut().doc.entry_mut(land).unwrap();
        entry.style.style.mask = Some(Mask::land(height));
        h.state_mut().touch();
        save_frames(&mut h);
        assert_eq!(rule(&h).stroke_applies_mask(), Some(true), "{what}");
        assert_eq!(rule(&h).fill_applies_mask(), Some(true), "{what}");

        scroll_to_control(&mut h, STROKE_MASK);
        let row = control(&h, STROKE_MASK).unwrap();
        assert!(row.height() >= 44.0, "{what}: {row:?}");
        screenshot::save(&mut h, &format!("pad-apply-mask-{}", size.0));
        finger_tap(&mut h, row.center());
        save_frames(&mut h);
        assert_eq!(rule(&h).stroke_applies_mask(), Some(false), "{what}");
        assert_eq!(rule(&h).fill_applies_mask(), Some(true), "{what}");

        scroll_to_control(&mut h, FILL_MASK);
        tap(&mut h, FILL_MASK);
        save_frames(&mut h);
        assert_eq!(rule(&h).fill_applies_mask(), Some(false), "{what}");

        tap(&mut h, "Undo");
        assert_eq!(rule(&h).fill_applies_mask(), Some(true), "{what}");
        assert_eq!(rule(&h).stroke_applies_mask(), Some(false), "{what}");
        tap(&mut h, "Undo");
        assert_eq!(rule(&h).stroke_applies_mask(), Some(true), "{what}");
    }
}

#[test]
fn the_apply_mask_switch_of_selected_rules_sets_each_rule() {
    use vale_app::ui::pad::rules::{EDIT_RULES, STROKE_MASK};
    use vale_style::Mask;
    let mut h = pad(BOARDS[1]);
    let land = vector(&h, "Land");
    let height = vector(&h, "Height");
    let entry = h.state_mut().doc.entry_mut(land).unwrap();
    let kind = vale_store::GeometryKind::Polygon;
    entry.style.add_rule(kind);
    entry.style.style.rules[1].set_stroke_applies_mask(false);
    entry.style.style.mask = Some(Mask::land(height));
    h.state_mut().touch();
    h.run_steps(2);
    let values = |h: &Pad| {
        let r = rules(h, land);
        r.iter()
            .map(|r| r.stroke_applies_mask())
            .collect::<Vec<_>>()
    };
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Land");
    h.state_mut().pad.rules.pick(land, &[0, 1]);
    h.run_steps(2);
    tap(&mut h, EDIT_RULES);
    assert_eq!(h.state().pad.page, Some(Page::Rules));
    // A mixed value shows off, and a tap turns each stroke on.
    scroll_to_control(&mut h, STROKE_MASK);
    tap(&mut h, STROKE_MASK);
    assert_eq!(values(&h), vec![Some(true), Some(true)]);
    tap(&mut h, STROKE_MASK);
    assert_eq!(values(&h), vec![Some(false), Some(false)]);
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

/// Opens the Mask page of the layer `name`.
fn open_mask_page(h: &mut Pad, name: &str) {
    use vale_app::ui::pad::rules::MASK;
    open_panel(h, "Layers");
    tap(h, &format!("Open {name}"));
    scroll_to_control(h, MASK);
    tap(h, MASK);
    assert_eq!(h.state().pad.page, Some(Page::Mask));
}

/// The mask of the layer `id`.
fn mask_of(h: &Pad, id: vale_store::LayerId) -> Option<vale_style::Mask> {
    h.state().doc.entry(id).unwrap().style.style.mask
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
fn the_gap_stepper_sets_the_gap_and_undo_restores_it() {
    use vale_app::ui::pad::rules::MASK_GAP;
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
        scrolled_step(&mut h, MASK_GAP, true);
        save_frames(&mut h);
        let gap = Mask::DEFAULT_GAP + 0.25;
        assert_eq!(
            mask_of(&h, rivers),
            Some(Mask::Markers { layer: places, gap }),
            "{what}"
        );
        set_number(&mut h, MASK_GAP, "20");
        save_frames(&mut h);
        let gap = *Mask::GAPS.end();
        assert_eq!(
            mask_of(&h, rivers),
            Some(Mask::Markers { layer: places, gap }),
            "{what}"
        );

        tap(&mut h, "Undo");
        let gap = Mask::DEFAULT_GAP + 0.25;
        assert_eq!(
            mask_of(&h, rivers),
            Some(Mask::Markers { layer: places, gap }),
            "{what}"
        );
        tap(&mut h, "Undo");
        assert_eq!(mask_of(&h, rivers), Some(Mask::markers(places)), "{what}");
    }
}

#[test]
fn a_change_between_point_layers_keeps_the_gap() {
    use vale_app::ui::pad::rules::MASK_GAP;
    use vale_style::Mask;
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    let rivers = vector(&h, "Rivers");
    let places = vector(&h, "Places");
    let towns = h.state_mut().doc.add_layer(vale_store::GeometryKind::Point);
    let name = h.state().doc.layer(towns).unwrap().name.clone();
    h.run_steps(2);
    open_mask_page(&mut h, "Rivers");
    scroll_to_control(&mut h, "Places");
    tap(&mut h, "Places");
    save_frames(&mut h);
    set_number(&mut h, MASK_GAP, "3");
    save_frames(&mut h);
    let gap = 3.0;
    assert_eq!(
        mask_of(&h, rivers),
        Some(Mask::Markers { layer: places, gap })
    );

    scroll_to_control(&mut h, &name);
    tap(&mut h, &name);
    save_frames(&mut h);
    assert_eq!(
        mask_of(&h, rivers),
        Some(Mask::Markers { layer: towns, gap })
    );

    // A change to another kind and back gives the default gap.
    scroll_to_control(&mut h, "Land");
    tap(&mut h, "Land");
    save_frames(&mut h);
    scroll_to_control(&mut h, "Places");
    tap(&mut h, "Places");
    save_frames(&mut h);
    assert_eq!(mask_of(&h, rivers), Some(Mask::markers(places)));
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

/// The layout of an iPhone 16 in portrait, with a height layer.
fn phone_pad() -> Pad {
    let ((w, h), safe) = IPHONES[0];
    safe_pad((w as f32, h as f32), safe)
}

/// The top of the bottom band of an iPhone 16 in portrait.
const PHONE_BOTTOM: f32 = 852.0 - 34.0;
/// The bottom of the floating card of the tools of an iPhone 16 in
/// portrait: 16 points from the bottom edge.
const PHONE_CARD_BOTTOM: f32 = 852.0 - 16.0;

/// The names of the cells of the tool strip.
const STRIP: [&str; 6] = [SCULPT, TERRAIN, VECTOR, select::TOOL, "Pan", MEASURE];

#[test]
fn on_an_iphone_the_tool_strip_is_a_row_above_the_home_indicator() {
    let mut h = phone_pad();
    // The cells that the selected layer enables are in one row, in their
    // order.
    let row = |h: &Pad| {
        let cells: Vec<Rect> = STRIP.iter().filter_map(|n| control(h, n)).collect();
        for pair in cells.windows(2) {
            assert_eq!(pair[0].center().y, pair[1].center().y);
            assert!(pair[0].right() <= pair[1].left());
        }
        cells.len()
    };
    // The cells follow the selected layer, as in the iPad layout.
    assert!(disabled(&h, VECTOR));
    assert_eq!(row(&h), 5);
    let rivers = vector(&h, "Rivers");
    h.state_mut().select(Some(LayerRef::Vector(rivers)));
    h.run_steps(2);
    assert!(!disabled(&h, VECTOR) && disabled(&h, SCULPT));
    assert_eq!(row(&h), 4);
    let strip = h.state().pad.rects.unwrap().tools;
    // The cells end on the line of the bottom band.
    assert_eq!(strip.bottom() - 4.0, PHONE_BOTTOM);
    assert_eq!(strip.center().x, 393.0 / 2.0);
    quick_tap(&mut h, VECTOR);
    assert_eq!(h.state().globe.tool, Tool::Line);
}

#[test]
fn on_an_iphone_the_sliders_and_the_brush_button_are_a_row_above_the_strip() {
    let mut h = phone_pad();
    quick_tap(&mut h, SCULPT);
    let rects = h.state().pad.rects.unwrap();
    let (strip, grid) = (rects.tools, rects.grid.unwrap());
    let size = control(&h, STRIP_SIZE).unwrap();
    let flow = control(&h, STRIP_STRENGTH).unwrap();
    let brush = control(&h, "Brush settings").unwrap();
    for c in [size, flow, brush] {
        assert!(c.bottom() <= strip.top() + 8.0, "{c:?}");
        assert!(c.height() >= 44.0 && c.width() >= 44.0, "{c:?}");
    }
    assert!(size.right() <= flow.left() && flow.right() <= brush.left());
    // The sliders and the button are on the columns of the strip: the
    // sliders span three columns and two columns, and the Brush button is
    // on the last column.
    assert_eq!(rects.row_grid, rects.grid);
    assert_eq!(rects.slider_spans, [3, 2]);
    assert!((size.left() - grid.cell_left(0)).abs() <= 2.0, "{size:?}");
    assert!((flow.left() - grid.cell_left(3)).abs() <= 2.0, "{flow:?}");
    assert_eq!(brush.center().x, grid.center(5));
    // Each cell is an icon alone, 44 points wide.
    for name in STRIP.iter().chain(&["Brush settings"]) {
        if let Some(cell) = control(&h, name) {
            assert_eq!(cell.size(), vec2(44.0, 44.0), "{name}");
        }
    }
    // The line tool has the Smoothing slider and the Snap button in their
    // places.
    let rivers = vector(&h, "Rivers");
    h.state_mut().select(Some(LayerRef::Vector(rivers)));
    h.run_steps(2);
    quick_tap(&mut h, VECTOR);
    let smoothing = control(&h, SMOOTHING).unwrap();
    let snap = control(&h, SNAP).unwrap();
    assert_eq!(smoothing.left(), size.left());
    assert!(smoothing.right() <= snap.left());
    assert_eq!(snap.center().y, brush.center().y);
    assert!(control(&h, STRIP_SIZE).is_none());
}

#[test]
fn a_drag_along_a_slider_of_the_row_moves_its_value() {
    let mut h = phone_pad();
    quick_tap(&mut h, SCULPT);
    // The flyout of the modes covers the row.
    h.state_mut().pad.flyouts.open = None;
    h.run_steps(2);
    let flow = control(&h, STRIP_STRENGTH).unwrap();
    let before = h.state().globe.brush.strength_m;
    // A tap on the track does not move the value.
    let pos = pos2(flow.left() + 10.0, flow.bottom() - 10.0);
    touch(&mut h, egui::TouchPhase::Start, pos, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, pos, None);
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.strength_m, before);
    drag(&mut h, pos, pos - vec2(40.0, 0.0), None);
    assert!(h.state().globe.brush.strength_m < before);
}

#[test]
fn on_an_iphone_the_rows_are_one_card_and_the_scale_is_on_the_canvas() {
    let h = phone_pad();
    let rects = h.state().pad.rects.unwrap();
    // The control row and the strip are in one card at the margins, 16
    // points from the bottom edge.
    let bar = rects.bar.unwrap();
    assert_eq!(
        (bar.left(), bar.right(), bar.bottom()),
        (16.0, 377.0, PHONE_CARD_BOTTOM)
    );
    let card = rects.brush.unwrap();
    assert!(card.bottom() <= rects.tools.top() + 8.0);
    for name in [STRIP_SIZE, "Brush settings", SCULPT, MEASURE] {
        let cell = control(&h, name).unwrap();
        assert!(bar.contains_rect(cell), "{name}: {cell:?}");
    }
    // There is no readout card. The scale bar is an overlay.
    assert_eq!(rects.readout, None);
    assert!(h.state().pad.readout_scale.is_some());
}

#[test]
fn on_a_compact_screen_the_scale_bar_and_the_place_are_capsules_below_the_world_menu() {
    let (_, size, safe, camera) = DUO_OUTER[0];
    for (what, mut h) in [
        ("iphone", phone_pad()),
        ("duo", duo_outer(size, safe, camera, false)),
    ] {
        h.state_mut().pad.close(Panel::Layers);
        h.run_steps(3);
        let rects = h.state().pad.rects.unwrap();
        assert!(rects.top_overlay(), "{what}");
        // The capsule of the scale bar is at the left margin, below the
        // World menu, as high as the card of the place.
        // Beside the rail, the left side is on the line of the sheet.
        let scale = h.state().pad.scale_rect.expect(what);
        let left = if what == "duo" { 22.0 } else { 16.0 };
        assert_eq!(scale.left(), left, "{what}");
        assert_eq!(rects.left_margin(), left, "{what}");
        assert_eq!(scale.top(), rects.column_top, "{what}");
        assert!(scale.top() > rects.workspace.bottom(), "{what}");
        assert_eq!(scale.height(), 34.0, "{what}");
        assert!(scale.width() < 200.0, "{what}: {scale:?}");
        assert_eq!(h.state().pad.place_rect, None, "{what}");
        // While a finger is down, the place is a capsule below it.
        let at = h.state().globe.rect.center() + vec2(30.0, 0.0);
        touch(&mut h, egui::TouchPhase::Start, at, None);
        h.run_steps(2);
        let place = h.state().pad.place_rect.expect(what);
        assert_eq!(place.left(), scale.left(), "{what}");
        assert_eq!(place.top(), scale.bottom() + 6.0, "{what}");
        assert_eq!(place.height(), 34.0, "{what}");
        touch(&mut h, egui::TouchPhase::End, at, None);
        h.run_steps(2);
        assert_eq!(h.state().pad.place_rect, None, "{what}");
        // A sheet at its full height covers both capsules, also while a
        // finger is down on the canvas.
        h.state_mut().pad.open(Panel::Layers);
        h.run_steps(3);
        sheet_up(&mut h);
        let sheet = h.state().pad.rects.unwrap().sheet.expect(what);
        assert!(sheet.intersects(scale), "{what}");
        touch(&mut h, egui::TouchPhase::Start, at, None);
        h.run_steps(2);
        assert_eq!(h.state().pad.scale_rect, None, "{what}");
        assert_eq!(h.state().pad.place_rect, None, "{what}");
        touch(&mut h, egui::TouchPhase::End, at, None);
        h.run_steps(2);
    }
}

#[test]
fn on_an_iphone_the_view_button_is_in_the_top_row_and_the_popover_fits() {
    let mut h = phone_pad();
    let rects = h.state().pad.rects.unwrap();
    let view = h.state().pad.view_rect.unwrap();
    // The View button is the first button of the actions card.
    assert!(rects.actions.contains_rect(view));
    assert!(view.left() - rects.actions.left() <= 8.0);
    assert!(view.contains_rect(control(&h, VIEW).unwrap()));
    // The menu does not hold the views.
    tap(&mut h, "Workspace");
    assert!(control(&h, VIEWS[0]).is_none());
    h.state_mut().pad.menu = false;
    h.run_steps(2);
    tap_in_view(&mut h, "Flat");
    assert_eq!(h.state().globe.world_view, WorldView::Flat);
    // The popover is below the top row, at the right end of the actions,
    // and it fits in the width of the phone.
    let menu = h.state().pad.view_menu_rect.unwrap();
    assert_eq!(menu.right(), rects.actions.right());
    assert!(menu.top() >= rects.actions.bottom());
    assert!(menu.left() >= 16.0);
    for name in [PROJECTION, "Flat", GRATICULE] {
        assert!(menu.contains_rect(control(&h, name).unwrap()), "{name}");
    }
    check_safe(&h, (393.0, 852.0), [59.0, 0.0, 34.0, 0.0], "phone flat");
}

#[test]
fn on_an_iphone_the_mode_list_opens_above_the_strip() {
    let mut h = phone_pad();
    // A tap chooses the brush, and a tap on the chosen brush opens the list.
    quick_tap(&mut h, SCULPT);
    if h.state().pad.flyouts.open.is_none() {
        quick_tap(&mut h, SCULPT);
    }
    let list = h.state().pad.flyouts.rect.unwrap();
    let strip = h.state().pad.rects.unwrap().tools;
    assert!(list.bottom() <= strip.top());
    assert!(list.left() >= 0.0 && list.right() <= 393.0);
    assert!(list.top() >= 59.0);
}

/// Drags the bar of the open sheet from its top by `by` points.
fn pull_sheet(h: &mut Pad, panel_kind: Panel, by: f32) {
    let top = panel(h, panel_kind).unwrap().top();
    let bar = pos2(150.0, top + 26.0);
    drag(h, bar, bar + vec2(0.0, by), None);
}

#[test]
fn on_an_iphone_you_pull_the_layers_sheet_to_the_full_height_and_back() {
    let mut h = phone_pad();
    let rows = h.state().pad.rects.unwrap();
    open_panel(&mut h, "Layers");
    // The sheet opens at half height. It is the card of the rows, grown up,
    // and the rows stay in their place below its panel.
    let half = panel(&h, Panel::Layers).unwrap();
    assert_eq!(half.top(), 400.0);
    let rects = h.state().pad.rects.unwrap();
    let footer = rects.footer.unwrap();
    assert_eq!(half.bottom(), footer.top() - 1.0);
    assert_eq!(rects.sheet.unwrap().bottom(), PHONE_CARD_BOTTOM);
    assert_eq!((rects.tools, rects.brush), (rows.tools, rows.brush));
    assert!(control(&h, SCULPT).unwrap().top() >= half.bottom());
    assert!(rects.readout.is_none());
    pull_sheet(&mut h, Panel::Layers, -200.0);
    let full = panel(&h, Panel::Layers).unwrap();
    assert_eq!(full.top(), 127.0);
    let rects = h.state().pad.rects.unwrap();
    assert_eq!((rects.tools, rects.brush), (rows.tools, rows.brush));
    pull_sheet(&mut h, Panel::Layers, 200.0);
    assert_eq!(panel(&h, Panel::Layers).unwrap().top(), 400.0);
    // A layer style opens in the sheet at the same height.
    tap(&mut h, "Open Rivers");
    assert!(control(&h, "Back to Layers").is_some());
    assert_eq!(panel(&h, Panel::Layers).unwrap().top(), 400.0);
    // Down to the title row, the sheet is its title row above the rows.
    pull_sheet(&mut h, Panel::Layers, 300.0);
    let sheet = panel(&h, Panel::Layers).unwrap();
    let rects = h.state().pad.rects.unwrap();
    let footer = rects.footer.unwrap().top();
    let grabber = if h.state().globe.backdrop().is_some() {
        10.0
    } else {
        0.0
    };
    let title = footer - grabber - 52.0;
    assert_eq!((sheet.top(), sheet.bottom()), (title, footer - 1.0));
    // The layer of the style is a vector layer, so the tool has no
    // control row, and the strip stays in its place.
    assert_eq!(rects.tools, rows.tools);
    assert!(control(&h, "Pan").unwrap().top() >= sheet.bottom());
    assert!(rects.tools.bottom() <= PHONE_BOTTOM + 8.0);
}

#[test]
fn on_an_iphone_a_panel_that_opens_is_a_new_tab_of_the_sheet() {
    use vale_app::ui::pad::dock_ui::{close_name, tab_name};
    let mut h = phone_pad();
    quick_tap(&mut h, SCULPT);
    h.state_mut().pad.flyouts.open = None;
    h.run_steps(2);
    quick_tap(&mut h, "Brush settings");
    assert!(h.state().pad.is_open(Panel::Brush));
    open_panel(&mut h, "Layers");
    // The Layers panel is a new pane of the dock and a new tab of the
    // sheet, and the sheet shows it.
    assert!(h.state().pad.is_open(Panel::Layers));
    assert!(h.state().pad.is_open(Panel::Brush));
    assert_eq!(h.state().pad.dock().panes.len(), 2);
    assert_eq!(h.state().pad.panels.len(), 1);
    assert_eq!(h.state().pad.panels[0].0, Panel::Layers);
    assert!(control(&h, &tab_name("Brush")).is_some());
    check_controls(&h, "two tabs");
    // A tap on a tab shows its panel.
    quick_tap(&mut h, &tab_name("Brush"));
    assert_eq!(h.state().pad.panels[0].0, Panel::Brush);
    // The Close button closes only the panel that shows.
    tap(&mut h, &close_name("Brush"));
    assert!(!h.state().pad.is_open(Panel::Brush));
    assert!(h.state().pad.is_open(Panel::Layers));
    assert_eq!(h.state().pad.panels[0].0, Panel::Layers);
    // The sheet closes with the last panel.
    tap(&mut h, &close_name("Layers"));
    assert!(h.state().pad.dock().panes.is_empty());
    assert!(h.state().pad.rects.unwrap().sheet.is_none());
}

#[test]
fn on_an_iphone_the_brush_sheet_has_no_pressure_settings() {
    let mut h = phone_pad();
    quick_tap(&mut h, SCULPT);
    // The list of the modes covers the canvas.
    h.state_mut().pad.flyouts.open = None;
    h.run_steps(2);
    quick_tap(&mut h, "Brush settings");
    pull_sheet(&mut h, Panel::Brush, -300.0);
    assert_eq!(panel(&h, Panel::Brush).unwrap().top(), 127.0);
    let controls = &h.state().pad.controls;
    assert!(controls.iter().any(|c| c.name == "Brush hardness"));
    for c in controls {
        assert!(!c.name.to_lowercase().contains("pressure"), "{}", c.name);
    }
}

#[test]
#[ignore = "gpu"]
fn the_sheet_stays_in_its_place_during_a_drag() {
    let _gpu = one_gpu_test();
    let ((w, hgt), [top, right, bottom, left]) = IPHONES[0];
    let insets = egui::epaint::MarginF32 {
        left,
        right,
        top,
        bottom,
    };
    // A drag from the grabber, from the title row, and from the list.
    for start in [8.0, 26.0, 120.0] {
        let mut state = state();
        state.globe.set_face_size(64);
        state.add_height();
        state.pad.open(Panel::Layers);
        let setup = egui_kittest::wgpu::default_wgpu_setup();
        let mut h = headless::ui_harness(state, (w, hgt), 1.0, setup);
        h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(insets));
        h.run_steps(4);
        let sheet = panel(&h, Panel::Layers).unwrap();
        let from = pos2(150.0, sheet.top() + start);
        let steps = (0..=20).map(|i| -10.0 * i as f32);
        let path: Vec<f32> = steps
            .chain((0..=40).map(|i| -200.0 + 10.0 * i as f32))
            .collect();
        touch(&mut h, egui::TouchPhase::Start, from, None);
        for dy in path {
            // One frame for each move, as on a device. `touch` queues two
            // events, which the harness runs as two frames.
            let pos = from + vec2(0.0, dy);
            let events = &mut h.input_mut().events;
            events.push(egui::Event::Touch {
                device_id: egui::TouchDeviceId(0),
                id: egui::TouchId(1),
                phase: egui::TouchPhase::Move,
                pos,
                force: None,
            });
            events.push(egui::Event::PointerMoved(pos));
            h.step();
            let sheet = h.state().pad.rects.unwrap().sheet.unwrap();
            let close = control(&h, "Close Layers").unwrap();
            let what = format!("from {start}, at {dy}");
            assert_eq!(close.top(), sheet.top() + 4.0, "{what}");
            let card = h.ctx.memory(|m| m.area_rect(egui::Id::new("pad-sheet")));
            if let Some(card) = card {
                assert_eq!(card.bottom(), 852.0, "{what}");
            }
        }
        touch(&mut h, egui::TouchPhase::End, from, None);
    }
}

/// The iPhone layout in portrait, on a device with no pen.
fn phone(gpu: bool) -> Pad {
    let ((width, height), safe) = IPHONES[0];
    let size = (width as f32, height as f32);
    let mut h = if gpu {
        gpu_pad(size)
    } else {
        safe_pad(size, safe)
    };
    h.state_mut().globe.nav.no_pen = true;
    h
}

/// A touch of finger `id`, with no force, in the next frame. The first
/// finger is also the pointer. The events of one frame stay in that frame.
fn finger(h: &mut Pad, id: u64, phase: egui::TouchPhase, pos: Pos2) {
    let events = &mut h.input_mut().events;
    events.push(egui::Event::Touch {
        device_id: egui::TouchDeviceId(0),
        id: egui::TouchId(id),
        phase,
        pos,
        force: None,
    });
    if id != 1 {
        return;
    }
    events.push(egui::Event::PointerMoved(pos));
    if phase != egui::TouchPhase::Move {
        events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: phase == egui::TouchPhase::Start,
            modifiers: egui::Modifiers::NONE,
        });
    }
    if phase == egui::TouchPhase::End {
        events.push(egui::Event::PointerGone);
    }
}

/// Two fingers come down left and right of the middle of the canvas, with
/// `gap` frames between them, move apart to twice the distance, and lift.
fn pinch(h: &mut Pad, gap: usize) {
    use egui::TouchPhase::{End, Move, Start};
    let c = h.state().globe.rect.center();
    let at = |id: u64, apart: f32| c + vec2(if id == 1 { -apart } else { apart }, 0.0);
    finger(h, 1, Start, at(1, 40.0));
    for _ in 0..gap {
        h.step();
    }
    finger(h, 2, Start, at(2, 40.0));
    h.step();
    for i in 1..=6 {
        for id in [1, 2] {
            finger(h, id, Move, at(id, 40.0 + 40.0 * i as f32 / 6.0));
        }
        h.step();
    }
    for id in [1, 2] {
        finger(h, id, End, at(id, 80.0));
    }
    h.run_steps(3);
}

/// A phone with the line tool on a new line layer, or the point tool on a
/// new point layer.
fn phone_with(gpu: bool, kind: GeometryKind) -> (Pad, vale_store::LayerId) {
    let mut h = phone(gpu);
    let id = h.state_mut().doc.add_layer(kind);
    h.state_mut().select(Some(LayerRef::Vector(id)));
    h.state_mut().globe.tool = match kind {
        GeometryKind::Point => Tool::Point,
        _ => Tool::Line,
    };
    h.run_steps(2);
    (h, id)
}

#[test]
fn with_paint_with_finger_off_one_finger_turns_the_globe_on_a_phone_and_the_pencil_draws() {
    use vale_app::ui::pad::FINGER_PAINT;
    let (mut h, lines) = phone_with(false, GeometryKind::Line);
    let queue = PenQueue::default();
    h.state_mut().globe.pen.queue = Some(queue.clone());
    open_panel(&mut h, "Brush");
    // The switch is the last row, so the sheet goes up to its full height.
    let sheet = h.state().pad.rects.unwrap().sheet.unwrap();
    let bar = pos2(sheet.center().x, sheet.top() + 26.0);
    drag(&mut h, bar, pos2(bar.x, 0.0), None);
    assert!(h.state().finger_paints());
    tap(&mut h, FINGER_PAINT);
    assert!(!h.state().finger_paints());
    assert_eq!(h.state().tools.finger_paints, Some(false));
    screenshot::save(&mut h, "phone-finger-paint");
    // The sheet can cover the globe.
    lower_sheet(&mut h);
    let view = h.state().globe.view;
    let c = h.state().globe.rect.center();
    let (from, to) = (c - vec2(60.0, 0.0), c + vec2(60.0, 40.0));
    drag(&mut h, from, to, None);
    assert!(line_features(&h, lines).is_empty());
    assert_ne!(h.state().globe.view, view);
    let view = h.state().globe.view;
    pencil_drag(&mut h, &queue, from, to, false);
    assert_eq!(line_features(&h, lines).len(), 1);
    assert_eq!(h.state().globe.view, view);

    // The switch is also in the Brush panel of an iPad, and it is off there.
    let mut h = pad(BOARDS[0]);
    h.state_mut().globe.tool = Tool::Brush;
    open_panel(&mut h, "Brush");
    assert!(control(&h, FINGER_PAINT).is_some());
    assert!(!h.state().finger_paints());
    screenshot::save(&mut h, "pad-finger-paint");
}

#[test]
fn one_finger_draws_a_line_and_places_a_point_on_a_phone() {
    let (mut h, lines) = phone_with(false, GeometryKind::Line);
    assert!(h.state().globe.lining());
    let view = h.state().globe.view;
    let c = h.state().globe.rect.center();
    drag(&mut h, c - vec2(60.0, 0.0), c + vec2(60.0, 40.0), None);
    assert_eq!(line_features(&h, lines).len(), 1);
    assert_eq!(h.state().globe.view, view);

    let (mut h, points) = phone_with(false, GeometryKind::Point);
    assert!(h.state().globe.placing());
    let c = h.state().globe.rect.center();
    touch(&mut h, egui::TouchPhase::Start, c, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, c, None);
    h.run_steps(3);
    assert_eq!(line_features(&h, points).len(), 1);
    assert_eq!(h.state().globe.view, view);
}

#[test]
fn two_fingers_zoom_the_globe_on_a_phone_and_do_not_draw() {
    // The second finger comes in the same frame, and while the first can
    // still be a gesture.
    for gap in [0, 1] {
        let (mut h, lines) = phone_with(false, GeometryKind::Line);
        let zoom = h.state().globe.view.zoom;
        pinch(&mut h, gap);
        let after = h.state().globe.view.zoom;
        assert!((after / zoom - 2.0).abs() < 0.05, "gap {gap}: {after}");
        assert!(line_features(&h, lines).is_empty(), "gap {gap}");
        assert!(!h.state().globe.nav.active(), "gap {gap}");
    }
}

#[test]
fn a_second_finger_ends_the_stroke_of_the_first_and_zooms() {
    use egui::TouchPhase::{End, Move, Start};
    let (mut h, lines) = phone_with(false, GeometryKind::Line);
    let zoom = h.state().globe.view.zoom;
    let c = h.state().globe.rect.center();
    finger(&mut h, 1, Start, c - vec2(80.0, 0.0));
    h.step();
    finger(&mut h, 1, Move, c - vec2(40.0, 0.0));
    h.step();
    finger(&mut h, 2, Start, c + vec2(40.0, 0.0));
    h.step();
    finger(&mut h, 1, Move, c - vec2(80.0, 0.0));
    finger(&mut h, 2, Move, c + vec2(80.0, 0.0));
    h.step();
    for id in [1, 2] {
        finger(&mut h, id, End, c);
    }
    h.run_steps(3);
    let features = line_features(&h, lines);
    assert_eq!(features.len(), 1);
    let after = h.state().globe.view.zoom;
    assert!((after / zoom - 2.0).abs() < 0.05, "{after}");
}

#[test]
fn a_tap_of_two_or_three_fingers_is_undo_or_redo_on_a_phone() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, lines) = phone_with(false, GeometryKind::Line);
    let state = h.state_mut();
    state.session = Some(Session::open(&dir.path().join("w.gpkg"), &mut state.doc).unwrap());
    state.save_waiting().unwrap();
    h.run_steps(2);
    let c = h.state().globe.rect.center();
    drag(&mut h, c - vec2(60.0, 0.0), c + vec2(60.0, 40.0), None);
    for _ in 0..3 {
        step_and_save(&mut h, false);
    }
    let view = h.state().globe.view;
    assert_eq!(line_features(&h, lines).len(), 1);
    tap_fingers(&mut h, 2);
    assert!(line_features(&h, lines).is_empty());
    tap_fingers(&mut h, 3);
    assert_eq!(line_features(&h, lines).len(), 1);
    assert_eq!(h.state().globe.view, view);
}

#[test]
fn one_finger_turns_the_globe_with_move_on_a_phone_and_with_the_line_tool_on_an_ipad() {
    let mut h = phone(false);
    h.state_mut().globe.tool = Tool::Pan;
    h.run_steps(2);
    let view = h.state().globe.view;
    let c = h.state().globe.rect.center();
    drag(&mut h, c - vec2(60.0, 0.0), c + vec2(60.0, 40.0), None);
    assert_ne!(h.state().globe.view, view);

    let (mut h, lines) = phone_with(false, GeometryKind::Line);
    h.state_mut().globe.nav.no_pen = false;
    let view = h.state().globe.view;
    drag(&mut h, c - vec2(60.0, 0.0), c + vec2(60.0, 40.0), None);
    assert!(line_features(&h, lines).is_empty());
    assert_ne!(h.state().globe.view, view);
    // The pen draws.
    drag(&mut h, c - vec2(60.0, 0.0), c + vec2(60.0, 40.0), Some(0.5));
    assert_eq!(line_features(&h, lines).len(), 1);
}

#[test]
#[ignore = "gpu"]
fn one_finger_paints_with_no_pressure_on_a_phone() {
    let _gpu = one_gpu_test();
    let mut h = phone(true);
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    let view = h.state().globe.view;
    let before = middle_level(&h);
    let c = h.state().globe.rect.center();
    drag(&mut h, c - vec2(40.0, 0.0), c + vec2(40.0, 0.0), None);
    settle(&mut h);
    let level = middle_level(&h);
    assert!(level > before, "{level} after {before}");
    assert_eq!(h.state().globe.view, view);
    // A finger with a force paints as one with no force.
    tap_fingers(&mut h, 2);
    settle(&mut h);
    assert_eq!(middle_level(&h), before);
    drag(&mut h, c - vec2(40.0, 0.0), c + vec2(40.0, 0.0), Some(0.05));
    settle(&mut h);
    assert_eq!(middle_level(&h), level);
    assert_eq!(h.state().globe.pen.stats.force, None);
    assert_eq!(h.state().globe.view, view);
}

#[test]
#[ignore = "gpu"]
fn two_fingers_zoom_the_globe_with_the_brush_on_a_phone_and_do_not_paint() {
    let _gpu = one_gpu_test();
    let mut h = phone(true);
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    let before = middle_level(&h);
    assert!(!h.state().globe.can_undo());
    for gap in [0, 1] {
        let zoom = h.state().globe.view.zoom;
        pinch(&mut h, gap);
        settle(&mut h);
        assert!(!h.state().globe.can_undo(), "gap {gap}");
        let after = h.state().globe.view.zoom;
        assert!((after / zoom - 2.0).abs() < 0.05, "gap {gap}: {after}");
        assert_eq!(middle_level(&h), before, "gap {gap}");
    }
}

#[test]
#[ignore = "gpu"]
fn a_tap_of_two_or_three_fingers_is_undo_or_redo_of_a_finger_stroke() {
    let _gpu = one_gpu_test();
    let mut h = phone(true);
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    let before = middle_level(&h);
    let c = h.state().globe.rect.center();
    drag(&mut h, c - vec2(40.0, 0.0), c + vec2(40.0, 0.0), None);
    settle(&mut h);
    let level = middle_level(&h);
    assert!(level > before);
    tap_fingers(&mut h, 2);
    settle(&mut h);
    assert_eq!(middle_level(&h), before);
    tap_fingers(&mut h, 3);
    settle(&mut h);
    assert_eq!(middle_level(&h), level);
}

/// A stroke of the Apple Pencil, as UIKit gives it: the samples in the
/// queue, and the same touch in egui. The touch of a pen on a phone can
/// have a force that is not the force of the queue. With `palm`, a second
/// touch comes down and lifts while the pen is down.
fn pencil_drag(h: &mut Pad, queue: &PenQueue, from: Pos2, to: Pos2, palm: bool) {
    use egui::TouchPhase::{End, Move, Start};
    let sample = |phase, pos: Pos2, i: u32| PenEvent {
        phase,
        pos: [pos.x, pos.y],
        force: 0.8,
        altitude: Some(1.0),
        azimuth: Some(2.0),
        height: None,
        time: 100.0 + f64::from(i) / 120.0,
        touch: 1,
    };
    queue.push([sample(PenPhase::Down, from, 0)]);
    touch(h, Start, from, Some(0.3));
    h.step();
    let away = from + vec2(0.0, 80.0);
    for i in 1..=6 {
        let pos = from.lerp(to, i as f32 / 6.0);
        queue.push([sample(PenPhase::Move, pos, i)]);
        touch(h, Move, pos, Some(0.3));
        match i {
            2 if palm => finger(h, 2, Start, away),
            4 if palm => finger(h, 2, End, away + vec2(30.0, 0.0)),
            _ => {}
        }
        h.step();
    }
    queue.push([sample(PenPhase::Up, to, 7)]);
    touch(h, End, to, Some(0.3));
    h.run_steps(3);
}

#[test]
#[ignore = "gpu"]
fn the_pencil_paints_with_pressure_on_a_phone_and_fingers_still_paint_and_zoom() {
    let _gpu = one_gpu_test();
    let mut h = phone(true);
    let queue = PenQueue::default();
    h.state_mut().globe.pen.queue = Some(queue.clone());
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    let view = h.state().globe.view;
    let before = middle_level(&h);
    let c = h.state().globe.rect.center();
    let (from, to) = (c - vec2(40.0, 0.0), c + vec2(40.0, 0.0));
    pencil_drag(&mut h, &queue, from, to, true);
    settle(&mut h);
    let pencil = middle_level(&h);
    assert!(pencil > before, "{pencil} after {before}");
    assert_eq!(h.state().globe.view, view);
    assert_eq!(h.state().globe.pen.stats.force, Some(0.8));
    // The palm did not end the stroke.
    assert_eq!(h.state().globe.stats.last().unwrap().id, 1);

    // After the pencil, one finger paints and two fingers zoom.
    drag(&mut h, from, to, None);
    settle(&mut h);
    let finger = middle_level(&h);
    assert!(finger > pencil, "{finger} after {pencil}");
    assert_eq!(h.state().globe.view, view);
    let zoom = h.state().globe.view.zoom;
    pinch(&mut h, 0);
    settle(&mut h);
    let after = h.state().globe.view.zoom;
    assert!((after / zoom - 2.0).abs() < 0.05, "{after}");
    assert_eq!(middle_level(&h), finger);
}

#[test]
fn a_swipe_renames_a_layer_in_the_list() {
    use vale_app::ui::pad::widgets::RENAME;
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        open_panel(&mut h, "Layers");
        swipe(&mut h, "Rivers", -120.0);
        assert!(control(&h, "Delete Rivers").is_some(), "{what}");
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-layer-swipe");
        }
        tap(&mut h, &format!("{RENAME} Rivers"));
        assert!(control(&h, LAYER_NAME).is_some(), "{what}");
        check_controls(&h, &what);
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-layer-rename");
        }
        // The name changes when the field loses the focus.
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(1);
        h.event(egui::Event::Text("Streams".to_owned()));
        h.run_steps(1);
        assert!(layer_names(&h).contains(&"Rivers".to_string()), "{what}");
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        assert!(control(&h, LAYER_NAME).is_none(), "{what}");
        assert!(layer_names(&h).contains(&"Streams".to_string()), "{what}");

        // An empty name keeps the old name.
        swipe(&mut h, "Streams", -120.0);
        tap(&mut h, &format!("{RENAME} Streams"));
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(1);
        h.key_press(egui::Key::Backspace);
        h.run_steps(1);
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        assert!(layer_names(&h).contains(&"Streams".to_string()), "{what}");
    }
}

#[test]
fn the_selectable_cell_and_list_fit_in_the_world_on_each_screen() {
    use vale_app::ui::pad::selectable::{
        ACTIVE_LAYER, DESELECT_ALL, SELECT_ALL, SELECTABLE, layer_row_name,
    };
    for (size, safe) in measure_screens() {
        let what = format!("{size:?}");
        let mut h = safe_pad(size, safe);
        let rivers = vector(&h, "Rivers");
        h.state_mut().select(Some(LayerRef::Vector(rivers)));
        h.state_mut().globe.tool = Tool::Select;
        h.run_steps(2);
        scroll_strip_to(&mut h, SELECTABLE);
        assert!(control(&h, SELECTABLE).is_some(), "{what}");
        check_controls(&h, &what);
        check_safe(&h, size, safe, &what);
        tap(&mut h, SELECTABLE);
        assert!(h.state().pad.selectable, "{what}");
        let row = layer_row_name("Rivers");
        for name in [ACTIVE_LAYER, SELECT_ALL, DESELECT_ALL] {
            let rect = control(&h, name).unwrap_or_else(|| panic!("{what}: {name}"));
            assert!(rect.height() >= 44.0, "{what}: {name}");
        }
        check_safe(&h, size, safe, &what);
        if control(&h, &row).is_some() {
            tap(&mut h, &row);
            assert!(h.state().selectable_checked(rivers), "{what}");
            assert!(h.state().pad.selectable, "{what}");
        }
        tap(&mut h, ACTIVE_LAYER);
        assert_eq!(
            h.state().selectable,
            vale_app::ui::select::Selectable::Active,
            "{what}"
        );
    }
}

#[test]
fn a_long_press_shows_the_name_of_a_tool_and_a_longer_hold_opens_its_modes() {
    use vale_app::ui::pad::flyout::HOLD_HINT;
    let mut h = pad(BOARDS[0]);
    quick_tap(&mut h, "Pan");
    let tools = h.state().pad.rects.unwrap().tools;
    // The cells show icons only.
    assert_eq!(control(&h, MEASURE).unwrap().size(), vec2(44.0, 44.0));
    assert!(h.query_by_label_contains(HOLD_HINT).is_none());

    // A hold on a tool with no modes shows its name. The end of the hold
    // does not choose the tool.
    let pos = control(&h, MEASURE).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, pos, None);
    let mut steps = 0;
    while h.state().pad.flyouts.tip.is_none() && steps < 120 {
        h.step();
        steps += 1;
    }
    let tip = h.state().pad.flyouts.tip.clone().expect("a tooltip");
    assert!(steps > 1);
    assert_eq!((tip.name.as_str(), tip.modes), (MEASURE, false));
    let card = h.state().pad.flyouts.tip_rect.unwrap();
    assert!(card.left() > tools.right());
    assert_eq!(card.center().y, tip.cell.center().y);
    h.run_steps(60);
    assert!(h.state().pad.flyouts.tip.is_some());
    assert_eq!(h.state().pad.flyouts.open, None);
    touch(&mut h, egui::TouchPhase::End, pos, None);
    h.run_steps(3);
    assert_eq!(h.state().globe.tool, Tool::Pan);
    assert_eq!(h.state().pad.flyouts.tip, None);

    // A hold on a brush cell shows the mode and the hint. A longer hold
    // opens the modes and hides the tooltip.
    let pos = control(&h, TERRAIN).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, pos, None);
    let mut steps = 0;
    while h.state().pad.flyouts.tip.is_none() && steps < 120 {
        h.step();
        steps += 1;
    }
    let tip = h.state().pad.flyouts.tip.clone().expect("a tooltip");
    let face = h.state().pad.brush_faces[1].unwrap().0;
    assert_eq!((tip.name.as_str(), tip.modes), (face, true));
    screenshot::save(&mut h, "pad-tooltip");
    assert_eq!(h.state().pad.flyouts.open, None);
    let mut more = 0;
    while h.state().pad.flyouts.open.is_none() && more < 120 {
        h.step();
        more += 1;
    }
    assert!(more > 1);
    let terrain = Flyout::Brush(ModeGroup::ALL[1]);
    assert_eq!(h.state().pad.flyouts.open, Some(terrain));
    assert_eq!(h.state().pad.flyouts.tip, None);
    touch(&mut h, egui::TouchPhase::End, pos, None);
    h.run_steps(3);
    assert_eq!(h.state().globe.tool, Tool::Pan);
    assert_eq!(h.state().pad.flyouts.open, Some(terrain));
}

#[test]
fn the_panels_button_opens_a_menu_with_a_tile_for_each_panel() {
    use vale_app::ui::pad::panels_menu::{self, CLOSE_ALL, RESET_LAYOUT};
    let open_tiles = |h: &Pad| -> Vec<&'static str> {
        let groups = panels_menu::world(h.state());
        let tiles = groups.iter().flat_map(|g| g.tiles.iter());
        tiles.filter(|t| t.open).map(|t| t.name).collect()
    };
    for size in BOARDS {
        let mut h = pad(size);
        quick_tap(&mut h, "Pan");
        tap(&mut h, PANELS);
        assert!(h.state().pad.panels_menu, "{size:?}");
        // The menu is on the right edge, below the top row. On a compact
        // screen, it floats 8 points from the edge, or from the rail.
        let menu = h.state().pad.panels_menu_rect.unwrap();
        let rects = h.state().pad.rects.unwrap();
        let right = match (rects.class, rects.rail) {
            (WidthClass::Compact, true) => rects.tools.left() - 8.0,
            (WidthClass::Compact, false) => size.0 - 8.0,
            _ => size.0,
        };
        assert_eq!(menu.right(), right, "{size:?}");
        assert!(menu.top() > rects.actions.bottom(), "{size:?}");
        for name in [
            "Layers",
            select::ATTRIBUTES,
            "Toolbox",
            "Brush",
            CLOSE_ALL,
            RESET_LAYOUT,
        ] {
            let tile = control(&h, name).unwrap_or_else(|| panic!("{size:?}: {name}"));
            assert!(menu.contains_rect(tile), "{size:?}: {name}");
        }
        // No tile is off, also the Brush tile with the Move tool.
        assert!(!disabled(&h, "Brush"), "{size:?}");
        check_controls(&h, &format!("{size:?} with the Panels menu"));

        // A tap on a tile opens its panel and closes the menu. A tap on
        // the tile of an open panel closes the panel.
        tap(&mut h, "Layers");
        assert!(h.state().pad.is_open(Panel::Layers), "{size:?}");
        assert!(!h.state().pad.panels_menu, "{size:?}");
        assert_eq!(open_tiles(&h), ["Layers"], "{size:?}");
        open_panel(&mut h, "Toolbox");
        assert!(h.state().pad.is_open(Panel::Toolbox), "{size:?}");
        // On a compact screen, the panel is a new tab of the sheet.
        assert!(h.state().pad.is_open(Panel::Layers), "{size:?}");
        open_panel(&mut h, "Toolbox");
        assert!(!h.state().pad.is_open(Panel::Toolbox), "{size:?}");
        assert!(h.state().pad.is_open(Panel::Layers), "{size:?}");
        open_panel(&mut h, "Layers");
        assert!(h.state().pad.dock().panes.is_empty(), "{size:?}");

        // With a brush, the Brush tile opens the Brush panel.
        quick_tap(&mut h, SCULPT);
        open_panel(&mut h, "Brush");
        assert!(h.state().pad.is_open(Panel::Brush), "{size:?}");
        open_panel(&mut h, select::ATTRIBUTES);
        assert!(h.state().pad.is_open(Panel::Attributes), "{size:?}");

        // Close all closes each panel.
        open_panel(&mut h, CLOSE_ALL);
        assert!(open_tiles(&h).is_empty(), "{size:?}");
        assert!(h.state().pad.panels.is_empty(), "{size:?}");

        // A tap outside the menu closes it.
        tap(&mut h, PANELS);
        let outside = pos2(size.0 / 2.0, menu.bottom() + 40.0);
        finger_tap(&mut h, outside);
        assert!(!h.state().pad.panels_menu, "{size:?}");
        // The Panels button closes the menu too.
        tap(&mut h, PANELS);
        tap(&mut h, PANELS);
        assert!(!h.state().pad.panels_menu, "{size:?}");
    }
}

/// The panes of the dock of the World workspace, by their tabs.
fn dock_tabs(h: &Pad) -> Vec<Vec<Panel>> {
    let panes = &h.state().pad.docks.world.panes;
    panes.iter().map(|p| p.tabs.clone()).collect()
}

/// A layout with these panes in the dock.
fn docked(size: (f32, f32), panes: &[&[Panel]]) -> Pad {
    let mut h = pad(size);
    for tabs in panes {
        h.state_mut().pad.docks.world.open_tabs(tabs);
    }
    h.run_steps(3);
    h
}

#[test]
fn each_pane_has_a_bar_below_it_that_changes_its_height() {
    use vale_app::ui::pad::panes::BAR;
    let mut h = docked(BOARDS[0], &[&[Panel::Layers], &[Panel::Attributes]]);
    let (layers, attributes) = (
        panel(&h, Panel::Layers).unwrap(),
        panel(&h, Panel::Attributes).unwrap(),
    );
    assert_eq!(layers.top(), h.state().pad.rects.unwrap().column_top);
    assert_eq!(attributes.top(), layers.bottom() + BAR);
    assert_eq!(
        (attributes.left(), attributes.right()),
        (layers.left(), 1194.0)
    );

    // The last pane has a bar too, at the bottom of the dock.
    let dock = h.state().pad.dock_ui.rect.unwrap();
    assert_eq!(dock.bottom(), attributes.bottom() + BAR + 10.0);

    // The pane above the bar gets shorter. The pane below it shows all its
    // content, so it keeps its height and moves up.
    let bar = pos2(layers.center().x, layers.bottom() + BAR / 2.0);
    drag(&mut h, bar, bar - vec2(0.0, 40.0), None);
    let (above, below) = (
        panel(&h, Panel::Layers).unwrap(),
        panel(&h, Panel::Attributes).unwrap(),
    );
    assert!(
        (above.height() - (layers.height() - 40.0)).abs() < 1.0,
        "{above:?}"
    );
    assert!(
        (below.height() - attributes.height()).abs() < 1.0,
        "{below:?}"
    );
    assert_eq!(below.top(), above.bottom() + BAR);
    let panes = &h.state().pad.docks.world.panes;
    assert!(panes[0].height.is_some() && panes[1].height.is_none());

    // The bar takes a touch 44 points high. The last bar is at the bottom
    // of the dock, and its touch area ends there.
    let mut one = docked(BOARDS[0], &[&[Panel::Layers]]);
    let before = panel(&one, Panel::Layers).unwrap();
    let bottom = one.state().pad.dock_ui.rect.unwrap().bottom();
    assert_eq!(bottom, before.bottom() + BAR + 10.0);
    let at = pos2(before.center().x, bottom - 6.0);
    drag(&mut one, at, at - vec2(0.0, 30.0), None);
    // The first step of the drag goes to its start.
    let after = panel(&one, Panel::Layers).unwrap();
    let less = before.height() - after.height();
    assert!((20.0..=30.0).contains(&less), "{after:?}");

    // The pane grows back into the free room, and never past its content.
    let bar = pos2(above.center().x, above.bottom() + BAR / 2.0);
    drag(&mut h, bar, bar + vec2(0.0, 200.0), None);
    let grown = panel(&h, Panel::Layers).unwrap();
    assert!((grown.height() - layers.height()).abs() < 1.0, "{grown:?}");
}

#[test]
fn the_handle_changes_the_width_of_the_dock_and_a_wide_dock_names_each_tab() {
    use vale_app::ui::pad::dock_ui::{DOCK_WIDTH, tab_name};
    let mut h = docked(BOARDS[0], &[&[Panel::Layers, Panel::Toolbox]]);
    let width = |h: &Pad| h.state().pad.docks.world.width;
    assert_eq!(width(&h), 340.0);
    assert_eq!(control(&h, &tab_name(TOOLBOX)).unwrap().width(), 44.0);

    // During the drag, the dock shows its width.
    let handle = control(&h, DOCK_WIDTH).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, handle, None);
    h.step();
    for i in 1..=6 {
        let at = handle - vec2(50.0 * i as f32, 0.0);
        touch(&mut h, egui::TouchPhase::Move, at, None);
        h.step();
    }
    assert!(h.state().pad.dock_ui.drag.is_some());
    touch(
        &mut h,
        egui::TouchPhase::End,
        handle - vec2(300.0, 0.0),
        None,
    );
    h.run_steps(3);
    assert_eq!(width(&h), 520.0);
    assert!(h.state().pad.dock_ui.drag.is_none());
    assert_eq!(panel(&h, Panel::Layers).unwrap().width(), 520.0);
    assert!(control(&h, &tab_name(TOOLBOX)).unwrap().width() > 44.0);

    // A drag that stops less than 40 points past the narrowest dock keeps
    // the dock.
    let handle = control(&h, DOCK_WIDTH).unwrap().center();
    drag(&mut h, handle, handle + vec2(240.0, 0.0), None);
    assert_eq!(width(&h), 300.0);
    assert!(!h.state().pad.docks.world.collapsed);
    for (dock, named) in [(419.0, false), (420.0, true)] {
        h.state_mut().pad.docks.world.width = dock;
        h.run_steps(2);
        let tab = control(&h, &tab_name(TOOLBOX)).unwrap();
        assert_eq!(tab.width() > 44.0, named, "{dock}");
    }
}

/// A tap of a finger on the canvas, at `pos`.
fn tap_at(h: &mut Pad, pos: Pos2) {
    touch(h, egui::TouchPhase::Start, pos, None);
    h.step();
    touch(h, egui::TouchPhase::End, pos, None);
    h.run_steps(3);
}

#[test]
fn a_tap_on_the_canvas_closes_no_pane() {
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    toolbox(&mut h);
    let c = h.state().globe.rect.center();
    drag(&mut h, c - vec2(40.0, 0.0), c + vec2(40.0, 0.0), Some(0.5));
    pen_tap_at(&mut h, c);
    tap_at(&mut h, c);
    tap_at(&mut h, c + vec2(30.0, 30.0));
    assert_eq!(dock_tabs(&h), [[Panel::Layers], [Panel::Toolbox]]);
}

/// Closes a panel with the menu of its tab, or of the title of its pane.
fn close_panel(h: &mut Pad, name: &str) {
    use vale_app::ui::pad::dock_ui::{close_name, move_name, tab_name};
    let tab = tab_name(name);
    let target = if control(h, &tab).is_some() {
        tab
    } else {
        move_name(name)
    };
    long_press(h, &target);
    tap(h, &close_name(name));
}

#[test]
fn a_long_press_on_a_tab_opens_its_menu() {
    use vale_app::ui::pad::dock_ui::{MOVE_TO_NEW_PANE, close_name, move_name, tab_name};
    let mut h = docked(
        BOARDS[0],
        &[&[Panel::Layers, Panel::Toolbox], &[Panel::Attributes]],
    );
    // A header has no Pin button and no Close button.
    assert!(control(&h, "Pin Layers").is_none());
    assert!(control(&h, &close_name("Layers")).is_none());
    long_press(&mut h, &tab_name(TOOLBOX));
    let menu = h.state().pad.dock_ui.menu.expect("no menu");
    assert_eq!(menu.panel, Panel::Toolbox);
    // The release does not choose the tab.
    assert!(h.state().pad.shows(Panel::Layers));
    check_controls(&h, "the menu of a tab");
    screenshot::save(&mut h, "pad-tab-menu");
    tap(&mut h, MOVE_TO_NEW_PANE);
    assert_eq!(
        dock_tabs(&h),
        [
            vec![Panel::Layers],
            vec![Panel::Toolbox],
            vec![Panel::Attributes]
        ]
    );
    assert!(h.state().pad.dock_ui.menu.is_none());

    // A pane with one tab has the menu on its title, with no Move row.
    long_press(&mut h, &move_name(select::ATTRIBUTES));
    assert!(control(&h, MOVE_TO_NEW_PANE).is_none());
    tap(&mut h, &close_name(select::ATTRIBUTES));
    assert_eq!(dock_tabs(&h), [[Panel::Layers], [Panel::Toolbox]]);

    // A tap outside closes the menu.
    long_press(&mut h, &move_name("Layers"));
    assert!(h.state().pad.dock_ui.menu.is_some());
    let c = h.state().globe.rect.center();
    tap_at(&mut h, c);
    assert!(h.state().pad.dock_ui.menu.is_none());
    assert_eq!(dock_tabs(&h), [[Panel::Layers], [Panel::Toolbox]]);
}

#[test]
fn a_drag_of_a_tab_opens_no_menu() {
    use vale_app::ui::pad::dock_ui::tab_name;
    let mut h = docked(BOARDS[0], &[&[Panel::Layers, Panel::Toolbox]]);
    let from = control(&h, &tab_name(TOOLBOX)).unwrap().center();
    let dock = h.state().pad.dock_ui.rect.unwrap();
    drag(&mut h, from, pos2(from.x, dock.bottom() + 10.0), None);
    assert_eq!(dock_tabs(&h), [[Panel::Layers], [Panel::Toolbox]]);
    assert!(h.state().pad.dock_ui.menu.is_none());
}

fn folded(h: &Pad) -> Vec<bool> {
    let panes = &h.state().pad.docks.world.panes;
    panes.iter().map(|p| p.folded).collect()
}

#[test]
fn a_tap_on_the_open_tab_folds_the_pane_to_its_header() {
    use vale_app::ui::pad::dock_ui::{fold_name, tab_name};
    use vale_app::ui::pad::geometry::ROW;
    use vale_app::ui::pad::panes::BAR;
    let mut h = docked(
        BOARDS[0],
        &[&[Panel::Layers, Panel::Toolbox], &[Panel::Brush]],
    );
    let brush = panel(&h, Panel::Brush).unwrap();
    quick_tap(&mut h, &tab_name("Layers"));
    assert_eq!(folded(&h), [true, false]);
    // The folded pane is its header, and the pane below moves up.
    let layers = panel(&h, Panel::Layers).unwrap();
    assert_eq!(layers.height(), ROW);
    let below = panel(&h, Panel::Brush).unwrap();
    assert_eq!(below.top(), layers.bottom() + BAR);
    assert!(below.top() < brush.top());
    // The chevron points right, and a tap on it opens the pane.
    assert!(control(&h, &fold_name("Layers", false)).is_none());
    check_controls(&h, "a folded pane");
    screenshot::save(&mut h, "pad-folded-pane");
    quick_tap(&mut h, &fold_name("Layers", true));
    assert_eq!(folded(&h), [false, false]);
    // A tap on another tab shows it and opens the pane.
    quick_tap(&mut h, &tab_name("Layers"));
    quick_tap(&mut h, &tab_name(TOOLBOX));
    assert_eq!(folded(&h), [false, false]);
    assert!(h.state().pad.shows(Panel::Toolbox));
    // A tap on the title of a pane with one tab folds it, and the chevron
    // folds it too.
    use vale_app::ui::pad::dock_ui::move_name;
    quick_tap(&mut h, &move_name("Brush"));
    assert_eq!(folded(&h), [false, true]);
    quick_tap(&mut h, &move_name("Brush"));
    assert_eq!(folded(&h), [false, false]);
    quick_tap(&mut h, &fold_name("Brush", false));
    assert_eq!(folded(&h), [false, true]);
    // A folded pane has no resize bar.
    let brush = panel(&h, Panel::Brush).unwrap();
    let bar = pos2(brush.center().x, brush.bottom() + BAR / 2.0);
    drag(&mut h, bar, bar + vec2(0.0, -60.0), None);
    assert_eq!(panel(&h, Panel::Brush).unwrap().height(), ROW);
    assert_eq!(h.state().pad.docks.world.panes[1].height, None);
}

#[test]
fn the_menu_of_a_tab_folds_and_opens_the_pane() {
    use vale_app::ui::pad::dock_ui::{COLLAPSE_PANE, EXPAND_PANE, move_name, tab_name};
    let mut h = docked(
        BOARDS[0],
        &[&[Panel::Layers, Panel::Toolbox], &[Panel::Brush]],
    );
    long_press(&mut h, &tab_name(TOOLBOX));
    assert!(control(&h, EXPAND_PANE).is_none());
    check_controls(&h, "the menu of a tab");
    tap(&mut h, COLLAPSE_PANE);
    assert_eq!(folded(&h), [true, false]);
    // The release did not choose the tab.
    assert!(h.state().pad.shows(Panel::Layers));
    long_press(&mut h, &move_name("Brush"));
    tap(&mut h, COLLAPSE_PANE);
    assert_eq!(folded(&h), [true, true]);
    long_press(&mut h, &tab_name("Layers"));
    tap(&mut h, EXPAND_PANE);
    assert_eq!(folded(&h), [false, true]);
}

#[test]
fn a_tile_opens_a_folded_pane() {
    use vale_app::ui::pad::dock_ui::tab_name;
    let mut h = docked(BOARDS[0], &[&[Panel::Layers, Panel::Toolbox]]);
    quick_tap(&mut h, &tab_name("Layers"));
    assert_eq!(folded(&h), [true]);
    // The tile of the panel that shows opens the pane, and does not close
    // the panel.
    open_panel(&mut h, "Layers");
    assert_eq!(folded(&h), [false]);
    assert!(h.state().pad.shows(Panel::Layers));
    // The tile of a tab behind shows it and opens the pane.
    quick_tap(&mut h, &tab_name("Layers"));
    toolbox(&mut h);
    assert_eq!(folded(&h), [false]);
    assert!(h.state().pad.shows(Panel::Toolbox));
}

/// A drag of a finger on the header control `name` by `by`.
fn drag_header(h: &mut Pad, name: &str, by: egui::Vec2) {
    let from = control(h, name)
        .unwrap_or_else(|| panic!("no control `{name}`"))
        .center();
    drag(h, from, from + by, None);
}

#[test]
fn a_swipe_to_the_right_on_a_header_hides_the_dock() {
    use vale_app::ui::pad::dock_ui::{move_name, tab_name};
    for name in [tab_name("Layers"), tab_name(TOOLBOX), move_name("Brush")] {
        let mut h = docked(
            BOARDS[0],
            &[&[Panel::Layers, Panel::Toolbox], &[Panel::Brush]],
        );
        let before = dock_tabs(&h);
        drag_header(&mut h, &name, vec2(240.0, 10.0));
        let dock = &h.state().pad.docks.world;
        assert!(dock.collapsed, "{name}");
        // The panes stay as they were.
        assert_eq!(dock_tabs(&h), before, "{name}");
        assert!(h.state().pad.panels.is_empty(), "{name}");
        assert!(h.state().pad.dock_ui.drag.is_none(), "{name}");
    }
}

#[test]
fn a_short_swipe_on_a_header_keeps_the_dock() {
    use vale_app::ui::pad::dock_ui::tab_name;
    let mut h = docked(
        BOARDS[0],
        &[&[Panel::Layers, Panel::Toolbox], &[Panel::Brush]],
    );
    let rect = panel(&h, Panel::Layers).unwrap();
    // During the swipe, the dock moves with the finger.
    let from = control(&h, &tab_name(TOOLBOX)).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, from, None);
    h.step();
    for i in 1..=4 {
        let at = from + vec2(15.0 * i as f32, 0.0);
        touch(&mut h, egui::TouchPhase::Move, at, None);
        h.step();
    }
    h.step();
    let moved = panel(&h, Panel::Layers).unwrap();
    assert!(moved.left() > rect.left() + 30.0, "{moved:?}");
    touch(&mut h, egui::TouchPhase::End, from + vec2(60.0, 0.0), None);
    h.run_steps(3);
    assert!(!h.state().pad.docks.world.collapsed);
    assert_eq!(panel(&h, Panel::Layers), Some(rect));
    assert_eq!(
        dock_tabs(&h),
        [vec![Panel::Layers, Panel::Toolbox], vec![Panel::Brush]]
    );
    assert!(h.state().pad.dock_ui.menu.is_none());
}

#[test]
fn a_vertical_drag_on_a_header_still_moves_the_pane() {
    use vale_app::ui::pad::dock_ui::{move_name, tab_name};
    let mut h = docked(
        BOARDS[0],
        &[&[Panel::Layers, Panel::Toolbox], &[Panel::Brush]],
    );
    let dock = h.state().pad.dock_ui.rect.unwrap();
    // The empty part of the header moves the pane below the other pane.
    let name = move_name("Layers");
    let from = control(&h, &name).unwrap().center();
    drag(&mut h, from, pos2(from.x + 20.0, dock.bottom() - 4.0), None);
    assert!(!h.state().pad.docks.world.collapsed);
    assert_eq!(
        dock_tabs(&h),
        [vec![Panel::Brush], vec![Panel::Layers, Panel::Toolbox]]
    );
    // A tab moves to a pane of its own.
    let from = control(&h, &tab_name(TOOLBOX)).unwrap().center();
    let dock = h.state().pad.dock_ui.rect.unwrap();
    drag(&mut h, from, pos2(from.x + 20.0, dock.bottom() - 4.0), None);
    assert!(!h.state().pad.docks.world.collapsed);
    assert_eq!(
        dock_tabs(&h),
        [
            vec![Panel::Brush],
            vec![Panel::Layers],
            vec![Panel::Toolbox]
        ]
    );
}

#[test]
fn the_brush_pane_stays_with_a_tool_that_has_no_settings() {
    use vale_app::ui::pad::NO_SETTINGS;
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(h.state().pad.is_open(Panel::Brush));
    h.state_mut().globe.tool = Tool::Pan;
    h.run_steps(3);
    assert!(h.state().pad.is_open(Panel::Brush));
    let hint = h.query_by_label(NO_SETTINGS);
    assert!(hint.is_some());
}

#[test]
fn a_drag_of_the_handle_to_the_edge_collapses_the_dock_and_the_edge_tab_shows_it() {
    use vale_app::ui::pad::dock_ui::{DOCK_WIDTH, SHOW_DOCK};
    let mut h = docked(BOARDS[0], &[&[Panel::Layers]]);
    let handle = control(&h, DOCK_WIDTH).unwrap().center();
    drag(&mut h, handle, pos2(1194.0, handle.y), None);
    let dock = &h.state().pad.docks.world;
    assert!(dock.collapsed);
    assert_eq!(dock.panes.len(), 1);
    assert!(h.state().pad.panels.is_empty());
    assert!(control(&h, DOCK_WIDTH).is_none());
    check_controls(&h, "a collapsed dock");
    // A tap on the tab at the edge shows the dock.
    let tab = control(&h, SHOW_DOCK).unwrap();
    assert_eq!(tab.right(), 1194.0);
    assert!(tab.height() >= 44.0 && tab.width() >= 44.0);
    tap(&mut h, SHOW_DOCK);
    assert!(!h.state().pad.docks.world.collapsed);
    assert!(panel(&h, Panel::Layers).is_some());
    // A pull of the tab past the middle of the dock shows it too, and a
    // short pull leaves it hidden.
    h.state_mut().pad.docks.world.collapsed = true;
    h.run_steps(3);
    let tab = control(&h, SHOW_DOCK).unwrap().center();
    drag(&mut h, tab, tab - vec2(80.0, 0.0), None);
    assert!(h.state().pad.docks.world.collapsed);
    let tab = control(&h, SHOW_DOCK).unwrap().center();
    drag(&mut h, tab, tab - vec2(240.0, 0.0), None);
    assert!(!h.state().pad.docks.world.collapsed);
}

#[test]
fn the_dock_stays_at_the_edge_of_the_screen_while_it_slides_in() {
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    h.state_mut().pad.docks.world.collapsed = true;
    h.run_steps(60);
    // The springs run, as they do on a device.
    h.state_mut().headless = false;
    h.state_mut().pad.docks.world.collapsed = false;
    let mut shown = 0;
    for _ in 0..60 {
        h.step();
        if let Some(dock) = h.state().pad.dock_ui.rect {
            // The spring of the slide overshoots, and the dock does not
            // leave the edge, so its corners there stay square.
            assert!(dock.right() >= 1194.0, "{dock:?}");
            shown += 1;
        }
    }
    assert!(shown > 0);
}

#[test]
fn the_dock_button_hides_and_shows_the_dock_and_is_off_with_no_panes() {
    use vale_app::ui::pad::DOCK;
    use vale_app::ui::pad::dock_ui::{HIDE_DOCK, SHOW_DOCK};
    for size in [BOARDS[0], BOARDS[1]] {
        let mut h = pad(size);
        let what = format!("{size:?}");
        // With no panes, the button is off.
        assert!(control(&h, DOCK).is_none(), "{what}");
        assert!(disabled(&h, DOCK), "{what}");
        // The Dock button is at the right end, after the Panels button.
        // Undo, Redo, and a line are at their left.
        let actions = h.state().pad.rects.unwrap().actions;
        open_panel(&mut h, "Layers");
        let button = control(&h, DOCK).expect("a Dock button");
        let panels = control(&h, PANELS).unwrap();
        assert_eq!(
            panels.left(),
            actions.left() + 4.0 + 2.0 * 48.0 + 9.0 + 4.0,
            "{what}"
        );
        assert_eq!(button.left(), panels.left() + 48.0, "{what}");
        assert_eq!(panels.right() + 4.0, button.left(), "{what}");
        assert_eq!(button.size(), vec2(44.0, 44.0), "{what}");
        assert_eq!(toggled(&h, DOCK), Some(true), "{what}");
        // The Panels menu has no row of the dock.
        tap(&mut h, PANELS);
        assert!(h.state().pad.panels_menu, "{what}");
        for name in [HIDE_DOCK, SHOW_DOCK] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
            assert!(h.query_by_label(name).is_none(), "{what}: {name}");
        }
        tap(&mut h, PANELS);
        // A tap hides the dock, and a second tap shows it.
        tap(&mut h, DOCK);
        assert!(h.state().pad.docks.world.collapsed, "{what}");
        assert_eq!(toggled(&h, DOCK), Some(false), "{what}");
        assert!(h.state().pad.panels.is_empty(), "{what}");
        tap(&mut h, DOCK);
        assert!(!h.state().pad.docks.world.collapsed, "{what}");
        assert_eq!(toggled(&h, DOCK), Some(true), "{what}");
        assert!(panel(&h, Panel::Layers).is_some(), "{what}");
        // A panel that opens shows the dock.
        tap(&mut h, DOCK);
        toolbox(&mut h);
        assert!(!h.state().pad.docks.world.collapsed, "{what}");
        assert_eq!(dock_tabs(&h), [[Panel::Layers], [Panel::Toolbox]]);
        // The tile of an open panel of a collapsed dock shows it, and does
        // not close it.
        tap(&mut h, DOCK);
        open_panel(&mut h, "Layers");
        assert!(!h.state().pad.docks.world.collapsed, "{what}");
        assert!(h.state().pad.is_open(Panel::Layers), "{what}");
    }
    // A phone has no Dock button.
    let h = phone_pad();
    assert!(h.query_by_label(DOCK).is_none());
}

#[test]
fn the_globe_stays_in_place_when_the_dock_shows_and_hides() {
    use vale_app::ui::pad::DOCK;
    for size in BOARDS {
        for view in WORLD_VIEWS {
            let mut h = pad(size);
            let what = format!("{size:?} {view:?}");
            h.state_mut().globe.world_view = view;
            h.run_steps(2);
            let screen = Rect::from_min_size(Pos2::ZERO, size.into());
            let rect = h.state().globe.rect;
            assert_eq!(rect, screen, "{what}");
            let middle = |h: &Pad| {
                let globe = &h.state().globe;
                globe.unproject(globe.rect.center())
            };
            let center = middle(&h);
            open_panel(&mut h, "Layers");
            assert_eq!(h.state().globe.rect, rect, "{what}");
            assert_eq!(middle(&h), center, "{what}");
            if WidthClass::of(size.0) == WidthClass::Compact {
                continue;
            }
            tap(&mut h, DOCK);
            assert!(h.state().pad.docks.world.collapsed, "{what}");
            assert_eq!(h.state().globe.rect, rect, "{what}");
            assert_eq!(middle(&h), center, "{what}");
            tap(&mut h, DOCK);
            assert_eq!(h.state().globe.rect, rect, "{what}");
            assert_eq!(middle(&h), center, "{what}");
        }
    }
}

#[test]
fn each_workspace_keeps_its_dock_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = docked(BOARDS[0], &[&[Panel::Layers, Panel::Toolbox]]);
    h.state_mut().projects = Locations::single(dir.path());
    open_panel(&mut h, select::ATTRIBUTES);
    let docks = &mut h.state_mut().pad.docks;
    docks.world.width = 460.0;
    docks.world.collapsed = true;
    docks.atlas.open_new(Panel::Attributes);
    docks.atlas.width = 380.0;
    h.state_mut().save_resume();

    let mut next = state();
    next.projects = Locations::single(dir.path());
    next.restore();
    let world = &next.pad.docks.world;
    assert_eq!(world.panes.len(), 2);
    assert_eq!(world.panes[0].tabs, [Panel::Layers, Panel::Toolbox]);
    assert_eq!(world.panes[1].tabs, [Panel::Attributes]);
    assert_eq!(world.width, 460.0);
    assert!(world.collapsed);
    let atlas = &next.pad.docks.atlas;
    assert_eq!(atlas.panes[0].tabs, [Panel::Attributes]);
    assert_eq!(atlas.width, 380.0);
    assert!(!atlas.collapsed);
}

#[test]
fn on_a_phone_the_panes_are_the_tabs_of_one_sheet() {
    use vale_app::ui::pad::dock_ui::{DOCK_WIDTH, close_name, tab_name};
    let mut h = phone_pad();
    h.state_mut().pad.docks.world.open_new(Panel::Layers);
    h.run_steps(3);
    // A panel that opens on a compact screen is a new pane of the dock.
    open_panel(&mut h, TOOLBOX);
    let panes = h.state().pad.dock().panes.clone();
    assert_eq!(dock_tabs(&h), [[Panel::Layers], [Panel::Toolbox]]);
    // The two panes are two tabs of one sheet, and the sheet shows the
    // panel that opened last.
    let sheet = sheet_panel(&h.state().pad.rects.unwrap());
    assert_eq!(h.state().pad.panels, vec![(Panel::Toolbox, sheet)]);
    for name in [tab_name("Layers"), tab_name(TOOLBOX)] {
        assert!(control(&h, &name).is_some(), "{name}");
    }
    assert!(control(&h, "Pin Layers").is_none());
    assert!(control(&h, DOCK_WIDTH).is_none());
    check_controls(&h, "the sheet with two tabs");
    // A tap on a tab shows its panel, and the panes do not change.
    quick_tap(&mut h, &tab_name("Layers"));
    assert_eq!(h.state().pad.panels, vec![(Panel::Layers, sheet)]);
    assert_eq!(h.state().pad.dock().panes, panes);
    // The Close button of the sheet closes only the panel that shows.
    tap(&mut h, &close_name("Layers"));
    assert_eq!(dock_tabs(&h), [[Panel::Toolbox]]);
    assert_eq!(h.state().pad.panels, vec![(Panel::Toolbox, sheet)]);
    tap(&mut h, &close_name(TOOLBOX));
    assert!(h.state().pad.docks.world.panes.is_empty());
    assert!(h.state().pad.rects.unwrap().sheet.is_none());
}

#[test]
fn the_tool_column_holds_the_tools_a_divider_and_the_controls_of_the_tool() {
    let mut h = pad(BOARDS[0]);
    let r = h.state().pad.rects.unwrap();
    let column = r.tools;
    assert!(!r.row);
    // The six tools are at the top, from Sculpt to Measure.
    let tools = [SCULPT, TERRAIN, VECTOR, select::TOOL, "Pan", MEASURE];
    let last = control(&h, MEASURE).unwrap();
    for pair in tools.windows(2) {
        let (a, b) = (h.get_by_label(pair[0]), h.get_by_label(pair[1]));
        let (a, b) = (a.rect(), b.rect());
        assert_eq!(a.bottom(), b.top(), "{pair:?}");
    }
    // Below a divider, the controls of the brush: the two sliders and the
    // Brush button.
    let size = control(&h, STRIP_SIZE).unwrap();
    assert_eq!(size.top(), last.bottom() + 13.0);
    let flow = control(&h, STRIP_STRENGTH).unwrap();
    assert_eq!(flow.top(), size.bottom());
    let button = control(&h, "Brush settings").unwrap();
    assert_eq!(button.top(), flow.bottom());
    for rect in [size, flow, button] {
        assert!(column.contains_rect(rect));
    }
    // The Measure tool has its cells below the divider.
    quick_tap(&mut h, MEASURE);
    let column = h.state().pad.rects.unwrap().tools;
    let snap = control(&h, SNAP).unwrap();
    assert_eq!(snap.top(), control(&h, MEASURE).unwrap().bottom() + 13.0);
    for name in [SNAP, "Brush settings"] {
        assert!(column.contains_rect(control(&h, name).unwrap()), "{name}");
    }
    assert!(h.query_by_label(CLEAR_PATH).is_some());
    // The Move tool has no controls, so the column ends after the tools.
    quick_tap(&mut h, "Pan");
    let r = h.state().pad.rects.unwrap();
    assert_eq!(r.tools.height(), 12.0 + 6.0 * 44.0);
    assert_eq!(
        r.tools.bottom(),
        control(&h, MEASURE).unwrap().bottom() + 6.0
    );
    check_controls(&h, "the column of the Move tool");
}

#[test]
fn a_hold_on_a_control_of_the_column_shows_its_name() {
    let mut h = pad(BOARDS[0]);
    quick_tap(&mut h, MEASURE);
    let column = h.state().pad.rects.unwrap().tools;
    // The Snap cell opens the Snap panel after a hold, so the Brush button
    // shows the name.
    let brush = "Brush settings";
    let pos = control(&h, brush).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, pos, None);
    let mut steps = 0;
    while h.state().pad.flyouts.tip_rect.is_none() && steps < 120 {
        h.step();
        steps += 1;
    }
    let tip = h.state().pad.flyouts.tip_rect.expect("a tooltip");
    assert!(tip.left() > column.right());
    assert!(h.query_by_label(brush).is_some());
    h.run_steps(60);
    touch(&mut h, egui::TouchPhase::End, pos, None);
    h.run_steps(3);
    assert_eq!(h.state().pad.flyouts.tip_rect, None);
    // A hold longer than a click does not open the panel.
    assert!(!h.state().pad.is_open(Panel::Brush));
}

#[test]
fn the_readout_is_one_card_with_the_view_button_and_the_scale_bar() {
    for size in BOARDS.into_iter().chain([(393.0, 852.0)]) {
        for view in WORLD_VIEWS {
            let mut h = pad(size);
            let what = format!("{size:?} {view:?}");
            h.state_mut().globe.world_view = view;
            let center = h.state().globe.rect.center();
            h.event(egui::Event::PointerMoved(center));
            h.run_steps(2);
            assert!(h.state().pad.readout_scale.is_some(), "{what}");
            let rects = h.state().pad.rects.unwrap();
            let card = h.state().pad.view_rect.unwrap();
            let button = control(&h, VIEW).unwrap();
            if rects.top_overlay() {
                // A compact screen has no readout card. The View button is
                // in the actions card, and the scale bar is on the canvas.
                assert_eq!(rects.readout, None, "{what}");
                assert!(rects.actions.contains_rect(card), "{what}");
                assert_eq!(button, card, "{what}");
                check_controls(&h, &what);
                continue;
            }
            let band = rects.readout.unwrap();
            assert!(band.contains_rect(card), "{what}");
            assert_eq!(card.left_bottom(), band.left_bottom(), "{what}");
            assert_eq!(card.height(), 52.0, "{what}");
            assert_eq!(button.min, card.min + vec2(4.0, 4.0), "{what}");
            // The scale bar is at the right of the button.
            assert!(card.right() >= button.right() + 60.0, "{what}");
            check_controls(&h, &what);
        }
    }
}

#[test]
fn the_readout_shows_the_place_and_a_scale_bar_with_a_round_distance() {
    for size in BOARDS {
        let mut h = pad(size);
        let what = format!("{size:?}");
        // A pointer over the globe gives the place.
        let center = h.state().globe.rect.center();
        h.event(egui::Event::PointerMoved(center));
        h.run_steps(2);
        let place = readout_line(h.state());
        assert!(place.contains('°') && place != "–", "{what}: {place}");
        let label = h.state().pad.readout_scale.clone().expect("a scale bar");
        let (value, unit) = label.split_once(' ').unwrap();
        assert!(["km", "m"].contains(&unit), "{what}: {label}");
        let value: f64 = value.parse().unwrap();
        let lead = value / 10f64.powf(value.log10().floor());
        assert!(
            [1.0, 2.0, 5.0].iter().any(|r| (lead - r).abs() < 1e-9),
            "{what}: {label}"
        );
        // A closer view has a shorter distance.
        h.state_mut().globe.view.zoom *= 4.0;
        h.run_steps(2);
        let closer = h.state().pad.readout_scale.clone().unwrap();
        assert_ne!(closer, label, "{what}");
        // Miles in the imperial units.
        h.state_mut().doc.project.world.units = Units::Imperial;
        h.run_steps(2);
        let miles = h.state().pad.readout_scale.clone().unwrap();
        assert!(
            miles.ends_with(" mi") || miles.ends_with(" ft"),
            "{what}: {miles}"
        );
        // The readout is at the lower left of the canvas, at the right of
        // the tool column.
        // A compact screen has the scale bar on the canvas, and no readout
        // card.
        let r = h.state().pad.rects.unwrap();
        match r.top_overlay() {
            true => assert_eq!(r.readout, None, "{what}"),
            false => {
                let readout = r.readout.unwrap();
                assert_eq!(readout.left(), r.tools.right() + 16.0, "{what}");
                assert_eq!(readout.bottom(), size.1 - 20.0 - 8.0, "{what}");
            }
        }
    }
}

#[test]
fn the_workspace_switch_has_icons_and_a_hold_names_them() {
    use vale_app::ui::pad::flyout::Place;
    for size in [BOARDS[0], BOARDS[1]] {
        let mut h = pad(size);
        let what = format!("{size:?}");
        for name in ["World", "Atlas"] {
            let button = control(&h, name).unwrap_or_else(|| panic!("{what}: {name}"));
            assert_eq!(button.size(), vec2(44.0, 44.0), "{what}: {name}");
        }
        assert_eq!(toggled(&h, "World"), Some(true), "{what}");
        // A hold shows the name below the button.
        let pos = control(&h, "Atlas").unwrap().center();
        touch(&mut h, egui::TouchPhase::Start, pos, None);
        let mut steps = 0;
        while h.state().pad.flyouts.tip.is_none() && steps < 120 {
            h.step();
            steps += 1;
        }
        let tip = h.state().pad.flyouts.tip.clone().expect("a tooltip");
        assert_eq!((tip.name.as_str(), tip.place), ("Atlas", Place::Below));
        let card = h.state().pad.flyouts.tip_rect.unwrap();
        assert!(
            card.top() > control(&h, "Atlas").unwrap().bottom(),
            "{what}"
        );
        touch(&mut h, egui::TouchPhase::End, pos, None);
        h.run_steps(3);
        assert_eq!(h.state().pad.flyouts.tip, None, "{what}");
        // A tap switches the workspace.
        tap(&mut h, "Atlas");
        assert_eq!(h.state().workspace, Workspace::Atlas, "{what}");
        assert_eq!(toggled(&h, "Atlas"), Some(true), "{what}");
        tap(&mut h, "World");
        assert_eq!(h.state().workspace, Workspace::Globe, "{what}");
    }
}

#[test]
fn a_quick_flick_on_a_header_hides_the_dock() {
    use vale_app::ui::pad::dock_ui::tab_name;
    let mut h = promotion_pad();
    let from = control(&h, &tab_name(TOOLBOX)).unwrap().center();
    // 60 points in 10 frames: 720 points each second.
    touch(&mut h, egui::TouchPhase::Start, from, None);
    h.step();
    for i in 1..=10 {
        let at = from + vec2(6.0 * i as f32, 0.0);
        touch(&mut h, egui::TouchPhase::Move, at, None);
        h.step();
    }
    touch(&mut h, egui::TouchPhase::End, from + vec2(60.0, 0.0), None);
    h.run_steps(3);
    assert!(h.state().pad.docks.world.collapsed);
}

#[test]
fn a_flick_that_moves_and_ends_in_one_frame_hides_the_dock() {
    use vale_app::ui::pad::dock_ui::tab_name;
    let mut h = promotion_pad();
    let from = control(&h, &tab_name(TOOLBOX)).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, from, None);
    h.step();
    // A slow frame: the moves and the end of the flick come together.
    for dx in [20.0, 40.0, 60.0] {
        touch(&mut h, egui::TouchPhase::Move, from + vec2(dx, 2.0), None);
    }
    touch(&mut h, egui::TouchPhase::End, from + vec2(60.0, 2.0), None);
    h.run_steps(3);
    assert!(h.state().pad.docks.world.collapsed);
    // A tap on a tab hides nothing.
    h.state_mut().pad.docks.world.collapsed = false;
    h.run_steps(3);
    let from = control(&h, &tab_name(TOOLBOX)).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, from, None);
    touch(&mut h, egui::TouchPhase::End, from, None);
    h.run_steps(3);
    assert!(!h.state().pad.docks.world.collapsed);
}

/// A layout with a pane of two tabs, with the frames of a ProMotion screen:
/// 120 each second. The harness puts the end of a touch in a frame of its
/// own, so the steps of other tests are too long for a flick.
fn promotion_pad() -> Pad {
    let mut h = Harness::builder()
        .with_size(vec2(BOARDS[0].0, BOARDS[0].1))
        .with_pixels_per_point(1.0)
        .with_step_dt(1.0 / 120.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state());
    h.run_steps(3);
    h.state_mut()
        .pad
        .docks
        .world
        .open_tabs(&[Panel::Layers, Panel::Toolbox]);
    h.run_steps(3);
    h
}

#[test]
fn a_drag_on_the_edge_of_the_dock_takes_the_width_handle_and_a_tap_there_reaches_the_row() {
    use vale_app::ui::pad::dock_ui::DOCK_WIDTH;
    let mut h = docked(BOARDS[0], &[&[Panel::Layers]]);
    let dock = h.state().pad.dock_ui.rect.unwrap();
    let handle = control(&h, DOCK_WIDTH).unwrap();
    // The handle is on the edge, with a part in the dock.
    assert!(handle.left() < dock.left() && handle.right() > dock.left() + 10.0);
    // A drag that starts just inside the dock changes its width.
    let at = pos2(dock.left() + 8.0, handle.center().y);
    drag(&mut h, at, at - vec2(60.0, 0.0), None);
    assert!(h.state().pad.docks.world.width > 380.0);
}

#[test]
fn the_debug_controls_show_the_window_and_the_safe_area() {
    let screen = Rect::from_min_size(Pos2::ZERO, egui::vec2(466.0, 678.0));
    let safe = Rect::from_min_max(Pos2::new(0.0, 54.0), Pos2::new(422.0, 644.0));
    let [window, bands] = vale_app::ui::panels::screen_lines(screen, safe, 3.0);
    assert_eq!(window, "Window: 466 × 678 pt at 3x (1398 × 2034 px)");
    assert_eq!(bands, "Safe area: top 54, left 0, bottom 34, right 44");

    let mut h = pad(BOARDS[0]);
    let insets = egui::epaint::MarginF32 {
        left: 0.0,
        right: 0.0,
        top: 24.0,
        bottom: 20.0,
    };
    h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(insets));
    toolbox(&mut h);
    h.state_mut().globe.debug = true;
    h.run_steps(2);
    let (width, height) = BOARDS[0];
    h.get_by_label(&format!(
        "Window: {width} × {height} pt at 1x ({width} × {height} px)"
    ));
    h.get_by_label("Safe area: top 24, left 0, bottom 20, right 0");
}

/// The inner screen of iPhone Duo in portrait, in landscape, and in Split
/// View, with its safe area: the bands at the top, the right, the bottom,
/// and the left. In Split View, the app has one half of the screen in
/// landscape.
const DUO_INNER: [(&str, (f32, f32), [f32; 4]); 3] = [
    ("portrait", (669.0, 951.0), [0.0, 0.0, 34.0, 0.0]),
    ("landscape", (951.0, 669.0), [0.0, 0.0, 34.0, 0.0]),
    ("split", (475.0, 669.0), [0.0, 0.0, 34.0, 0.0]),
];

/// The inner screen of iPhone Duo in this pose, with the Layers panel open
/// in the globe workspace, or with a map frame selected in the Atlas
/// workspace.
fn duo_inner(size: (f32, f32), [top, right, bottom, left]: [f32; 4], atlas: bool) -> Pad {
    let mut h = empty_pad(size);
    let insets = egui::epaint::MarginF32 {
        left,
        right,
        top,
        bottom,
    };
    h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(insets));
    h.state_mut().add_height();
    h.run_steps(2);
    let state = h.state_mut();
    if atlas {
        state.workspace = Workspace::Atlas;
        vale_app::ui::atlas::add_frame(state).unwrap();
    } else {
        state.pad.open(Panel::Layers);
    }
    h.run_steps(3);
    h
}

#[test]
fn the_inner_screen_of_iphone_duo_has_the_layout_of_its_width() {
    for (pose, size, safe) in DUO_INNER {
        let [top, right, bottom, left] = safe;
        for atlas in [false, true] {
            let what = format!("{pose}, atlas {atlas}");
            let h = duo_inner(size, safe, atlas);
            check_controls(&h, &what);
            let rects = h.state().pad.rects.unwrap();
            let screen = rects.screen;
            let open = if atlas {
                Panel::Properties
            } else {
                Panel::Layers
            };
            assert!(panel(&h, open).is_some(), "{what}: {open:?}");
            if pose == "split" {
                assert_eq!(rects.class, WidthClass::Compact, "{what}");
                // A screen lower than 834 points opens the sheet at half
                // its height. Split View is 475 points wide, so the tools
                // are the rail at the right margin, and the sheet is at its
                // left, on the same bottom band.
                let sheet = rects.sheet.expect(&what);
                assert!(rects.rail && !rects.row, "{what}");
                let rail = rects.tools;
                assert_eq!(sheet.top(), screen.height() / 2.0, "{what}");
                assert_eq!(sheet.bottom(), screen.bottom() - 22.0, "{what}");
                assert!(rects.tools_content().bottom() <= screen.bottom() - bottom + 6.0);
                assert_eq!(rail.bottom(), sheet.bottom(), "{what}");
                assert_eq!(rail.right(), screen.right() - right - 22.0, "{what}");
                assert_eq!(sheet.right(), rail.left() - 8.0, "{what}");
                assert_eq!((rects.footer, rects.bar), (None, None), "{what}");
                assert!(rail.contains_rect(control(&h, "Pan").unwrap()), "{what}");
            } else {
                assert_eq!(rects.class, WidthClass::Medium, "{what}");
                assert!(!rects.row, "{what}");
                // The top row is at the top, the tool column at the left
                // edge, and the dock at the right edge.
                assert!(rects.workspace.top() < 60.0, "{what}");
                assert!(rects.tools.left() < 20.0, "{what}");
                let dock = h.state().pad.dock_ui.rect.expect(&what);
                assert!(dock.right() > screen.right() - 20.0, "{what}");
                // The tool column ends in the safe area, and it scrolls if
                // its contents are higher.
                assert!(rects.tools.bottom() <= screen.bottom() - bottom, "{what}");
                // Each pane ends in the safe area.
                assert!(dock.bottom() <= screen.bottom() - bottom, "{what}");
                for (p, r) in &h.state().pad.panels {
                    assert!(
                        r.bottom() <= screen.bottom() - bottom,
                        "{what}: {p:?} is {r:?}"
                    );
                }
            }
            for c in &h.state().pad.controls {
                let r = c.rect;
                assert!(
                    r.top() >= top
                        && r.bottom() <= screen.bottom() - bottom
                        && r.left() >= left
                        && r.right() <= screen.right() - right,
                    "{what}: {} is {r:?}",
                    c.name
                );
            }
        }
    }
}

#[test]
fn the_inner_screen_of_iphone_duo_in_landscape_has_the_brush_sliders_in_the_column() {
    let mut h = duo_inner((951.0, 669.0), [0.0, 0.0, 34.0, 0.0], false);
    let r = h.state().pad.rects.unwrap();
    assert_eq!(r.brush_card, BrushCard::Bare(93.0));
    assert_eq!(r.tools.height(), r.column_content);
    for name in [STRIP_SIZE, STRIP_STRENGTH] {
        let rect = control(&h, name).unwrap_or_else(|| panic!("{name}"));
        assert!(r.tools.contains_rect(rect), "{name}");
        assert!(rect.height() > rect.width(), "{name}");
    }
    let slider = control(&h, STRIP_SIZE).unwrap();
    let size = h.state().globe.brush.size_points;
    drag(&mut h, slider.center(), slider.center_bottom(), None);
    assert!(h.state().globe.brush.size_points < size);
    check_controls(&h, "inner landscape");
}

#[test]
#[ignore = "gpu"]
fn the_screenshots_of_the_inner_screen_of_iphone_duo_show_both_workspaces() {
    let _gpu = one_gpu_test();
    std::fs::create_dir_all("../../target/app").unwrap();
    for (pose, size, [top, right, bottom, left]) in DUO_INNER {
        for atlas in [false, true] {
            let mut state = state();
            state.globe.set_face_size(64);
            state.add_height();
            if atlas {
                state.workspace = Workspace::Atlas;
                vale_app::ui::atlas::add_frame(&mut state).unwrap();
            } else {
                state.pad.open(Panel::Layers);
            }
            let insets = egui::epaint::MarginF32 {
                left,
                right,
                top,
                bottom,
            };
            let safe = Some(egui::SafeAreaInsets(insets));
            let size64 = (size.0 as f64, size.1 as f64);
            let (image, state) =
                headless::ui_png_safe(state, size64, 1.0, safe, |_| Ok(())).unwrap();
            let workspace = if atlas { "atlas" } else { "globe" };
            let what = format!("{pose}, {workspace}");
            assert_eq!(image.dimensions(), (size.0 as u32, size.1 as u32), "{what}");
            image
                .save(format!(
                    "../../target/app/test-pad-duo-inner-{pose}-{workspace}.png"
                ))
                .unwrap();
            assert!(state.pad.controls.len() >= 7, "{what}");
            for c in &state.pad.controls {
                let r = c.rect;
                assert!(
                    r.top() >= top
                        && r.bottom() <= size.1 - bottom
                        && r.left() >= left
                        && r.right() <= size.0 - right,
                    "{what}: {} is {r:?}",
                    c.name
                );
            }
        }
    }
}

#[test]
fn a_layer_that_does_not_fit_in_the_memory_shows_a_banner_in_the_globe_workspace() {
    let mut h = pad(BOARDS[0]);
    h.run();
    assert_eq!(h.state().pad.banner, None);
    let text = "Not enough memory to paint Height".to_string();
    h.state_mut().memory_note = Some((RasterId(0), text));
    h.run();
    let banner = h.state().pad.banner.expect("a banner");
    let rects = h.state().pad.rects.unwrap();
    assert_eq!(banner.top(), rects.column_top);
    // The Atlas workspace has no brush, so it shows no banner.
    h.state_mut().workspace = Workspace::Atlas;
    h.run();
    assert_eq!(h.state().pad.banner, None);
}

/// A pen stroke through places with a force.
fn pen_way_force(h: &mut Pad, way: &[[f64; 2]], force: f32) {
    let points: Vec<Pos2> = way.iter().map(|p| screen_at(h, p[0], p[1])).collect();
    touch(h, egui::TouchPhase::Start, points[0], Some(force));
    h.step();
    for pair in points.windows(2) {
        let n = (pair[0].distance(pair[1]) / 3.0).ceil().max(1.0) as usize;
        for i in 1..=n {
            let pos = pair[0].lerp(pair[1], i as f32 / n as f32);
            touch(h, egui::TouchPhase::Move, pos, Some(force));
            h.step();
        }
    }
    touch(
        h,
        egui::TouchPhase::End,
        points[points.len() - 1],
        Some(force),
    );
    h.run_steps(3);
}

/// Chooses the Polygon brush in the list of the Vector cell.
fn choose_polygon_brush(h: &mut Pad) {
    use vale_app::ui::pad::POLYGON_BRUSH;
    quick_tap(h, "Pan");
    hold_cell(h, VECTOR);
    assert_eq!(h.state().pad.flyouts.open, Some(Flyout::Vector));
    tap(h, POLYGON_BRUSH);
    assert_eq!(h.state().globe.tool, Tool::PolygonBrush);
    assert!(h.state().globe.sweeping());
}

/// The brush radius in degrees.
fn brush_degrees(h: &Pad) -> f64 {
    let globe = &h.state().globe;
    (f64::from(globe.line.brush_size) / globe.radius()).to_degrees()
}

/// Sets the brush radius to about `degrees`.
fn set_brush_degrees(h: &mut Pad, degrees: f64) {
    let points = degrees.to_radians() * h.state().globe.radius();
    h.state_mut().globe.line.brush_size = points as f32;
    assert!((brush_degrees(h) - degrees).abs() < 1e-6, "{points}");
}

#[test]
fn the_polygon_brush_has_the_mode_cell_and_two_sliders_on_each_board() {
    use vale_app::ui::pad::{POLYGON_BRUSH, POLYGON_BRUSH_SIZE, POLYGON_MODE, RESHAPE};
    for size in BOARDS {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
        h.set_size(egui::vec2(size.0, size.1));
        h.run_steps(2);
        select_layer(&mut h, picks.polygon.layer);
        choose_polygon_brush(&mut h);
        assert_eq!(h.state().pad.vector_face, Some(POLYGON_BRUSH), "{what}");
        for name in [POLYGON_MODE, SMOOTHING, POLYGON_BRUSH_SIZE] {
            assert!(control(&h, name).is_some(), "{what}: no {name}");
        }
        for name in [SNAP, RESHAPE] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        check_controls(&h, &format!("{what}: the Polygon brush"));
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-polygon-brush");
        }
    }
}

#[test]
fn a_stroke_of_the_polygon_brush_is_one_feature_that_undo_removes() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    select_layer(&mut h, picks.polygon.layer);
    choose_polygon_brush(&mut h);
    set_brush_degrees(&mut h, 1.0);
    step_and_save(&mut h, false);
    h.state_mut().save_waiting().unwrap();
    let saved = saves(&h);
    let layer = picks.polygon.layer;

    // A band from west to east, north of the square.
    pen_way(&mut h, &[[-8.0, -5.0], [8.0, -5.0]]);
    for _ in 0..3 {
        step_and_save(&mut h, false);
    }
    assert_eq!(saves(&h), saved + 1);
    let features = line_features(&h, layer);
    assert_eq!(features.len(), 2);
    let band = &features[1].geometry;
    assert!(inside_polygon(band, 0.0, -5.0));
    assert!(inside_polygon(band, 0.0, -5.8));
    assert!(inside_polygon(band, -8.8, -5.0));
    assert!(!inside_polygon(band, 0.0, -6.3));
    assert!(!inside_polygon(band, -9.3, -5.0));

    tap(&mut h, "Undo");
    assert_eq!(line_features(&h, layer).len(), 1);
    tap(&mut h, "Redo");
    assert_eq!(line_features(&h, layer).len(), 2);
}

#[test]
fn a_light_pen_paints_a_narrower_band() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    select_layer(&mut h, picks.polygon.layer);
    choose_polygon_brush(&mut h);
    set_brush_degrees(&mut h, 1.0);
    let layer = picks.polygon.layer;
    // A force of 0.5 is full pressure, and 0.15 is less than a third.
    pen_way_force(&mut h, &[[-8.0, -5.0], [8.0, -5.0]], 0.5);
    pen_way_force(&mut h, &[[-8.0, -1.0], [8.0, -1.0]], 0.15);
    h.run_steps(3);
    let features = line_features(&h, layer);
    assert_eq!(features.len(), 3);
    let (full, light) = (&features[1].geometry, &features[2].geometry);
    assert!(inside_polygon(full, 0.0, -5.6));
    assert!(!inside_polygon(light, 0.0, -1.6));
    assert!(inside_polygon(light, 0.0, -1.0));
}

#[test]
fn add_and_subtract_with_the_polygon_brush_take_one_undo_step_each() {
    use vale_app::globe::combine::PolygonMode;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    select_layer(&mut h, picks.polygon.layer);
    choose_polygon_brush(&mut h);
    set_brush_degrees(&mut h, 1.0);
    h.state_mut().globe.line.polygon_mode = PolygonMode::Add;
    step_and_save(&mut h, false);
    h.state_mut().save_waiting().unwrap();
    let before = geometry_of(&h, picks.polygon);
    let stroke = |h: &mut Pad, way: &[[f64; 2]]| {
        let saved = saves(h);
        pen_way(h, way);
        for _ in 0..3 {
            step_and_save(h, false);
        }
        assert_eq!(saves(h), saved + 1);
        assert_eq!(line_features(h, picks.polygon.layer).len(), 1);
        geometry_of(h, picks.polygon)
    };
    let undo_redo = |h: &mut Pad, before: &vale_store::Geometry, after: &vale_store::Geometry| {
        tap(h, "Undo");
        assert_eq!(&geometry_of(h, picks.polygon), before);
        tap(h, "Redo");
        assert_eq!(&geometry_of(h, picks.polygon), after);
    };

    // Add, from the square out to the east. The band joins the square.
    let added = stroke(&mut h, &[[5.0, -18.0], [16.0, -18.0]]);
    assert!(inside_polygon(&added, 14.0, -18.0));
    assert!(inside_polygon(&added, 16.8, -18.0));
    assert!(!inside_polygon(&added, 14.0, -19.5));
    undo_redo(&mut h, &before, &added);

    // Subtract, a channel through the square.
    h.state_mut().globe.line.polygon_mode = PolygonMode::Subtract;
    let cut = stroke(&mut h, &[[0.0, -28.0], [0.0, -9.0]]);
    let vale_store::Geometry::Polygons(parts) = &cut else {
        panic!("not a polygon");
    };
    assert_eq!(parts.len(), 2);
    assert!(!inside_polygon(&cut, 0.0, -18.0));
    assert!(!inside_polygon(&cut, 0.8, -18.0));
    assert!(inside_polygon(&cut, 1.3, -18.0));
    screenshot::save(&mut h, "pad-polygon-brush-subtract");
    undo_redo(&mut h, &added, &cut);
}

#[test]
fn in_add_the_polygon_brush_paints_a_new_feature_and_then_joins_it() {
    use vale_app::globe::combine::PolygonMode;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    select_layer(&mut h, picks.polygon.layer);
    choose_polygon_brush(&mut h);
    assert_eq!(h.state().globe.line.polygon_mode, PolygonMode::Add);
    set_brush_degrees(&mut h, 1.0);
    let layer = picks.polygon.layer;
    step_and_save(&mut h, false);
    h.state_mut().save_waiting().unwrap();
    let paint = |h: &mut Pad, way: &[[f64; 2]]| {
        pen_way(h, way);
        for _ in 0..3 {
            step_and_save(h, false);
        }
        line_features(h, layer)
    };

    // A stroke that touches no polygon is a new feature.
    let features = paint(&mut h, &[[-8.0, -5.0], [8.0, -5.0]]);
    assert_eq!(features.len(), 2);
    let band = features[1].uuid();
    // A stroke from the band joins it.
    let features = paint(&mut h, &[[0.0, -5.0], [0.0, -1.0]]);
    assert_eq!(features.len(), 2);
    let joined = &features.iter().find(|f| f.uuid() == band).unwrap().geometry;
    assert!(inside_polygon(joined, 0.0, -2.0));
    assert!(inside_polygon(joined, -7.0, -5.0));
    // A stroke inside the square changes nothing.
    let square = geometry_of(&h, picks.polygon);
    let features = paint(&mut h, &[[-3.0, -18.0], [3.0, -18.0]]);
    assert_eq!(features.len(), 2);
    assert_eq!(geometry_of(&h, picks.polygon), square);
    tap(&mut h, "Undo");
    let features = line_features(&h, layer);
    let band_geometry = &features.iter().find(|f| f.uuid() == band).unwrap().geometry;
    assert!(!inside_polygon(band_geometry, 0.0, -2.0));

    // A switch back to the brush chooses Add again.
    h.state_mut().globe.line.polygon_mode = PolygonMode::New;
    choose_polygon_brush(&mut h);
    assert_eq!(h.state().globe.line.polygon_mode, PolygonMode::Add);
}

/// The outer screen of iPhone Duo in portrait and in landscape, with the
/// safe area that the device reports and the region of the outer camera: a
/// circle of 30 points at the top right in portrait and at the top left in
/// landscape. The safe area leaves out the column of the status bar, at
/// the side of the camera.
/// A pose: its name, its size in points, its safe area, and the region of
/// the camera.
type Pose = (&'static str, (f32, f32), [f32; 4], Rect);

const DUO_OUTER: [Pose; 2] = [
    (
        "portrait",
        (466.0, 678.0),
        [0.0, 84.0, 34.0, 0.0],
        Rect::from_min_max(pos2(409.0, 9.0), pos2(439.0, 39.0)),
    ),
    (
        "landscape",
        (678.0, 466.0),
        [0.0, 0.0, 34.0, 84.0],
        Rect::from_min_max(pos2(27.0, 9.0), pos2(57.0, 39.0)),
    ),
];

/// The outer screen of iPhone Duo in this pose, with the Layers panel open
/// in the globe workspace, or with a map frame selected in the Atlas
/// workspace.
fn duo_outer(size: (f32, f32), safe: [f32; 4], camera: Rect, atlas: bool) -> Pad {
    let mut h = duo_inner(size, safe, atlas);
    h.state_mut().pad.camera = Some(camera);
    h.run_steps(3);
    h
}

/// Asserts that each control is in the safe area and out of the camera.
fn check_duo_controls(
    h: &Pad,
    [top, mut right, bottom, mut left]: [f32; 4],
    camera: Option<Rect>,
    what: &str,
) {
    // The side band of the camera is free.
    if camera.is_some() {
        (right, left) = (0.0, 0.0);
    }
    check_controls(h, what);
    let screen = h.state().pad.rects.unwrap().screen;
    for c in &h.state().pad.controls {
        let r = c.rect;
        assert!(
            r.top() >= top
                && r.bottom() <= screen.bottom() - bottom
                && r.left() >= left
                && r.right() <= screen.right() - right,
            "{what}: {} is {r:?}",
            c.name
        );
        assert!(
            !camera.is_some_and(|camera| camera.intersects(r)),
            "{what}: {} is under the camera",
            c.name
        );
    }
}

#[test]
fn the_outer_screen_of_iphone_duo_keeps_the_controls_off_the_camera() {
    use vale_app::ui::pad::geometry::ROW_GAP;
    for (pose, size, safe, camera) in DUO_OUTER {
        for atlas in [false, true] {
            let what = format!("{pose}, atlas {atlas}");
            // The layout of the screen with no side band and no camera.
            let [top, _, bottom, _] = safe;
            let plain = duo_inner(size, [top, 0.0, bottom, 0.0], atlas);
            let before = plain.state().pad.rects.unwrap();
            let h = duo_outer(size, safe, camera, atlas);
            check_duo_controls(&h, safe, Some(camera), &what);
            let rects = h.state().pad.rects.unwrap();
            // The column of the status bar is free.
            assert_eq!((rects.bands.left, rects.bands.right), (0.0, 0.0), "{what}");
            if pose == "portrait" {
                assert_eq!(rects.class, WidthClass::Compact, "{what}");
                // The rail stands at the right margin, in the column of the
                // camera, below it. The card of the actions ends at the left
                // of that column.
                let rail = rects.tools;
                assert!(rects.rail, "{what}");
                assert!(rail.left() < camera.right() && rail.right() > camera.left());
                assert!(rail.top() >= camera.bottom() + ROW_GAP, "{what}");
                assert!(!rail.intersects(camera), "{what}");
                assert_eq!(rects.actions.right(), rail.left() - ROW_GAP, "{what}");
                assert!(rects.actions.right() < camera.left(), "{what}");
                assert_eq!(rects.actions, before.actions, "{what}");
                assert_eq!(rects.workspace, before.workspace, "{what}");
                // The camera does not move the bottom of the rail.
                assert_eq!(rail.bottom(), before.tools.bottom(), "{what}");
                assert_eq!(rail.x_range(), before.tools.x_range(), "{what}");
                // A screen lower than 834 points opens the sheet at half
                // its height. The sheet is at the left of the rail, on the
                // bottom band.
                let sheet = rects.sheet.expect(&what);
                assert_eq!(sheet.top(), size.1 / 2.0, "{what}");
                assert_eq!(sheet.bottom(), size.1 - 22.0, "{what}");
                assert_eq!(
                    rects.tools_content().bottom(),
                    size.1 - bottom + 6.0,
                    "{what}"
                );
                assert_eq!(sheet.right(), rail.left() - 8.0, "{what}");
                assert_eq!(rail.bottom(), sheet.bottom(), "{what}");
            } else {
                assert_eq!(rects.class, WidthClass::Medium, "{what}");
                // The card of the world menu starts at the right of the
                // camera.
                assert_eq!(rects.workspace.left(), camera.right() + ROW_GAP, "{what}");
                assert_eq!(rects.actions, before.actions, "{what}");
            }
            // No other part moves. In portrait, the rail ends below the
            // camera.
            if pose != "portrait" {
                assert_eq!(rects.tools, before.tools, "{what}");
            }
            assert_eq!(rects.dock, before.dock, "{what}");
            assert_eq!(rects.sheet, before.sheet, "{what}");
            assert_eq!(rects.readout, before.readout, "{what}");
        }
    }
}

/// Asserts that no control is under the camera.
fn check_off_camera(h: &Pad, camera: Rect, what: &str) {
    for c in &h.state().pad.controls {
        assert!(
            !camera.intersects(c.rect),
            "{what}: {} is under the camera",
            c.name
        );
    }
}

#[test]
fn the_menus_of_the_top_row_stay_off_the_outer_camera() {
    for (pose, size, safe, camera) in DUO_OUTER {
        for atlas in [false, true] {
            let what = format!("{pose}, atlas {atlas}");
            let mut h = duo_outer(size, safe, camera, atlas);
            if pose == "portrait" {
                tap(&mut h, "Workspace");
            } else {
                tap(&mut h, WORLDS);
            }
            h.run_steps(2);
            assert!(
                h.state().pad.menu || h.state().pad.worlds.is_some(),
                "{what}"
            );
            if let Some(menu) = h.state().pad.menu_rect {
                assert!(!menu.intersects(camera), "{what}: {menu:?}");
            }
            check_off_camera(&h, camera, &what);
            tap(&mut h, PANELS);
            h.run_steps(2);
            check_off_camera(&h, camera, &format!("{what}, panels"));
        }
    }
}

#[test]
fn on_the_outer_screen_of_iphone_duo_the_point_form_fits_with_the_keyboard_up() {
    let (_, size, safe, camera) = DUO_OUTER[0];
    let mut h = duo_outer(size, safe, camera, false);
    h.state_mut().pad.close(Panel::Layers);
    h.run_steps(2);
    let places = vector(&h, "Places");
    h.state_mut().select(Some(LayerRef::Vector(places)));
    h.run_steps(2);
    quick_tap(&mut h, VECTOR);
    assert_eq!(h.state().globe.tool, Tool::Point);
    h.state_mut().globe.snap.on = false;
    open_panel(&mut h, select::ATTRIBUTES);
    h.state_mut().pad.sheet.offset = h.state().pad.rects.unwrap().sheet_travel;
    h.run_steps(2);
    let screen = h.state().pad.rects.unwrap().screen;
    let keyboard = vale_app::ui::new_feature::keyboard_top(screen);
    let fields = h.state().doc.project.layer(places).unwrap().field_names();

    pen_tap_at(&mut h, pos2(screen.center().x, keyboard + 40.0));
    let card = panel(&h, Panel::Attributes).expect("no card");
    tap(&mut h, &fields[0]);
    assert!(!no_keyboard(&h));
    let card = panel(&h, Panel::Attributes).unwrap_or(card);
    assert!(card.bottom() < keyboard, "{card:?}");
    let field = control(&h, &fields[0]).expect("no field");
    assert!(field.bottom() <= keyboard, "{field:?}");
    let pos = last_point(&h, places);
    assert!(pos.y > card.bottom() && pos.y < keyboard, "{pos:?}");
    check_duo_controls(&h, safe, Some(camera), "point card");
}

#[test]
fn on_the_outer_screen_of_iphone_duo_the_inspector_fits_with_the_keyboard_up() {
    for (pose, size, safe, camera) in DUO_OUTER {
        let mut h = duo_outer(size, safe, camera, false);
        h.state_mut().pad.close(Panel::Layers);
        h.run_steps(2);
        let places = vector(&h, "Places");
        h.state_mut().select(Some(LayerRef::Vector(places)));
        h.run_steps(2);
        quick_tap(&mut h, VECTOR);
        h.state_mut().globe.snap.on = false;
        open_panel(&mut h, select::ATTRIBUTES);
        // The point goes above the sheet of the inspector.
        let center = h.state().globe.rect.center();
        let rects = h.state().pad.rects.unwrap();
        let at = (rects.sheet).map_or(center, |s| {
            pos2(center.x, (rects.column_top + s.top()) / 2.0)
        });
        pen_tap_at(&mut h, at);
        // On a compact screen, the point has a card. Add makes the point
        // the selection of the inspector.
        if control(&h, vale_app::ui::pad::point_card::ADD).is_some() {
            tap(&mut h, vale_app::ui::pad::point_card::ADD);
            h.run_steps(2);
            // The sheet of the inspector opens at half the height.
            h.state_mut().pad.sheet.offset = 0.0;
            h.run_steps(2);
        }
        let screen = h.state().pad.rects.unwrap().screen;
        let keyboard = vale_app::ui::new_feature::keyboard_top(screen);
        assert!(
            panel(&h, Panel::Attributes).is_some(),
            "{pose}: no inspector"
        );
        // The lowest field that shows is under the keyboard.
        let fields = h.state().doc.project.layer(places).unwrap().field_names();
        let last = (fields.iter())
            .filter_map(|f| Some((f.clone(), control(&h, f)?)))
            .max_by(|a, b| a.1.bottom().total_cmp(&b.1.bottom()))
            .map(|(f, _)| f)
            .unwrap_or_else(|| {
                let names: Vec<_> = h
                    .state()
                    .pad
                    .controls
                    .iter()
                    .map(|c| c.name.clone())
                    .collect();
                panic!(
                    "{pose}: no field in {names:?}, selection {:?}",
                    h.state().feature_selection.len()
                )
            });
        let field = control(&h, &last).unwrap();
        assert!(
            field.bottom() > keyboard,
            "{pose}: {field:?} above {keyboard}"
        );
        tap(&mut h, &last);
        // The sheet rises to its full height, and then the panel scrolls.
        h.run_steps(3);
        assert!(!no_keyboard(&h), "{pose}");
        let field = control(&h, &last).expect("no field");
        assert!(
            field.bottom() <= keyboard,
            "{pose}: {field:?} below {keyboard}"
        );
        check_duo_controls(&h, safe, Some(camera), pose);
    }
}

fn set_safe_area(h: &mut Pad, [top, right, bottom, left]: [f32; 4]) {
    let insets = egui::epaint::MarginF32 {
        left,
        right,
        top,
        bottom,
    };
    h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(insets));
}

#[test]
fn after_a_fold_or_an_unfold_the_controls_have_their_places() {
    let (_, outer, outer_safe, camera) = DUO_OUTER[0];
    let (_, inner, inner_safe) = DUO_INNER[1];
    for atlas in [false, true] {
        let mut h = duo_outer(outer, outer_safe, camera, atlas);
        let folded = h.state().pad.rects.unwrap();
        // Unfold: the app moves to the inner screen, with no camera region.
        h.state_mut().pad.camera = None;
        set_safe_area(&mut h, inner_safe);
        h.set_size(vec2(inner.0, inner.1));
        h.run_steps(4);
        let what = format!("unfolded, atlas {atlas}");
        check_duo_controls(&h, inner_safe, None, &what);
        let flat = duo_inner(inner, inner_safe, atlas);
        let rects = h.state().pad.rects.unwrap();
        let expected = flat.state().pad.rects.unwrap();
        assert_eq!(rects.workspace, expected.workspace, "{what}");
        assert_eq!(rects.actions, expected.actions, "{what}");
        assert_eq!(rects.tools, expected.tools, "{what}");
        assert_eq!(rects.dock, expected.dock, "{what}");
        assert_eq!(
            h.state().pad.dock_ui.rect,
            flat.state().pad.dock_ui.rect,
            "{what}"
        );
        // Fold: back on the outer screen with the camera.
        h.state_mut().pad.camera = Some(camera);
        set_safe_area(&mut h, outer_safe);
        h.set_size(vec2(outer.0, outer.1));
        h.run_steps(4);
        let what = format!("folded, atlas {atlas}");
        check_duo_controls(&h, outer_safe, Some(camera), &what);
        let rects = h.state().pad.rects.unwrap();
        assert_eq!(rects.workspace, folded.workspace, "{what}");
        assert_eq!(rects.actions, folded.actions, "{what}");
        assert_eq!(rects.tools, folded.tools, "{what}");
        assert_eq!(rects.sheet, folded.sheet, "{what}");
    }
}

#[test]
#[ignore = "gpu"]
fn the_screenshots_of_the_outer_screen_of_iphone_duo_show_both_workspaces() {
    let _gpu = one_gpu_test();
    std::fs::create_dir_all("../../target/app").unwrap();
    for (pose, size, [top, right, bottom, left], camera) in DUO_OUTER {
        for atlas in [false, true] {
            let mut state = state();
            state.globe.set_face_size(64);
            state.add_height();
            state.pad.camera = Some(camera);
            if atlas {
                state.workspace = Workspace::Atlas;
                vale_app::ui::atlas::add_frame(&mut state).unwrap();
            } else {
                state.pad.open(Panel::Layers);
            }
            let insets = egui::epaint::MarginF32 {
                left,
                right,
                top,
                bottom,
            };
            let safe = Some(egui::SafeAreaInsets(insets));
            let size64 = (size.0 as f64, size.1 as f64);
            let (image, state) =
                headless::ui_png_safe(state, size64, 1.0, safe, |_| Ok(())).unwrap();
            let workspace = if atlas { "atlas" } else { "globe" };
            let what = format!("{pose}, {workspace}");
            assert_eq!(image.dimensions(), (size.0 as u32, size.1 as u32), "{what}");
            image
                .save(format!(
                    "../../target/app/test-pad-duo-outer-{pose}-{workspace}.png"
                ))
                .unwrap();
            assert!(state.pad.controls.len() >= 7, "{what}");
            for c in &state.pad.controls {
                let r = c.rect;
                assert!(
                    r.top() >= top
                        && r.bottom() <= size.1 - bottom
                        && r.left() >= 0.0
                        && r.right() <= size.0
                        && !camera.intersects(r),
                    "{what}: {} is {r:?}",
                    c.name
                );
            }
        }
    }
}

/// The folding region of the inner screen of iPhone Duo when the device is
/// partially folded: 28 points at the middle of the hinge, which is
/// horizontal in portrait and vertical in landscape.
fn duo_fold((width, height): (f32, f32)) -> Rect {
    if width < height {
        Rect::from_min_size(pos2(0.0, height / 2.0 - 14.0), vec2(width, 28.0))
    } else {
        Rect::from_min_size(pos2(width / 2.0 - 14.0, 0.0), vec2(28.0, height))
    }
}

/// The inner screen of iPhone Duo in this pose, partially folded. The
/// globe workspace has the brush and the Layers panel and the Brush panel
/// open, and the Atlas workspace has a map frame selected.
fn duo_folded(size: (f32, f32), safe: [f32; 4], atlas: bool) -> Pad {
    let mut h = duo_inner(size, safe, atlas);
    if !atlas {
        h.state_mut().globe.tool = Tool::Brush;
        h.state_mut().pad.open(Panel::Brush);
    }
    h.state_mut().pad.fold = Some(duo_fold(size));
    h.run_steps(3);
    h
}

/// Asserts that no control, pane, or menu crosses the fold.
fn check_off_fold(h: &Pad, fold: Rect, what: &str) {
    let pad = &h.state().pad;
    for c in &pad.controls {
        assert!(
            !fold.intersects(c.rect),
            "{what}: {} is {:?}",
            c.name,
            c.rect
        );
    }
    for (p, r) in &pad.panels {
        assert!(!fold.intersects(*r), "{what}: {p:?} is {r:?}");
    }
    let menus = [
        pad.menu_rect,
        pad.worlds_rect,
        pad.panels_menu_rect,
        pad.add_rect,
        pad.flyouts.rect,
        pad.view_menu_rect,
    ];
    for menu in menus.into_iter().flatten() {
        assert!(!fold.intersects(menu), "{what}: a menu is {menu:?}");
    }
}

#[test]
fn on_a_partially_folded_iphone_duo_no_control_crosses_the_fold() {
    for (pose, size, safe) in &DUO_INNER[..2] {
        let (pose, size, safe) = (*pose, *size, *safe);
        let fold = duo_fold(size);
        for atlas in [false, true] {
            let what = format!("{pose}, atlas {atlas}");
            let mut h = duo_folded(size, safe, atlas);
            check_duo_controls(&h, safe, None, &what);
            check_off_fold(&h, fold, &what);
            let rects = h.state().pad.rects.unwrap();
            assert_eq!(rects.class, WidthClass::Medium, "{what}");
            let dock = h.state().pad.dock_ui.rect.expect(&what);
            let controls = &h.state().pad.controls;
            if pose == "landscape" {
                // The dock is at the right of the fold.
                assert!(dock.left() > fold.right(), "{what}: {dock:?}");
            } else {
                // The top row is above the fold.
                assert!(rects.actions.bottom() < fold.top(), "{what}");
                assert!(rects.workspace.bottom() < fold.top(), "{what}");
                // The tool column crosses the fold and has controls above
                // it and below it.
                if rects.tools.bottom() > fold.bottom() {
                    let column = |c: &&vale_app::ui::pad::widgets::Control| {
                        c.rect.right() <= rects.tools.right() && c.rect.top() >= rects.tools.top()
                    };
                    let column: Vec<_> = controls.iter().filter(column).collect();
                    assert!(
                        column.iter().any(|c| c.rect.bottom() < fold.top()),
                        "{what}"
                    );
                    assert!(
                        column.iter().any(|c| c.rect.top() > fold.bottom()),
                        "{what}"
                    );
                    // The upper part of the card ends at its last control,
                    // and the lower part starts below the fold.
                    use vale_app::ui::pad::geometry::COLUMN_INSET;
                    let last = (column.iter())
                        .map(|c| c.rect.bottom())
                        .filter(|&b| b < fold.top())
                        .fold(0.0, f32::max);
                    let first = (column.iter())
                        .map(|c| c.rect.top())
                        .filter(|&t| t > fold.bottom())
                        .fold(f32::MAX, f32::min);
                    let gap = rects.column_gap.expect(&what);
                    let (upper_end, lower_start) = (gap.min + COLUMN_INSET, gap.max - COLUMN_INSET);
                    assert!(
                        upper_end - last <= COLUMN_INSET + 0.5,
                        "{what}: {last} {upper_end}"
                    );
                    assert!(
                        upper_end < fold.top() && lower_start > fold.bottom(),
                        "{what}"
                    );
                    assert!(first >= lower_start, "{what}");
                }
                // The dock is one card above the fold.
                let dock = h.state().pad.dock_ui.rect.expect(&what);
                assert!(dock.bottom() < fold.top(), "{what}: dock {dock:?}");
                for (p, r) in &h.state().pad.panels {
                    assert!(r.bottom() < fold.top(), "{what}: {p:?} is {r:?}");
                }
            }
            if atlas {
                // The page is in one part of the canvas.
                let page = h.state().atlas.place.expect(&what).rect;
                assert!(!page.intersects(fold), "{what}: page {page:?}");
                if pose == "landscape" {
                    assert!(page.right() < fold.left(), "{what}: page {page:?}");
                } else {
                    assert!(page.bottom() < fold.top(), "{what}: page {page:?}");
                }
            }
            // The Panels menu and the menu of the worlds.
            tap(&mut h, PANELS);
            h.run_steps(2);
            assert!(h.state().pad.panels_menu, "{what}");
            check_off_fold(&h, fold, &format!("{what}, panels"));
            tap(&mut h, PANELS);
            tap(&mut h, WORLDS);
            h.run_steps(2);
            assert!(h.state().pad.worlds.is_some(), "{what}");
            check_off_fold(&h, fold, &format!("{what}, worlds"));
            tap(&mut h, WORLDS);
            if !atlas {
                // The list of the modes of the Terrain cell.
                open_group(&mut h, ModeGroup::Terrain);
                h.run_steps(2);
                assert!(h.state().pad.flyouts.rect.is_some(), "{what}");
                check_off_fold(&h, fold, &format!("{what}, modes"));
            }
        }
    }
}

#[test]
fn when_the_fold_ends_the_layout_is_flat_again() {
    for (pose, size, safe) in &DUO_INNER[..2] {
        let (pose, size, safe) = (*pose, *size, *safe);
        for atlas in [false, true] {
            let what = format!("{pose}, atlas {atlas}");
            let mut flat = duo_folded(size, safe, atlas);
            flat.state_mut().pad.fold = None;
            flat.run_steps(3);
            // A wide dock gets narrower during the fold, and it gets its
            // width back.
            let mut h = duo_folded(size, safe, atlas);
            h.state_mut().pad.dock_mut().width = 560.0;
            h.run_steps(3);
            if pose == "landscape" {
                let dock = h.state().pad.dock_ui.rect.expect(&what);
                assert!(dock.left() > duo_fold(size).right(), "{what}: {dock:?}");
            }
            h.state_mut().pad.fold = None;
            h.state_mut().pad.dock_mut().width = flat.state().pad.dock().width;
            h.run_steps(3);
            let (rects, expected) = (
                h.state().pad.rects.unwrap(),
                flat.state().pad.rects.unwrap(),
            );
            assert_eq!(rects, expected, "{what}");
            assert_eq!(
                h.state().pad.dock_ui.rect,
                flat.state().pad.dock_ui.rect,
                "{what}"
            );
            assert_eq!(h.state().pad.panels, flat.state().pad.panels, "{what}");
        }
    }
}

#[test]
#[ignore = "gpu"]
fn the_screenshots_of_a_partially_folded_iphone_duo_show_both_workspaces() {
    let _gpu = one_gpu_test();
    std::fs::create_dir_all("../../target/app").unwrap();
    for (pose, size, [top, right, bottom, left]) in &DUO_INNER[..2] {
        let (pose, size) = (*pose, *size);
        let fold = duo_fold(size);
        for atlas in [false, true] {
            let mut state = state();
            state.globe.set_face_size(64);
            state.add_height();
            state.pad.fold = Some(fold);
            if atlas {
                state.workspace = Workspace::Atlas;
                vale_app::ui::atlas::add_frame(&mut state).unwrap();
            } else {
                state.globe.tool = Tool::Brush;
                state.pad.open(Panel::Layers);
                state.pad.open(Panel::Brush);
            }
            let insets = egui::epaint::MarginF32 {
                left: *left,
                right: *right,
                top: *top,
                bottom: *bottom,
            };
            let safe = Some(egui::SafeAreaInsets(insets));
            let size64 = (size.0 as f64, size.1 as f64);
            let (image, state) =
                headless::ui_png_safe(state, size64, 1.0, safe, |_| Ok(())).unwrap();
            let workspace = if atlas { "atlas" } else { "globe" };
            let what = format!("{pose}, {workspace}");
            assert_eq!(image.dimensions(), (size.0 as u32, size.1 as u32), "{what}");
            image
                .save(format!(
                    "../../target/app/test-pad-duo-fold-{pose}-{workspace}.png"
                ))
                .unwrap();
            assert!(state.pad.controls.len() >= 7, "{what}");
            for c in &state.pad.controls {
                assert!(
                    !fold.intersects(c.rect),
                    "{what}: {} is {:?}",
                    c.name,
                    c.rect
                );
            }
            for (p, r) in &state.pad.panels {
                assert!(!fold.intersects(*r), "{what}: {p:?} is {r:?}");
            }
        }
    }
}

/// A world with a height layer of 128 texels along a face, with a valley,
/// and a line layer "Streams" with `lines`. The valley rises to the north.
fn valley_pad(lines: &[&[[f64; 2]]]) -> (Pad, vale_store::LayerId, RasterId) {
    use vale_app::ui::RasterSpec;
    let mut h = empty_pad(BOARDS[1]);
    let state = h.state_mut();
    let height = state.add_raster(RasterSpec::height("Height", 128)).unwrap();
    common::paint_valley(state.globe.raster_map_mut(height).unwrap(), 0.0);
    let features: Vec<String> = (lines.iter())
        .map(|line| {
            let coords: Vec<String> = line.iter().map(|[x, y]| format!("[{x},{y}]")).collect();
            format!(
                r#"{{"type":"Feature","properties":{{}},"geometry":{{"type":"LineString","coordinates":[{}]}}}}"#,
                coords.join(",")
            )
        })
        .collect();
    let text = format!(
        r#"{{"type":"FeatureCollection","features":[{}]}}"#,
        features.join(",")
    );
    let imported = vale_import::geojson::read_str("Streams", &text).unwrap();
    let streams = state.doc.add_imported(imported, None)[0];
    h.run_steps(2);
    (h, streams, height)
}

/// Opens the Toolbox panel and the page of "Orient lines downhill".
fn open_orient(h: &mut Pad) {
    use vale_app::ui::orient::ORIENT_DOWNHILL;
    h.state_mut().pad.open(Panel::Toolbox);
    h.run_steps(2);
    tap(h, ORIENT_DOWNHILL);
}

#[test]
fn orient_lines_downhill_runs_from_the_toolbox_in_one_undo_step() {
    use vale_app::ui::orient::ORIENT_DOWNHILL;
    use vale_app::ui::pad::toolbox::RUN;
    use vale_store::Geometry;
    let up: &[[f64; 2]] = &[[0.5, -38.0], [0.5, -20.0], [0.5, -5.0]];
    let down: &[[f64; 2]] = &[[0.3, -5.0], [0.3, -30.0]];
    let also_up: &[[f64; 2]] = &[[0.2, -30.0], [0.2, -10.0]];
    let (mut h, streams, _) = valley_pad(&[up, down, also_up]);
    let dir = tempfile::tempdir().unwrap();
    let state = h.state_mut();
    state.session = Some(Session::open(&dir.path().join("w.gpkg"), &mut state.doc).unwrap());
    state.save_waiting().unwrap();
    let pad = &mut h.state_mut().pad;
    pad.layer = Some(LayerRef::Vector(streams));
    pad.open(Panel::Layers);
    h.run_steps(2);
    // The operation belongs to the toolbox, so the panel of the layer has
    // no row for it.
    assert!(h.query_by_label(ORIENT_DOWNHILL).is_none());
    h.state_mut().pad.close(Panel::Layers);
    h.state_mut().select(Some(LayerRef::Vector(streams)));
    h.state_mut().pad.open(Panel::Toolbox);
    h.run_steps(2);
    check_controls(&h, "the Toolbox panel");
    tap(&mut h, ORIENT_DOWNHILL);
    check_controls(&h, "the page of Orient lines downhill");
    let lines = |h: &Pad| -> Vec<Geometry> {
        let layer = h.state().doc.layer(streams).unwrap();
        layer.features.iter().map(|f| f.geometry.clone()).collect()
    };
    let line = |pts: &[[f64; 2]]| Geometry::Lines(vec![pts.to_vec()]);
    let reversed = |pts: &[[f64; 2]]| Geometry::Lines(vec![pts.iter().rev().copied().collect()]);
    let before = lines(&h);
    assert_eq!(before, [line(up), line(down), line(also_up)]);

    tap(&mut h, RUN);
    assert_eq!(lines(&h), [reversed(up), line(down), reversed(also_up)]);
    assert!(h.query_by_label("Reversed 2 lines.").is_some());
    // One undo puts back each line.
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(lines(&h), before);
    // The back button opens the grid again.
    tap(&mut h, "Back to Toolbox");
    assert!(control(&h, ORIENT_DOWNHILL).is_some());
}

#[test]
fn orient_lines_downhill_changes_only_the_selected_lines() {
    use vale_app::globe::select::FeatureRef;
    use vale_app::ui::orient::features_text;
    use vale_store::Geometry;
    let up: &[[f64; 2]] = &[[0.5, -38.0], [0.5, -5.0]];
    let also_up: &[[f64; 2]] = &[[0.2, -30.0], [0.2, -10.0]];
    let (mut h, streams, _) = valley_pad(&[up, also_up]);
    let state = h.state_mut();
    state.select(Some(LayerRef::Vector(streams)));
    assert_eq!(features_text(state.selected_in(streams)), "All");
    let uuid = state.doc.layer(streams).unwrap().features[1].uuid();
    state.feature_selection = vec![FeatureRef {
        layer: streams,
        uuid,
    }];
    assert_eq!(features_text(state.selected_in(streams)), "1 selected");
    state.run_orient_downhill();
    let lines: Vec<Geometry> = (state.doc.layer(streams).unwrap().features.iter())
        .map(|f| f.geometry.clone())
        .collect();
    let reversed = also_up.iter().rev().copied().collect();
    assert_eq!(
        lines,
        [
            Geometry::Lines(vec![up.to_vec()]),
            Geometry::Lines(vec![reversed])
        ]
    );
}

#[test]
fn orient_lines_downhill_needs_a_line_layer_and_a_height_layer() {
    use vale_app::ui::orient::{NEEDS_HEIGHT, NEEDS_LINES};
    use vale_app::ui::pad::toolbox::RUN;
    let mut h = empty_pad(BOARDS[1]);
    let state = h.state_mut();
    for (id, _) in state.line_layers() {
        assert!(state.remove_layer(id));
    }
    open_orient(&mut h);
    assert!(h.query_by_label(NEEDS_LINES).is_some());
    assert!(control(&h, RUN).is_none());
    assert!(h.query_by_label(RUN).is_some());

    h.state_mut().doc.add_layer(vale_store::GeometryKind::Line);
    h.run_steps(2);
    assert!(h.query_by_label(NEEDS_LINES).is_none());
    assert!(h.query_by_label(NEEDS_HEIGHT).is_some());
    assert!(control(&h, RUN).is_none());

    let (mut h, _, _) = valley_pad(&[&[[0.5, -38.0], [0.5, -5.0]]]);
    open_orient(&mut h);
    assert_eq!(h.state().orient_hint(), None);
    assert!(control(&h, RUN).is_some());
}

#[test]
fn the_toolbox_shows_the_operations_that_do_not_exist_yet_as_faded_tiles() {
    use vale_app::ui::pad::toolbox::{GROUPS, exists};
    let mut h = empty_pad(BOARDS[1]);
    h.state_mut().pad.open(Panel::Toolbox);
    h.run_steps(2);
    let names: Vec<&str> = (GROUPS.iter())
        .flat_map(|(_, ops)| ops.iter().map(|(name, _)| *name))
        .filter(|name| !exists(name))
        .collect();
    assert_eq!(names.len(), 5);
    for name in names {
        assert!(control(&h, name).is_none(), "{name}");
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
}

#[test]
fn the_search_of_the_toolbox_filters_the_tiles() {
    use vale_app::ui::orient::ORIENT_DOWNHILL;
    use vale_app::ui::pad::toolbox::{NO_MATCH, SEARCH};
    let mut h = empty_pad(BOARDS[1]);
    h.state_mut().pad.open(Panel::Toolbox);
    h.run_steps(2);
    assert!(control(&h, SEARCH).is_some());
    assert!(h.query_by_label("Polygonize").is_some());
    h.state_mut().pad.toolbox.search = "orient".into();
    h.run_steps(2);
    assert!(control(&h, ORIENT_DOWNHILL).is_some());
    assert!(h.query_by_label("Polygonize").is_none());
    assert!(h.query_by_label("Clip").is_none());
    h.state_mut().pad.toolbox.search = "xyz".into();
    h.run_steps(2);
    assert!(h.query_by_label(NO_MATCH).is_some());
}

#[test]
fn the_lines_page_of_orient_lines_downhill_picks_the_line_layer() {
    use vale_app::ui::pad::toolbox::{LINES, ToolPage};
    let (mut h, streams, _) = valley_pad(&[&[[0.5, -38.0], [0.5, -5.0]]]);
    let state = h.state_mut();
    let other = state.doc.add_layer(vale_store::GeometryKind::Line);
    assert!(state.doc.rename_layer(other, "Roads"));
    state.select(Some(LayerRef::Vector(streams)));
    open_orient(&mut h);
    assert_eq!(h.state().orient_lines(), Some(streams));
    tap(&mut h, LINES);
    assert_eq!(h.state().pad.toolbox.page, Some(ToolPage::OrientLines));
    check_controls(&h, "the Lines page");
    tap(&mut h, "Roads");
    assert_eq!(h.state().orient_lines(), Some(other));
    tap(&mut h, "Back to Orient lines downhill");
    assert_eq!(h.state().pad.toolbox.page, Some(ToolPage::Orient));
    // A chosen layer that is gone gives the default layer again.
    h.state_mut().select(Some(LayerRef::Vector(streams)));
    assert!(h.state_mut().remove_layer(other));
    h.run_steps(2);
    assert_eq!(h.state().orient_lines(), Some(streams));
}

#[test]
fn the_flow_works_on_a_height_layer_with_its_rivers_off() {
    use vale_style::expr::Property;
    use vale_style::{Color, Rule, StrokeKind, StrokeSymbolizer, Style, Symbolizer};
    let (mut h, streams, height) = valley_pad(&[&[[0.5, -5.0], [0.5, -20.0], [0.5, -38.0]]]);
    let state = h.state_mut();
    assert!(state.set_raster_rivers(height, false));
    assert!(!state.doc.project.raster(height).unwrap().rivers);
    state.doc.entry_mut(streams).unwrap().style.style = Style {
        mask: None,
        rules: vec![Rule::new(
            "River",
            vec![Symbolizer::Stroke(StrokeSymbolizer {
                color: Property::constant(Color::rgb(0, 0, 200)),
                width: Property::expression("clamp(0.5, sqrt(flow('Height')) / 20, 6)", 1.0),
                kind: StrokeKind::taper(),
                apply_mask: true,
            })],
        )],
    };
    let flow = |h: &Pad| h.state().pipeline.rasters().flow_of(streams, 0, "Height");
    for _ in 0..20 {
        h.run_steps(1);
        let _ = flow(&h);
        if flow(&h).is_some() {
            break;
        }
    }
    let radius = h.state().doc.project.world.radius_km;
    let sr = flow(&h).expect("no flow");
    assert!(
        sr > vale_terrain::RIVER_MIN_AREA,
        "{} km²",
        sr * radius * radius
    );
}

#[test]
fn a_line_rule_takes_its_width_from_an_expression() {
    use vale_app::ui::pad::rules::{STROKE_WIDTH, WIDTH_EXPRESSION, WIDTH_FROM_EXPRESSION};
    let mut h = pad(BOARDS[1]);
    let rivers = vector(&h, "Rivers");
    let text = |h: &Pad| {
        rules(h, rivers)[0]
            .stroke_width_expression()
            .map(str::to_owned)
    };
    open_rule(&mut h, "Rivers", "Default");
    assert!(control(&h, WIDTH_EXPRESSION).is_none());
    scroll_to_control(&mut h, WIDTH_FROM_EXPRESSION);
    tap(&mut h, WIDTH_FROM_EXPRESSION);
    // The switch starts with the width of the stepper.
    let width = rules(&h, rivers)[0].stroke().unwrap().width;
    assert_eq!(text(&h), Some(width.to_string()));
    scroll_to_control(&mut h, WIDTH_EXPRESSION);
    check_controls(&h, "the rule page with a width expression");
    screenshot::save(&mut h, "pad-width-expression");
    type_text(&mut h, WIDTH_EXPRESSION, "sqrt(flow('Height')) / 50");
    assert_eq!(text(&h).as_deref(), Some("sqrt(flow('Height')) / 50"));
    // The stepper sets the width where the expression gives no value.
    scrolled_step(&mut h, STROKE_WIDTH, true);
    assert_eq!(text(&h).as_deref(), Some("sqrt(flow('Height')) / 50"));
    scroll_to_control(&mut h, WIDTH_FROM_EXPRESSION);
    tap(&mut h, WIDTH_FROM_EXPRESSION);
    assert_eq!(text(&h), None);
    assert!(control(&h, WIDTH_EXPRESSION).is_none());
}

#[test]
fn a_rule_page_sets_the_flow_line_type_and_its_smallest_width() {
    use vale_app::ui::pad::rules::{FLOW, FLOW_MIN, FLOW_NEEDS_HEIGHT, TAPER};
    use vale_style::StrokeKind;
    for size in [BOARDS[1], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let rivers = vector(&h, "Rivers");
        let kind = |h: &Pad| rules(h, rivers)[0].stroke().unwrap().kind;
        open_rule(&mut h, "Rivers", "Default");
        assert!(control(&h, FLOW_MIN).is_none(), "{what}");
        scroll_to_control(&mut h, FLOW);
        tap(&mut h, FLOW);
        assert_eq!(kind(&h), StrokeKind::flow(), "{what}");
        drag_right(&mut h, FLOW_MIN);
        let StrokeKind::Flow { min } = kind(&h) else {
            panic!("{what}: {:?}", kind(&h));
        };
        assert!(min > StrokeKind::FLOW_MIN && min <= 1.0, "{what}: {min}");
        // The world has a height layer, so no hint shows.
        assert!(h.query_by_label(FLOW_NEEDS_HEIGHT).is_none(), "{what}");
        check_controls(&h, &format!("{what} with a flow"));
        screenshot::save(&mut h, &format!("pad-flow-{}", size.0));
        // Another line type takes the slider away.
        scroll_to_control(&mut h, TAPER);
        tap(&mut h, TAPER);
        assert!(control(&h, FLOW_MIN).is_none(), "{what}");
    }
    // A polygon layer has no Flow.
    let mut h = pad(BOARDS[1]);
    open_rule(&mut h, "Land", "Default");
    assert!(control(&h, FLOW).is_none());
    // With no height layer, a hint shows.
    let mut h = empty_pad(BOARDS[1]);
    open_rule(&mut h, "Rivers", "Default");
    scroll_to_control(&mut h, FLOW);
    tap(&mut h, FLOW);
    assert!(h.query_by_label(FLOW_NEEDS_HEIGHT).is_some());
}

#[test]
fn a_flow_line_picks_its_height_layer() {
    use vale_app::ui::pad::rules::{FLOW, HEIGHT_LAYER, height_layers};
    let mut h = pad(BOARDS[1]);
    let rivers = vector(&h, "Rivers");
    open_rule(&mut h, "Rivers", "Default");
    scroll_to_control(&mut h, FLOW);
    tap(&mut h, FLOW);
    // With one height layer, the row names it, and its page has one row.
    let heights = height_layers(&h.state().doc);
    assert_eq!(heights.len(), 1, "{heights:?}");
    scroll_to_control(&mut h, HEIGHT_LAYER);
    assert!(control(&h, HEIGHT_LAYER).is_some());
    tap(&mut h, HEIGHT_LAYER);
    assert_eq!(h.state().pad.page, Some(Page::FlowHeight(Some(0))));
    assert!(h.query_by_label(&heights[0]).is_some());
    let entry = h.state().doc.entry(rivers).unwrap();
    assert_eq!(entry.style.flow_height, None);
    let mut h = pad(BOARDS[1]);
    h.state_mut().add_height();
    h.run_steps(2);
    let heights = height_layers(&h.state().doc);
    assert_eq!(heights.len(), 2, "{heights:?}");
    open_rule(&mut h, "Rivers", "Default");
    scroll_to_control(&mut h, FLOW);
    tap(&mut h, FLOW);
    scroll_to_control(&mut h, HEIGHT_LAYER);
    check_controls(&h, "the rule page with two height layers");
    tap(&mut h, HEIGHT_LAYER);
    assert_eq!(h.state().pad.page, Some(Page::FlowHeight(Some(0))));
    check_controls(&h, "the height layer page");
    screenshot::save(&mut h, "pad-flow-height");
    tap(&mut h, &heights[1]);
    let entry = h.state().doc.entry(rivers).unwrap();
    assert_eq!(entry.style.flow_height.as_ref(), Some(&heights[1]));
    // Back goes to the page of the rule.
    tap(&mut h, "Back to Default");
    assert_eq!(h.state().pad.page, Some(Page::Rule(0)));
}

/// A ProMotion layout whose chrome moves on springs, as in the app.
fn springy_pad() -> Pad {
    let mut h = promotion_pad();
    h.state_mut().headless = false;
    h.run_steps(120);
    h
}

/// The left edges of the Layers pane in each of `frames` frames.
fn layers_lefts(h: &mut Pad, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|_| {
            h.step();
            panel(h, Panel::Layers).map_or(f32::MAX, |r| r.left())
        })
        .collect()
}

#[test]
fn the_dock_springs_past_its_place_when_it_shows() {
    let mut h = springy_pad();
    let rest = panel(&h, Panel::Layers).unwrap().left();
    h.state_mut().pad.docks.world.collapsed = true;
    h.run_steps(120);
    h.state_mut().pad.docks.world.collapsed = false;
    let lefts = layers_lefts(&mut h, 120);
    assert!(lefts[0] > rest + 50.0, "{lefts:?}");
    let least = lefts.iter().copied().fold(f32::MAX, f32::min);
    assert!(least < rest, "{lefts:?}");
    assert_eq!(lefts.last(), Some(&rest));
}

#[test]
fn with_reduce_motion_the_dock_shows_at_once() {
    let mut h = springy_pad();
    h.state_mut().reduce_motion = true;
    let rest = panel(&h, Panel::Layers).unwrap().left();
    h.state_mut().pad.docks.world.collapsed = true;
    h.run_steps(2);
    h.state_mut().pad.docks.world.collapsed = false;
    assert_eq!(layers_lefts(&mut h, 2)[1], rest);
}

#[test]
fn a_new_pane_grows_from_zero_on_a_spring() {
    let mut h = springy_pad();
    let layers = panel(&h, Panel::Layers).unwrap();
    h.state_mut().pad.docks.world.open_tabs(&[Panel::Brush]);
    h.step();
    h.step();
    let first = panel(&h, Panel::Brush).unwrap();
    h.run_steps(120);
    let rest = panel(&h, Panel::Brush).unwrap();
    assert!(first.height() < rest.height() / 2.0, "{first:?} {rest:?}");
    // The pane above makes room on a spring too, and it rests.
    assert!(panel(&h, Panel::Layers).unwrap().height() <= layers.height());
}

#[test]
fn the_sheet_rises_on_a_spring_when_a_panel_opens() {
    let mut h = phone(false);
    h.state_mut().headless = false;
    h.run_steps(30);
    h.state_mut().pad.docks.world.open_tabs(&[Panel::Layers]);
    h.step();
    h.step();
    let first = panel(&h, Panel::Layers).unwrap();
    h.run_steps(120);
    let rest = panel(&h, Panel::Layers).unwrap();
    assert!(first.top() > rest.top() + 50.0, "{first:?} {rest:?}");
}

#[test]
fn a_pull_of_the_edge_tab_brings_the_dock_out_with_the_finger() {
    use vale_app::ui::pad::dock_ui::SHOW_DOCK;
    let mut h = springy_pad();
    let rest = panel(&h, Panel::Layers).unwrap().left();
    h.state_mut().pad.docks.world.collapsed = true;
    h.run_steps(120);
    let tab = control(&h, SHOW_DOCK).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, tab, None);
    h.step();
    let mut lefts = Vec::new();
    for i in 1..=8 {
        touch(
            &mut h,
            egui::TouchPhase::Move,
            tab - vec2(20.0 * i as f32, 0.0),
            None,
        );
        h.step();
        lefts.push(panel(&h, Panel::Layers).map(|r| r.left()));
    }
    // The dock follows the finger, from the place where the pull started.
    let (a, b) = (lefts[3].unwrap(), lefts[7].unwrap());
    assert!((a - b - 80.0).abs() < 1.0, "{lefts:?}");
    touch(&mut h, egui::TouchPhase::End, tab - vec2(160.0, 0.0), None);
    h.run_steps(120);
    assert!(!h.state().pad.docks.world.collapsed);
    assert_eq!(panel(&h, Panel::Layers).map(|r| r.left()), Some(rest));
}

#[test]
fn the_edge_tab_is_at_the_height_of_the_handle() {
    use vale_app::ui::pad::dock_ui::{DOCK_WIDTH, SHOW_DOCK};
    let mut h = docked(BOARDS[0], &[&[Panel::Snap]]);
    let handle = control(&h, DOCK_WIDTH).unwrap().center();
    // The dock is shorter than its room, so its middle is higher.
    let room = h.state().pad.rects.unwrap().dock;
    assert!(handle.y < room.center().y - 50.0, "{handle:?} {room:?}");
    h.state_mut().pad.docks.world.collapsed = true;
    h.run_steps(3);
    let tab = control(&h, SHOW_DOCK).unwrap().center();
    assert_eq!(tab.y, handle.y);
}

#[test]
fn a_slow_pull_of_a_third_of_the_dock_shows_it() {
    use vale_app::ui::pad::dock_ui::SHOW_DOCK;
    for (reach, shows) in [(60.0, false), (140.0, true)] {
        let mut h = springy_pad();
        h.state_mut().pad.docks.world.collapsed = true;
        h.run_steps(120);
        let tab = control(&h, SHOW_DOCK).unwrap().center();
        touch(&mut h, egui::TouchPhase::Start, tab, None);
        h.step();
        for i in 1..=10 {
            let at = tab - vec2(reach * i as f32 / 10.0, 0.0);
            touch(&mut h, egui::TouchPhase::Move, at, None);
            h.step();
        }
        // The finger stops before it lifts, so the pull has no speed.
        h.run_steps(20);
        touch(&mut h, egui::TouchPhase::End, tab - vec2(reach, 0.0), None);
        h.run_steps(120);
        assert_eq!(!h.state().pad.docks.world.collapsed, shows, "{reach}");
    }
}

#[test]
fn each_slider_of_the_brush_panel_has_a_pin_in_the_order_of_the_strip() {
    use vale_app::strip::{self, Slider};
    use vale_app::ui::pad::{SCULPT_MODES, TERRAIN_MODES, slider_name, strip_name};
    let mut h = pad((1366.0, 1024.0));
    tap(&mut h, "Brush settings");
    let modes = SCULPT_MODES.iter().chain(&TERRAIN_MODES).map(|m| m.2);
    for mode in modes {
        h.state_mut().globe.brush.mode = mode;
        h.run_steps(3);
        let all = strip::sliders(mode, true);
        let mut pins: Vec<(f32, Slider)> = all
            .iter()
            .map(|&s| {
                let name = format!("{} pin", slider_name(s));
                let rect = control(&h, &name).unwrap_or_else(|| panic!("{mode:?}: {name}"));
                (rect.top(), s)
            })
            .collect();
        pins.sort_by(|a, b| a.0.total_cmp(&b.0));
        let order: Vec<Slider> = pins.into_iter().map(|p| p.1).collect();
        assert_eq!(order, all, "{mode:?}");
        // The strip shows the pinned sliders, in the same order.
        let strip = h.state().tools.pins.strip(mode, true);
        let mut shown: Vec<(f32, Slider)> = strip
            .iter()
            .map(|&s| {
                let name = strip_name(mode, s);
                let rect = control(&h, &name).unwrap_or_else(|| panic!("{mode:?}: {name}"));
                (rect.top(), s)
            })
            .collect();
        shown.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(shown.into_iter().map(|p| p.1).collect::<Vec<_>>(), strip);
    }
}

#[test]
fn a_tap_on_the_label_of_a_slider_pins_it_to_the_strip() {
    let mut h = pad((1366.0, 1024.0));
    tap(&mut h, "Brush settings");
    assert!(control(&h, STRIP_SIZE).is_some() && control(&h, STRIP_STRENGTH).is_some());
    assert!(control(&h, "Strip hardness").is_none());
    let hardness = h.state().globe.brush.hardness;
    tap(&mut h, "Brush hardness pin");
    // Hardness replaces Strength, the slider that was pinned last, and the
    // tap does not change the hardness.
    assert!(control(&h, "Strip hardness").is_some());
    assert!(control(&h, STRIP_STRENGTH).is_none());
    assert_eq!(h.state().globe.brush.hardness, hardness);
    // The strip keeps the order of the panel.
    let size = control(&h, STRIP_SIZE).unwrap();
    assert!(size.top() < control(&h, "Strip hardness").unwrap().top());
    // The strip sets the hardness.
    let rect = control(&h, "Strip hardness").unwrap();
    drag(&mut h, rect.center(), rect.center_top(), None);
    assert!(h.state().globe.brush.hardness > hardness);
    // A second tap unpins it.
    tap(&mut h, "Brush hardness pin");
    assert!(control(&h, "Strip hardness").is_none());
    assert!(control(&h, STRIP_SIZE).is_some());
    // Each mode keeps its pins.
    choose_mode(&mut h, "Lower");
    assert!(control(&h, STRIP_SIZE).is_some() && control(&h, STRIP_STRENGTH).is_some());
    choose_mode(&mut h, "Raise");
    assert!(control(&h, STRIP_STRENGTH).is_none());
}

#[test]
fn the_basin_mode_has_the_size_and_the_height_in_the_strip() {
    let mut h = pad(BOARDS[0]);
    h.state_mut().globe.brush.mode = Mode::Basin;
    h.run_steps(3);
    let size = control(&h, STRIP_SIZE).unwrap();
    let height = control(&h, "Strip height").unwrap();
    assert!(size.top() < height.top());
    assert!(control(&h, "Strip density").is_none());
}

#[test]
fn reset_pins_shows_while_the_pins_change_and_gives_the_default_pins() {
    use vale_app::ui::pad::RESET_PINS;
    let mut h = pad((1366.0, 1024.0));
    tap(&mut h, "Brush settings");
    assert!(control(&h, RESET_PINS).is_none());
    tap(&mut h, "Brush hardness pin");
    assert!(control(&h, "Strip hardness").is_some());
    let reset = control(&h, RESET_PINS).unwrap();
    // The button is in the header of the Brush panel.
    assert!(reset.bottom() <= control(&h, "Brush size pin").unwrap().top());
    screenshot::save(&mut h, "reset-pins");
    tap(&mut h, RESET_PINS);
    assert!(control(&h, STRIP_SIZE).is_some() && control(&h, STRIP_STRENGTH).is_some());
    assert!(control(&h, "Strip hardness").is_none());
    assert!(control(&h, RESET_PINS).is_none());
    // The other modes keep their pins.
    tap(&mut h, "Brush flow pin");
    choose_mode(&mut h, "Lower");
    assert!(control(&h, RESET_PINS).is_none());
    choose_mode(&mut h, "Raise");
    assert!(control(&h, RESET_PINS).is_some());
}

/// A pad with a height layer: an island around a cube corner with a lake
/// that holds a small island, an island over the 180 degree meridian, and
/// sea elsewhere.
fn islands_pad() -> (Pad, RasterId) {
    use vale_app::ui::RasterSpec;
    let mut h = empty_pad(BOARDS[1]);
    let state = h.state_mut();
    let height = state.add_raster(RasterSpec::height("Height", 128)).unwrap();
    let map = state.globe.raster_map_mut(height).unwrap();
    paint_world(map, |d| Elevation::default().level(island_meters(d)));
    h.run_steps(2);
    (h, height)
}

/// The center of the island at the cube corner, and of the small island.
const CORNER: [f64; 3] = [0.577_350_269_189_625_8; 3];

fn island_meters(d: [f64; 3]) -> f64 {
    use vale_terrain::math::{angle, lonlat_to_dir};
    match angle(d, CORNER) {
        a if a < 0.12 => 300.0,
        a if a < 0.3 => -200.0,
        a if a < 0.6 => 700.0,
        _ if angle(d, lonlat_to_dir(180.0, 0.0)) < 0.4 => 1500.0,
        _ => -3000.0,
    }
}

fn paint_world(map: &mut vale_terrain::Heightmap, level: impl Fn([f64; 3]) -> u16) {
    let n = map.face_size();
    for face in 0..vale_terrain::FACES {
        for y in 0..n {
            for x in 0..n {
                let l = level(map.texel_dir(face, x, y));
                map.set(face, x, y, l);
            }
        }
    }
}

/// True if a point is inside a polygon in longitude and latitude, by the
/// even-odd rule over its rings.
fn flat_inside(polygon: &[Vec<[f64; 2]>], p: [f64; 2]) -> bool {
    let mut inside = false;
    for ring in polygon {
        for w in ring.windows(2) {
            let (a, b) = (w[0], w[1]);
            if (a[1] > p[1]) != (b[1] > p[1])
                && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
            {
                inside = !inside;
            }
        }
    }
    inside
}

/// The `elev_min` or `value_min` of each feature of the layers that holds
/// the point.
fn bands_at(state: &AppState, layers: &[vale_store::LayerId], p: [f64; 2]) -> Vec<f64> {
    let mut out = Vec::new();
    for id in layers {
        let layer = state.doc.layer(*id).unwrap();
        for f in &layer.features {
            let vale_store::Geometry::Polygons(polygons) = &f.geometry else {
                panic!("a polygon");
            };
            if polygons.iter().any(|poly| flat_inside(poly, p)) {
                let value = (f.attributes.iter())
                    .find_map(|(k, v)| match v {
                        vale_store::Value::Number(n) if k.ends_with("_min") => Some(*n),
                        _ => None,
                    })
                    .unwrap();
                out.push(value);
            }
        }
    }
    out
}

/// The points to test: a grid over the globe, and points around each cube
/// corner and along the face edges near it.
fn test_points() -> Vec<[f64; 2]> {
    use vale_terrain::math::{dir_to_lonlat, normalize};
    let mut out = Vec::new();
    for i in 0..90 {
        for j in 0..60 {
            let lon = -179.3 + i as f64 * 3.97;
            let lat = -88.7 + j as f64 * 2.99;
            out.push([lon, lat]);
        }
    }
    for sx in [-1.0, 1.0] {
        for sy in [-1.0, 1.0] {
            for sz in [-1.0, 1.0] {
                for r in [0.003, 0.01, 0.02, 0.04] {
                    for k in 0..24 {
                        let t = k as f64 / 24.0 * std::f64::consts::TAU + 0.1;
                        let (u, v) = (r * t.cos(), r * t.sin());
                        let d = normalize([sx + u, sy + v, sz - u - v]);
                        let (lon, lat) = dir_to_lonlat(d);
                        out.push([lon, lat]);
                    }
                }
            }
        }
    }
    out
}

/// Opens the Toolbox panel and the page of "Polygonize".
fn open_polygonize(h: &mut Pad) {
    use vale_app::ui::polygonize::POLYGONIZE;
    h.state_mut().pad.open(Panel::Toolbox);
    h.run_steps(2);
    tap(h, POLYGONIZE);
}

#[test]
fn polygonize_splits_a_heightmap_into_topography_and_bathymetry() {
    use vale_app::ui::pad::toolbox::RUN;
    use vale_app::ui::polygonize::{ABOVE, BATHYMETRY, BELOW, INPUT, SMOOTH, SPLIT, TOPOGRAPHY};
    let (mut h, _) = islands_pad();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("w.gpkg");
    let state = h.state_mut();
    state.session = Some(Session::open(&path, &mut state.doc).unwrap());
    state.save_waiting().unwrap();
    open_polygonize(&mut h);
    check_controls(&h, "the page of Polygonize");
    screenshot::save(&mut h, "pad-polygonize");
    for name in [INPUT, SMOOTH, SPLIT, ABOVE, BELOW, RUN] {
        assert!(h.query_by_label(name).is_some(), "{name}");
    }
    let before = h.state().doc.project.layers().len();
    tap(&mut h, RUN);
    screenshot::save(&mut h, "pad-polygonize-run");
    let state = h.state();
    let names: Vec<&str> = (state.doc.project.layers().iter())
        .map(|l| l.name.as_str())
        .collect();
    assert_eq!(names.len(), before + 2);
    assert!(names.contains(&TOPOGRAPHY) && names.contains(&BATHYMETRY));
    let note = h.query_by_label_contains("Made Bathymetry and Topography in");
    assert!(note.is_some());
    // Each polygon of a heightmap has an elev_min attribute, and the style
    // has a rule for each band with the color of the band.
    let topo = (state.doc.project.layers().iter())
        .find(|l| l.name == TOPOGRAPHY)
        .unwrap();
    assert!(topo.fields.iter().any(|f| f.name == "elev_min"));
    let mins: Vec<f64> = (topo.features.iter())
        .map(|f| match f.attributes["elev_min"] {
            vale_store::Value::Number(n) => n,
            _ => panic!("a number"),
        })
        .collect();
    assert!(mins.iter().all(|m| *m >= 0.0));
    let rules = &state.doc.entry(topo.id).unwrap().style.style.rules;
    assert_eq!(rules.len(), topo.features.len());
    // The project file holds both layers as feature tables, so QGIS opens
    // them.
    drop(h);
    let conn = rusqlite::Connection::open(&path).unwrap();
    for name in [TOPOGRAPHY, BATHYMETRY] {
        let (table, kind): (String, String) = conn
            .query_row(
                "SELECT c.table_name, g.geometry_type_name FROM gpkg_contents c
                   JOIN gpkg_geometry_columns g ON g.table_name = c.table_name
                   WHERE c.identifier = ?1 AND c.data_type = 'features'",
                [name],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(kind, "MULTIPOLYGON");
        let blob: Vec<u8> = conn
            .query_row(&format!("SELECT geom FROM \"{table}\" LIMIT 1"), [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(&blob[..2], b"GP");
    }
}

#[test]
fn polygonize_matches_the_bands_with_no_gap_or_overlap() {
    use vale_terrain::math::{angle, dir_to_lonlat, lonlat_to_dir};
    let (mut h, height) = islands_pad();
    let state = h.state_mut();
    state.polygonize.smooth = 0.0;
    let layers = state.polygonize().unwrap();
    let bands = state.globe.bands_mut(height).unwrap().clone();
    let map = state.globe.value_map(height).unwrap();
    let step = std::f64::consts::FRAC_PI_2 / 128.0;
    let band_at = |d: [f64; 3]| {
        let value = bands.value(map.sample(d));
        let stops = bands.stops();
        stops[stops
            .partition_point(|s| s.value <= value)
            .clamp(1, stops.len() - 1)
            - 1]
        .value
    };
    let mut checked = 0;
    for p in test_points() {
        let found = bands_at(state, &layers, p);
        assert_eq!(found.len(), 1, "{p:?} is in {found:?}");
        // Away from a band limit, the polygon has the band of the preview.
        let d = lonlat_to_dir(p[0], p[1]);
        let band = band_at(d);
        let near = (0..8).all(|k| {
            let t = k as f64 / 8.0 * std::f64::consts::TAU;
            let (lon, lat) = (p[0] + 2.5 * step.to_degrees() * t.cos(), p[1]);
            let lat = (lat + 2.5 * step.to_degrees() * t.sin()).clamp(-90.0, 90.0);
            let q = lonlat_to_dir(lon, lat);
            angle(q, d) < 4.0 * step && band_at(q) == band
        });
        if near {
            assert_eq!(found[0], band, "{p:?}");
            checked += 1;
        }
    }
    assert!(checked > 4000, "{checked}");
    // An island in a lake on an island: the small island, the lake, and the
    // island around it each have their own band.
    let at = |d: [f64; 3]| {
        let (lon, lat) = dir_to_lonlat(d);
        bands_at(state, &layers, [lon, lat])
    };
    assert_eq!(at(CORNER), [band_at(CORNER)]);
    let toward = |a: f64| {
        let off = lonlat_to_dir(10.0, 10.0);
        let axis = vale_terrain::math::normalize(vale_terrain::math::cross(CORNER, off));
        let (c, s) = (a.cos(), a.sin());
        let k = vale_terrain::math::cross(axis, CORNER);
        [0, 1, 2].map(|i| CORNER[i] * c + k[i] * s)
    };
    let (small, lake, island) = (at(toward(0.05)), at(toward(0.2)), at(toward(0.45)));
    assert!(small[0] >= 0.0 && lake[0] < 0.0 && island[0] >= 0.0);
    assert_ne!(small, island);
}

#[test]
fn polygonize_runs_on_a_raster_layer_that_is_not_a_heightmap() {
    use vale_app::ui::RasterSpec;
    use vale_app::ui::pad::toolbox::RUN;
    use vale_app::ui::polygonize::SPLIT;
    use vale_terrain::math::{angle, lonlat_to_dir};
    let mut h = empty_pad(BOARDS[1]);
    let state = h.state_mut();
    let spec = RasterSpec {
        name: "Rain".into(),
        unit: "mm".into(),
        min: 0.0,
        max: 4000.0,
        face_size: 64,
    };
    let rain = state.add_raster(spec).unwrap();
    let map = state.globe.raster_map_mut(rain).unwrap();
    let wet = lonlat_to_dir(30.0, 0.0);
    paint_world(map, |d| (65535.0 * (1.0 - angle(d, wet) / 3.2)) as u16);
    h.run_steps(2);
    open_polygonize(&mut h);
    assert!(h.query_by_label(SPLIT).is_none());
    tap(&mut h, RUN);
    let bands = h.state_mut().globe.bands_mut(rain).unwrap().clone();
    let layer = (h.state().doc.project.layers().iter())
        .find(|l| l.name == "Rain polygons")
        .unwrap();
    assert!(layer.fields.iter().any(|f| f.name == "value_min"));
    assert_eq!(layer.features.len(), bands.colors().len());
}

#[test]
fn polygonize_marks_its_layers_out_of_date_and_a_new_run_replaces_them() {
    use vale_app::ui::pad::toolbox::RUN;
    use vale_terrain::math::lonlat_to_dir;
    let (mut h, height) = islands_pad();
    let dir = tempfile::tempdir().unwrap();
    let state = h.state_mut();
    state.session = Some(Session::open(&dir.path().join("w.gpkg"), &mut state.doc).unwrap());
    state.save_waiting().unwrap();
    open_polygonize(&mut h);
    tap(&mut h, RUN);
    let first = h.state().polygonize_outputs();
    assert_eq!(first.len(), 2);
    assert!(h.state_mut().polygonize_stale().is_none());
    let count = h.state().doc.project.layers().len();
    // Paint a new island.
    let map = h.state_mut().globe.raster_map_mut(height).unwrap();
    let (face, x, y) = map.texel_of(lonlat_to_dir(-60.0, -20.0));
    map.set(face, x, y, Elevation::default().level(800.0));
    h.run_steps(2);
    let stale = "Bathymetry and Topography are out of date. This run replaces them.";
    assert!(h.query_by_label(stale).is_some());
    screenshot::save(&mut h, "pad-polygonize-stale");
    tap(&mut h, RUN);
    let second = h.state().polygonize_outputs();
    assert_eq!(second.len(), 2);
    assert!(first.iter().all(|id| h.state().doc.layer(*id).is_none()));
    assert_eq!(h.state().doc.project.layers().len(), count);
    assert!(h.query_by_label(stale).is_none());
    // One undo puts back the layers of the first run.
    h.state_mut().undo();
    h.run_steps(2);
    assert!(first.iter().all(|id| h.state().doc.layer(*id).is_some()));
    assert!(second.iter().all(|id| h.state().doc.layer(*id).is_none()));
}

#[test]
fn an_out_of_date_polygonize_layer_runs_again_from_its_panel() {
    use vale_app::ui::polygonize::{RUN_AGAIN, STALE_LAYER, TOPOGRAPHY};
    use vale_terrain::math::lonlat_to_dir;
    let (mut h, height) = islands_pad();
    h.state_mut().polygonize().unwrap();
    let first = h.state().polygonize_outputs();
    let topo = |h: &Pad| {
        (h.state().doc.project.layers().iter())
            .find(|l| l.name == TOPOGRAPHY)
            .map(|l| l.id)
            .unwrap()
    };
    let old = topo(&h);
    let pad = &mut h.state_mut().pad;
    pad.layer = Some(LayerRef::Vector(old));
    pad.open(Panel::Layers);
    h.run_steps(2);
    assert!(h.query_by_label(STALE_LAYER).is_none());
    let map = h.state_mut().globe.raster_map_mut(height).unwrap();
    let (face, x, y) = map.texel_of(lonlat_to_dir(-60.0, -20.0));
    map.set(face, x, y, Elevation::default().level(800.0));
    h.run_steps(2);
    assert!(h.query_by_label(STALE_LAYER).is_some());
    check_controls(&h, "the panel of an out-of-date layer");
    tap(&mut h, RUN_AGAIN);
    assert!(first.iter().all(|id| h.state().doc.layer(*id).is_none()));
    let new = topo(&h);
    assert_ne!(new, old);
    assert_eq!(h.state().pad.layer, Some(LayerRef::Vector(new)));
    assert!(h.query_by_label(STALE_LAYER).is_none());
}

#[test]
fn polygonize_reads_the_whole_heightmap_of_a_large_layer() {
    use vale_app::globe::DISPLAY_CAP;
    use vale_app::ui::RasterSpec;
    use vale_app::ui::polygonize::TOPOGRAPHY;
    use vale_terrain::math::{dir_to_lonlat, lonlat_to_dir};
    let mut h = empty_pad(BOARDS[1]);
    let state = h.state_mut();
    let n = 2 * DISPLAY_CAP as usize;
    let height = state.add_raster(RasterSpec::height("Height", n)).unwrap();
    // An island of 2 by 2 texels. The reduced copy takes the mean of 2 by 2
    // texels at most, so the island is in a lower band there.
    let map = state.globe.raster_map_mut(height).unwrap();
    map.fill(Elevation::default().level(-3000.0));
    let (face, x, y) = map.texel_of(lonlat_to_dir(10.0, 5.0));
    let (x, y) = (x | 1, y | 1);
    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        map.set(face, x + dx, y + dy, Elevation::default().level(900.0));
    }
    let middle = dir_to_lonlat(map.texel_dir(face, x, y));
    h.run_steps(2);
    let state = h.state_mut();
    state.polygonize.smooth = 0.0;
    let layers = state.polygonize().unwrap();
    let topo = (layers.iter())
        .find(|id| state.doc.layer(**id).unwrap().name == TOPOGRAPHY)
        .unwrap();
    let found = bands_at(state, &[*topo], [middle.0, middle.1]);
    assert_eq!(found, [500.0]);
}

/// A level of value noise with coasts at each scale, from the face and the
/// texel, with no trigonometry, so a large map paints fast.
fn noise_level(face: usize, x: usize, y: usize, n: usize) -> u16 {
    let hash = |a: u64, b: u64, c: u64| {
        let mut h = a.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ b.wrapping_mul(0xc2b2_ae3d_27d4_eb4f);
        h ^= c.wrapping_mul(0x1656_67b1_9e37_79f9);
        h ^= h >> 29;
        h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        ((h >> 40) as f64) / (1u64 << 24) as f64 - 0.5
    };
    let mut s = 0.0;
    let mut cell = n / 4;
    let mut amp = 1.0;
    while cell >= 4 {
        let (gx, gy) = (x / cell, y / cell);
        let (fx, fy) = (
            (x % cell) as f64 / cell as f64,
            (y % cell) as f64 / cell as f64,
        );
        let at = |i: usize, j: usize| {
            hash(
                face as u64 * 7 + cell as u64,
                (gx + i) as u64,
                (gy + j) as u64,
            )
        };
        let top = at(0, 0) * (1.0 - fx) + at(1, 0) * fx;
        let bottom = at(0, 1) * (1.0 - fx) + at(1, 1) * fx;
        s += amp * (top * (1.0 - fy) + bottom * fy);
        cell /= 2;
        amp *= 0.6;
    }
    Elevation::default().level(s * 9000.0)
}

#[test]
#[ignore]
fn manual_polygonize_a_painted_world_of_8192_pixel_faces() {
    use vale_app::ui::RasterSpec;
    let mut h = empty_pad(BOARDS[1]);
    let state = h.state_mut();
    let n = 8192;
    let height = state.add_raster(RasterSpec::height("Height", n)).unwrap();
    let map = state.globe.raster_map_mut(height).unwrap();
    let start = std::time::Instant::now();
    for face in 0..vale_terrain::FACES {
        let levels: Vec<u16> = (0..n * n)
            .map(|i| noise_level(face, i % n, i / n, n))
            .collect();
        map.store_face(face, &levels);
    }
    eprintln!(
        "paint {:?}, heap {} MB",
        start.elapsed(),
        vale_app::log_file::heap_bytes() >> 20
    );
    let peak = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let watch = {
        let (peak, done) = (peak.clone(), done.clone());
        std::thread::spawn(move || {
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                peak.fetch_max(
                    vale_app::log_file::heap_bytes(),
                    std::sync::atomic::Ordering::Relaxed,
                );
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        })
    };
    let status = || std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = |key: &str| {
        status()
            .lines()
            .find(|l| l.starts_with(key))
            .unwrap_or("")
            .to_owned()
    };
    // The painting above leaves its peak, so the peak of the run starts here.
    let _ = std::fs::write("/proc/self/clear_refs", "5");
    eprintln!("before: {} {}", line("VmRSS"), line("VmHWM"));
    let start = std::time::Instant::now();
    let layers = h.state_mut().polygonize().unwrap();
    eprintln!("polygonize {:?}", start.elapsed());
    eprintln!("after: {} {}", line("VmRSS"), line("VmHWM"));
    let start = std::time::Instant::now();
    h.run_steps(2);
    done.store(true, std::sync::atomic::Ordering::Relaxed);
    watch.join().unwrap();
    eprintln!("two frames {:?}", start.elapsed());
    let points: usize = (layers.iter())
        .flat_map(|id| &h.state().doc.layer(*id).unwrap().features)
        .map(|f| match &f.geometry {
            vale_store::Geometry::Polygons(p) => p.iter().flatten().map(Vec::len).sum::<usize>(),
            _ => 0,
        })
        .sum();
    eprintln!(
        "{points} points, peak heap {} MB",
        peak.load(std::sync::atomic::Ordering::Relaxed) >> 20
    );
}

/// Times the draws of the Polygonize output of a painted world: the build
/// of its levels, the draws of the globe at each zoom, and a style change.
/// `VALE_FACE` sets the face size.
#[test]
#[ignore = "manual"]
fn manual_draw_the_polygonize_output_of_a_painted_world() {
    use std::time::Instant;
    use vale_app::ui::RasterSpec;
    use vale_app::ui::budget;
    use vale_app::ui::globe::vector_layer;
    let n: usize = std::env::var("VALE_FACE").map_or(8192, |v| v.parse().unwrap());
    let mut h = empty_pad(BOARDS[1]);
    let state = h.state_mut();
    let height = state.add_raster(RasterSpec::height("Height", n)).unwrap();
    let map = state.globe.raster_map_mut(height).unwrap();
    for face in 0..vale_terrain::FACES {
        let levels: Vec<u16> = (0..n * n)
            .map(|i| noise_level(face, i % n, i / n, n))
            .collect();
        map.store_face(face, &levels);
    }
    state.polygonize.split = false;
    let start = Instant::now();
    let layers = state.polygonize().unwrap();
    eprintln!("polygonize {:?}", start.elapsed());
    let id = layers[0];
    for other in state
        .doc
        .project
        .layers()
        .iter()
        .map(|l| l.id)
        .collect::<Vec<_>>()
    {
        if other != id && state.doc.layer(other).is_some() {
            state.doc.set_visible(other, false);
        }
    }
    let state = h.state_mut();
    let (doc, pipeline) = (&state.doc, &mut state.pipeline);
    let layer = doc.layer(id).unwrap();
    let points: usize = layer
        .features
        .iter()
        .map(|f| vale_app::lod::points(&f.geometry))
        .sum();
    let rings: usize = (layer.features.iter())
        .map(|f| match &f.geometry {
            vale_store::Geometry::Polygons(p) => p.iter().map(Vec::len).sum::<usize>(),
            _ => 0,
        })
        .sum();
    eprintln!(
        "{} features, {rings} rings, {points} points",
        layer.features.len()
    );
    let rect = Rect::from_min_size(Pos2::ZERO, vec2(1194.0, 834.0));
    let ctx = egui::Context::default();
    ctx.set_pixels_per_point(2.0);
    let draw = |pipeline: &mut vale_app::pipeline::Pipeline, doc: &Document, view: &GlobeView| {
        let start = Instant::now();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.ctx().layer_painter(egui::LayerId::background());
            vector_layer(&painter, None, rect, doc, view, id, pipeline);
        });
        let time = start.elapsed();
        out.textures_delta.clear();
        let cost = (out.shapes.iter())
            .map(|s| budget::cost(&s.shape))
            .fold((0, 0), budget::add);
        (time, cost, budget::too_large(&ctx, id))
    };
    let start = Instant::now();
    draw(pipeline, doc, &GlobeView::centered(10.0, 20.0));
    pipeline.poll_lod(true);
    eprintln!("levels {:?}", start.elapsed());
    let mut view = GlobeView::centered(10.0, 20.0);
    for zoom in [1.0, 2.0, 4.0, 8.0, 16.0, 64.0] {
        view.zoom = zoom;
        let first = draw(pipeline, doc, &view);
        let again = draw(pipeline, doc, &view);
        view.rot = view.rot.mul(&vale_app::globe::math::Mat3::axis_angle(
            [0.0, 1.0, 0.0],
            0.002,
        ));
        let turned = draw(pipeline, doc, &view);
        eprintln!(
            "zoom {zoom}: first {:?} {:?} large {}, same {:?}, turned {:?} {:?} large {}",
            first.0, first.1, first.2, again.0, turned.0, turned.1, turned.2
        );
    }
    // The style loses its strokes.
    view.zoom = 1.0;
    draw(pipeline, doc, &view);
    let state = h.state_mut();
    let style = &mut state.doc.entry_mut(id).unwrap().style.style;
    for rule in &mut style.rules {
        rule.symbolizers
            .retain(|s| !matches!(s, vale_style::Symbolizer::Stroke(_)));
    }
    let (doc, pipeline) = (&state.doc, &mut state.pipeline);
    let restyled = draw(pipeline, doc, &view);
    eprintln!(
        "no strokes: {:?} {:?} large {}",
        restyled.0, restyled.1, restyled.2
    );
    // The frames of the app after a style change, with no globe.
    let step = |h: &mut Pad, what: &str| {
        let start = Instant::now();
        h.step();
        eprintln!("{what} {:?}", start.elapsed());
    };
    step(&mut h, "step");
    step(&mut h, "step");
    let style = &mut h.state_mut().doc.entry_mut(id).unwrap().style.style;
    style.rules[0].symbolizers.clear();
    step(&mut h, "restyled step");
    step(&mut h, "step");
    step(&mut h, "step");
}

/// The peak heap of each step with a large Polygonize output: the run, the
/// tiles of the globe, the simplified copies, and the Atlas workspace.
/// `VALE_FACE` sets the face size, and `VALE_SIMPLIFY` the Simplify in
/// texels.
#[test]
#[ignore = "manual"]
fn manual_memory_of_a_large_polygonize_output() {
    use vale_app::ui::RasterSpec;
    let n: usize = std::env::var("VALE_FACE").map_or(8192, |v| v.parse().unwrap());
    let simplify: f64 = std::env::var("VALE_SIMPLIFY").map_or(0.5, |v| v.parse().unwrap());
    let mut h = empty_pad(BOARDS[1]);
    let state = h.state_mut();
    let height = state.add_raster(RasterSpec::height("Height", n)).unwrap();
    let map = state.globe.raster_map_mut(height).unwrap();
    for face in 0..vale_terrain::FACES {
        let levels: Vec<u16> = (0..n * n)
            .map(|i| noise_level(face, i % n, i / n, n))
            .collect();
        map.store_face(face, &levels);
    }
    state.polygonize.split = false;
    state.polygonize.simplify = simplify;
    // The resident memory and its peak since the last reset, in MB.
    let status = |key: &str| -> usize {
        let text = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        let line = text.lines().find(|l| l.starts_with(key)).unwrap_or("");
        let kb: usize = (line.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        kb >> 10
    };
    let step = |what: &str, run: &mut dyn FnMut()| {
        let _ = std::fs::write("/proc/self/clear_refs", "5");
        let base = status("VmRSS");
        let start = std::time::Instant::now();
        run();
        eprintln!(
            "{what}: {:?}, resident {base} MB before, peak {} MB, after {} MB",
            start.elapsed(),
            status("VmHWM"),
            status("VmRSS")
        );
    };
    let mut id = None;
    step("polygonize", &mut || {
        id = h.state_mut().polygonize().unwrap().first().copied()
    });
    let id = id.unwrap();
    let points: usize = (h.state().doc.layer(id).unwrap().features.iter())
        .map(|f| vale_app::lod::points(&f.geometry))
        .sum();
    eprintln!("{points} points");
    step("frames", &mut || h.run_steps(3));
    step("tiles", &mut || {
        let state = h.state_mut();
        state.pipeline.vtiles_mut().begin();
        state.pipeline.show_tiles(&state.doc, id, 2.0);
        state
            .globe
            .set_vector_tiles(state.pipeline.vtiles().shown());
        state
            .globe
            .plan_vector_tiles(state.pipeline.vtiles_mut(), 2.0, true);
    });
    step("simplified copies", &mut || {
        let state = h.state_mut();
        let layer = state.doc.layer(id).unwrap().clone();
        state.pipeline.lod_mut().level(&layer, 1e-3);
        state.pipeline.poll_lod(true);
    });
    step("atlas", &mut || {
        h.state_mut().workspace = Workspace::Atlas;
        h.run_steps(5);
    });
}

/// Times the tiles of the Polygonize output of a painted world: the tiles
/// of the whole globe, of closer views, and of a style change.
/// `VALE_FACE` sets the face size.
#[test]
#[ignore = "manual"]
fn manual_tile_the_polygonize_output_of_a_painted_world() {
    use std::time::Instant;
    use vale_app::ui::RasterSpec;
    let n: usize = std::env::var("VALE_FACE").map_or(8192, |v| v.parse().unwrap());
    let mut h = empty_pad(BOARDS[1]);
    let state = h.state_mut();
    let height = state.add_raster(RasterSpec::height("Height", n)).unwrap();
    let map = state.globe.raster_map_mut(height).unwrap();
    for face in 0..vale_terrain::FACES {
        let levels: Vec<u16> = (0..n * n)
            .map(|i| noise_level(face, i % n, i / n, n))
            .collect();
        map.store_face(face, &levels);
    }
    state.polygonize.split = false;
    let id = state.polygonize().unwrap()[0];
    h.run_steps(2);
    let state = h.state_mut();
    state.globe.view = GlobeView::centered(10.0, 20.0);
    let ppp = 2.0;
    let plan = |state: &mut AppState, what: &str| {
        let start = Instant::now();
        state.pipeline.vtiles_mut().begin();
        let shown = Instant::now();
        assert!(state.pipeline.show_tiles(&state.doc, id, ppp));
        let shown = shown.elapsed();
        state
            .globe
            .set_vector_tiles(state.pipeline.vtiles().shown());
        state
            .globe
            .plan_vector_tiles(state.pipeline.vtiles_mut(), ppp, true);
        let tiles = state.pipeline.vtiles().tiles(id);
        let finest = tiles.iter().map(|k| k.level).max().unwrap_or(0);
        eprintln!(
            "{what}: {:?} ({shown:?} on the UI thread), {} tiles, finest level {finest}",
            start.elapsed(),
            tiles.len()
        );
    };
    plan(state, "globe");
    plan(state, "globe again");
    for zoom in [4.0, 16.0, 64.0, 256.0] {
        state.globe.view.zoom = zoom;
        plan(state, &format!("zoom {zoom}"));
    }
    // An edit moves one point of the ring nearest the middle of the view.
    state.pipeline.vtiles_mut().quiet = std::time::Duration::ZERO;
    let middle = vale_app::globe::math::lonlat_to_dir(10.0, 20.0);
    let layer = state.doc.layer(id).unwrap();
    let (mut best, mut at) = (f64::MAX, (0, 0, 0, 0));
    for (f, feature) in layer.features.iter().enumerate() {
        let vale_store::Geometry::Polygons(polygons) = &feature.geometry else {
            continue;
        };
        for (p, rings) in polygons.iter().enumerate() {
            for (r, ring) in rings.iter().enumerate() {
                for (i, q) in ring.iter().enumerate().step_by(16) {
                    let d = vale_app::globe::math::angle(
                        vale_app::globe::math::lonlat_to_dir(q[0], q[1]),
                        middle,
                    );
                    if d < best {
                        (best, at) = (d, (f, p, r, i));
                    }
                }
            }
        }
    }
    let feature = &layer.features[at.0];
    let uuid = feature.uuid();
    let vale_store::Geometry::Polygons(mut polygons) = feature.geometry.clone() else {
        panic!("a polygon");
    };
    polygons[at.1][at.2][at.3][0] += 0.001;
    let arrived = state.pipeline.vtiles().arrived();
    let start = Instant::now();
    assert!(
        state
            .doc
            .project
            .set_geometry(id, uuid, vale_store::Geometry::Polygons(polygons))
    );
    state.pipeline.forget(id);
    plan(state, "edit");
    eprintln!(
        "edit: {:?}, {} tiles again",
        start.elapsed(),
        state.pipeline.vtiles().arrived() - arrived
    );
    let style = &mut state.doc.entry_mut(id).unwrap().style.style;
    for rule in &mut style.rules {
        rule.symbolizers
            .retain(|s| !matches!(s, vale_style::Symbolizer::Stroke(_)));
    }
    plan(state, "no strokes");
}

#[test]
fn polygonize_shows_its_progress_and_stops_on_cancel() {
    use vale_app::globe::DISPLAY_CAP;
    use vale_app::ui::RasterSpec;
    use vale_app::ui::pad::toolbox::RUN;
    use vale_app::ui::polygonize::{CANCEL, LEVELS, STOPPED};
    let mut h = empty_pad(BOARDS[1]);
    let state = h.state_mut();
    let n = 2 * DISPLAY_CAP as usize;
    let height = state.add_raster(RasterSpec::height("Height", n)).unwrap();
    // The trace goes over each cell of a face, so a plain map takes as long
    // as a painted one.
    let map = state.globe.raster_map_mut(height).unwrap();
    map.fill(Elevation::default().level(-3000.0));
    h.run_steps(2);
    open_polygonize(&mut h);
    assert!(h.query_by_label_contains(LEVELS).is_some());
    let before = h.state().doc.project.layers().len();
    // The run does not wait for the worker outside of the tests.
    h.state_mut().headless = false;
    tap(&mut h, RUN);
    h.state_mut().headless = true;
    assert!(h.state().polygonize.job.is_some());
    assert!(h.state().polygonize_progress().is_some());
    h.run_steps(1);
    assert!(control(&h, RUN).is_none());
    check_controls(&h, "the page of a run of Polygonize");
    screenshot::save(&mut h, "pad-polygonize-progress");
    tap(&mut h, CANCEL);
    h.state_mut().poll_polygonize(true);
    h.run_steps(2);
    assert!(h.state().polygonize.job.is_none());
    assert_eq!(h.state().doc.project.layers().len(), before);
    assert!(h.query_by_label(STOPPED).is_some());
    assert!(control(&h, RUN).is_some());
}

#[test]
fn polygonize_reads_a_layer_that_is_not_active_from_the_project_file() {
    use vale_app::globe::DISPLAY_CAP;
    use vale_app::ui::RasterSpec;
    use vale_app::ui::polygonize::TOPOGRAPHY;
    use vale_terrain::math::{dir_to_lonlat, lonlat_to_dir};
    let mut h = empty_pad(BOARDS[1]);
    let dir = tempfile::tempdir().unwrap();
    let state = h.state_mut();
    state.session = Some(Session::open(&dir.path().join("w.gpkg"), &mut state.doc).unwrap());
    let n = 2 * DISPLAY_CAP as usize;
    let height = state.add_raster(RasterSpec::height("Height", n)).unwrap();
    let map = state.globe.raster_map_mut(height).unwrap();
    map.fill(Elevation::default().level(-3000.0));
    let (face, x, y) = map.texel_of(lonlat_to_dir(10.0, 5.0));
    for dy in 0..8 {
        for dx in 0..8 {
            map.set(face, x + dx, y + dy, Elevation::default().level(900.0));
        }
    }
    let middle = dir_to_lonlat(map.texel_dir(face, x + 4, y + 4));
    h.run_steps(2);
    h.state_mut().save_waiting().unwrap();
    let other = h
        .state_mut()
        .add_raster(RasterSpec::height("Other", 64))
        .unwrap();
    let state = h.state_mut();
    state.select(Some(LayerRef::Raster(other)));
    state.polygonize.raster = Some(height);
    h.run_steps(4);
    assert!(
        h.state().globe.raster_map(height).is_none(),
        "the globe holds the layer"
    );
    let state = h.state_mut();
    let layers = state.polygonize().unwrap();
    let topo = (layers.iter())
        .find(|id| state.doc.layer(**id).unwrap().name == TOPOGRAPHY)
        .unwrap();
    assert_eq!(bands_at(state, &[*topo], [middle.0, middle.1]), [500.0]);
}

#[test]
fn a_layer_too_large_to_show_shows_an_error_and_can_be_deleted() {
    use vale_app::ui::budget::{self, TOO_LARGE, TOO_LARGE_ABOUT};
    let (mut h, _) = islands_pad();
    let outputs = h.state_mut().polygonize().unwrap();
    let topo = outputs[0];
    // The harness paints no globe, so each frame takes the draw of the
    // layer by hand. Nothing fits in the frame.
    budget::set_limit(&h.ctx, (0, 0));
    let steps = |h: &mut Pad, n: usize| {
        for _ in 0..n {
            if h.state().doc.layer(topo).is_some() {
                budget::spend(&h.ctx, topo, (1, 1));
            }
            h.step();
        }
    };
    h.state_mut().pad.open(Panel::Layers);
    steps(&mut h, 3);
    let marks = |h: &Pad| h.query_all_by_label(TOO_LARGE).count();
    assert_eq!(marks(&h), 1);
    h.state_mut().pad.layer = Some(LayerRef::Vector(topo));
    steps(&mut h, 2);
    assert!(h.query_by_label(TOO_LARGE_ABOUT).is_some());
    // The layer goes, and the project keeps the other layers.
    let before = h.state().doc.project.layers().len();
    assert!(h.state_mut().remove_layer(topo));
    steps(&mut h, 3);
    assert_eq!(h.state().doc.project.layers().len(), before - 1);
    assert_eq!(marks(&h), 0);
}

#[test]
fn polygonize_makes_bands_at_an_interval_from_the_levels_page() {
    use vale_app::ui::polygonize::{INTERVAL, LEVELS};
    let (mut h, _) = islands_pad();
    open_polygonize(&mut h);
    tap(&mut h, LEVELS);
    tap(&mut h, INTERVAL);
    h.state_mut().polygonize.levels = vale_app::ui::polygonize::Levels::Interval {
        step: 1000.0,
        base: 0.0,
    };
    h.run_steps(2);
    let count = h.state_mut().polygonize_bands().unwrap().len();
    assert!(h.query_by_label(&format!("{count} bands.")).is_some());
    screenshot::save(&mut h, "polygonize-levels");
    tap(
        &mut h,
        &format!("Back to {}", vale_app::ui::polygonize::POLYGONIZE),
    );
    screenshot::save(&mut h, "polygonize-page");
    let (low, high) = h.state_mut().polygonize_range().unwrap();
    let layers = h.state_mut().polygonize().unwrap();
    let state = h.state();
    let mins: Vec<f64> = (layers.iter())
        .flat_map(|id| &state.doc.layer(*id).unwrap().features)
        .filter_map(|f| match f.attributes.get("elev_min") {
            Some(vale_store::Value::Number(v)) => Some(*v),
            _ => None,
        })
        .collect();
    assert!(!mins.is_empty());
    for v in mins {
        assert!(v == low || (v / 1000.0).fract() == 0.0, "{v} of {high}");
    }
}

#[test]
fn a_larger_simplify_gives_fewer_points() {
    let (mut h, _) = islands_pad();
    let points = |h: &mut Pad, simplify: f64| -> usize {
        h.state_mut().polygonize.simplify = simplify;
        let layers = h.state_mut().polygonize().unwrap();
        (layers.iter())
            .flat_map(|id| &h.state().doc.layer(*id).unwrap().features)
            .map(|f| vale_app::lod::points(&f.geometry))
            .sum()
    };
    let fine = points(&mut h, 0.5);
    let coarse = points(&mut h, 4.0);
    assert!(coarse * 2 < fine, "{coarse} and {fine}");
}

#[test]
fn a_swipe_opens_a_row_in_a_pane_above_another_pane() {
    for below in [Panel::Attributes, Panel::Toolbox, Panel::Brush] {
        let mut h = docked(BOARDS[0], &[&[Panel::Layers], &[below]]);
        swipe(&mut h, "Rivers", -120.0);
        let rivers = vector(&h, "Rivers");
        let open = layer_list(&h).open;
        assert_eq!(
            open.map(|o| (o.row, o.moving)),
            Some((rivers, false)),
            "{below:?}"
        );
        assert!(control(&h, "Delete Rivers").is_some(), "{below:?}");
        // A swipe to the right selects a row.
        swipe(&mut h, "Land", 80.0);
        let land = vector(&h, "Land");
        assert!(layer_list(&h).is_picked(land), "{below:?}");
    }
}

/// Opens the collection popover of the Layers panel.
fn open_collection_menu(h: &mut Pad) {
    use vale_app::ui::pad::collection::COLLECTION_MENU;
    if !h.state().pad.collections_menu {
        tap(h, COLLECTION_MENU);
    }
    assert!(h.state().pad.collections_rect.is_some());
}

/// Closes the collection popover with its button.
fn close_collection_menu(h: &mut Pad) {
    use vale_app::ui::pad::collection::COLLECTION_MENU;
    if h.state().pad.collections_menu {
        tap(h, COLLECTION_MENU);
    }
    assert!(!h.state().pad.collections_menu);
}

/// Makes a collection with "New collection…" and gives it a name.
fn new_collection(h: &mut Pad, name: &str) {
    use vale_app::ui::pad::collection::{COLLECTION_NAME, NEW_COLLECTION};
    open_collection_menu(h);
    tap(h, NEW_COLLECTION);
    assert!(control(h, COLLECTION_NAME).is_some());
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.event(egui::Event::Text(name.to_owned()));
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert!(control(h, COLLECTION_NAME).is_none());
}

/// A swipe to the left on the row of a collection in the popover.
fn swipe_collection(h: &mut Pad, name: &str) {
    let row = collection_row(name);
    let rect = control(h, &row).unwrap_or_else(|| panic!("no control `{row}`"));
    let from = rect.center();
    drag(h, from, from - vec2(120.0, 0.0), None);
}

/// Checks a collection, or clears its check, with the popover.
fn toggle_collection(h: &mut Pad, name: &str) {
    open_collection_menu(h);
    tap(h, &collection_row(name));
}

/// The names of the cards of the Layers panel, from the top.
fn card_order(h: &Pad) -> Vec<String> {
    use vale_app::ui::pad::collection::chevron_name;
    let project = &h.state().doc.project;
    let mut cards: Vec<(f32, String)> = (project.collections().iter())
        .filter_map(|c| {
            let collapsed = project.is_collapsed(c.id);
            let rect = control(h, &chevron_name(&c.name, collapsed))?;
            Some((rect.top(), c.name.clone()))
        })
        .collect();
    cards.sort_by(|a, b| a.0.total_cmp(&b.0));
    cards.into_iter().map(|c| c.1).collect()
}

/// The layers of a collection, from the bottom.
fn members_of(h: &Pad, name: &str) -> Vec<String> {
    let project = &h.state().doc.project;
    let c = project
        .collections()
        .iter()
        .find(|c| c.name == name)
        .unwrap();
    (c.layers.iter())
        .map(|id| project.layer(*id).unwrap().name.clone())
        .collect()
}

fn raster_id(h: &Pad) -> RasterId {
    h.state().doc.project.rasters()[0].id
}

fn collection_id(h: &Pad, name: &str) -> vale_store::CollectionId {
    let project = &h.state().doc.project;
    project
        .collections()
        .iter()
        .find(|c| c.name == name)
        .unwrap()
        .id
}

/// Three checked collections, from the bottom: World with each layer,
/// Travel with Rivers and Places, and Water with Height and Rivers.
fn three_cards(h: &mut Pad) {
    open_layers(h);
    new_collection(h, "Travel");
    new_collection(h, "Water");
    close_collection_menu(h);
    let (travel, water) = (collection_id(h, "Travel"), collection_id(h, "Water"));
    let height = h.state().doc.project.raster_layer(raster_id(h)).unwrap().id;
    let [rivers, places] = ["Rivers", "Places"].map(|n| vector(h, n));
    let state = h.state_mut();
    for (c, layer) in [
        (travel, rivers),
        (travel, places),
        (water, height),
        (water, rivers),
    ] {
        assert!(state.set_in_collection(c, layer, true));
    }
    h.run_steps(2);
    assert_eq!(members_of(h, "Travel"), ["Rivers", "Places"]);
    assert_eq!(members_of(h, "Water"), ["Height", "Rivers"]);
}

#[test]
fn the_cards_of_the_checked_collections_are_in_the_stacking_order() {
    use vale_app::ui::pad::collection::{chevron_name, dim_row, header_name, layer_row};
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = pad(size);
        three_cards(&mut h);
        check_controls(&h, &format!("{what} with three cards"));
        assert_eq!(card_order(&h), ["Water", "Travel", "World"], "{what}");
        for name in ["Water", "Travel", "World"] {
            for control_name in [chevron_name(name, false), header_name(name)] {
                let rect = control(&h, &control_name).unwrap();
                assert!(rect.width() >= 44.0 && rect.height() >= 44.0, "{what}");
            }
        }
        // On a short screen, the rows of World are below the panel.
        if size != BOARDS[0] {
            continue;
        }
        // The rows of a card are from the top.
        let top = |h: &Pad, name: &str| control(h, name).unwrap().top();
        assert!(top(&h, &layer_row("Rivers")) < top(&h, &layer_row("Height")));
        assert!(top(&h, &layer_row("Places")) < top(&h, &layer_row("Land")));

        // A layer that a higher card draws has a dim row with no controls.
        for (layer, card) in [
            ("Rivers", "Travel"),
            ("Rivers", "World"),
            ("Height", "World"),
        ] {
            let row = control(&h, &dim_row(layer, card)).unwrap();
            let inside = h.state().pad.controls.iter();
            let others = inside.filter(|c| c.rect.intersects(row.shrink(1.0)));
            assert_eq!(others.count(), 1, "{what}: {layer} in {card}");
        }
        for name in ["Open Rivers", "Hide Rivers", "Open Height", "Open Places"] {
            let count = h.state().pad.controls.iter().filter(|c| c.name == name);
            assert_eq!(count.count(), 1, "{what}: {name}");
        }
        // A tap on a dim row does not select the layer.
        h.state_mut().select(None);
        tap(&mut h, &dim_row("Rivers", "World"));
        assert_eq!(h.state().selected_layer, None, "{what}");

        // With Water below Travel, Travel draws Rivers.
        let water = collection_id(&h, "Water");
        h.state_mut().move_globe_collection(water, 0);
        h.run_steps(2);
        assert!(
            control(&h, &dim_row("Rivers", "Travel")).is_none(),
            "{what}"
        );
        assert!(control(&h, &dim_row("Rivers", "Water")).is_some(), "{what}");
    }
}

#[test]
fn a_collection_has_no_card_and_its_rows_are_indented() {
    use vale_app::ui::pad::collection::{ROW_INDENT, chevron_name, header_name, layer_row};
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = pad(size);
        three_cards(&mut h);
        h.state_mut().select(None);
        h.run_steps(2);
        let chevron = |h: &Pad, name: &str| control(h, &chevron_name(name, false)).unwrap();
        // A fill that starts near the left edge of the list or to its right
        // is the fill of a card or of a band. The panel starts further to
        // the left.
        let fills = |h: &Pad, rect: Rect, left: f32| {
            (h.output().shapes.iter())
                .filter(|c| match &c.shape {
                    egui::Shape::Rect(r) => {
                        r.fill.a() > 0 && r.rect.left() >= left - 6.0 && r.rect.intersects(rect)
                    }
                    _ => false,
                })
                .count()
        };
        let water = chevron(&h, "Water");
        let left = water.left();
        for name in ["Water", "Travel"] {
            let head = control(&h, &header_name(name))
                .unwrap()
                .union(chevron(&h, name));
            assert_eq!(fills(&h, head, left), 0, "{what}: header of {name}");
        }
        let rivers = control(&h, &layer_row("Rivers")).unwrap();
        assert_eq!(fills(&h, rivers.shrink(2.0), left), 0, "{what}: Rivers");
        // The icon of a layer row is below the name of the header row.
        assert!(
            (rivers.left() - left - ROW_INDENT).abs() < 8.5,
            "{what}: {rivers:?} {left}"
        );
        // No space divides the last row of Water from the header of
        // Travel.
        let travel = chevron(&h, "Travel");
        let pitch = travel.center().y - water.center().y;
        assert_eq!(pitch, 3.0 * PANEL_ROW, "{what}");
        // The highlight of a selected row reaches both edges of the list.
        let right = control(&h, &header_name("Water")).unwrap().right();
        tap(&mut h, &layer_row("Rivers"));
        let rivers = control(&h, &layer_row("Rivers")).unwrap();
        let highlight = (h.output().shapes.iter()).find_map(|c| match &c.shape {
            egui::Shape::Rect(r) if r.fill.a() > 0 && r.rect.contains(rivers.center()) => {
                (r.rect.left() >= left - 6.0).then_some(r.rect)
            }
            _ => None,
        });
        let highlight = highlight.unwrap_or_else(|| panic!("{what}"));
        assert!(
            (highlight.left() - left).abs() < 1.0,
            "{what}: {highlight:?}"
        );
        assert!(highlight.right() >= right - 1.0, "{what}: {highlight:?}");
    }
}

#[test]
fn a_collapsed_card_shows_its_header_and_the_count_of_its_layers() {
    use vale_app::ui::pad::collection::{chevron_name, dim_row, layer_row};
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    three_cards(&mut h);
    step_and_save(&mut h, false);
    let steps = h.state().session.as_ref().unwrap().can_undo();
    tap(&mut h, &chevron_name("World", false));
    assert!(control(&h, &chevron_name("World", true)).is_some());
    assert!(control(&h, &layer_row("Land")).is_none());
    assert!(control(&h, &dim_row("Height", "World")).is_none());
    // The header row has no count of layers.
    assert!(h.query_by_label("4").is_none());
    let project = &h.state().doc.project;
    assert!(project.is_collapsed(project.world_collection()));
    // A tap on the header row opens the card again, and a second tap
    // collapses it.
    tap(&mut h, &vale_app::ui::pad::collection::header_name("World"));
    assert!(control(&h, &layer_row("Land")).is_some());
    tap(&mut h, &chevron_name("World", false));
    check_controls(&h, "a collapsed card");
    assert_eq!(h.state().session.as_ref().unwrap().can_undo(), steps);
    step_and_save(&mut h, false);
    drop(h);

    let mut doc = Document::sample();
    let session = Session::open(&dir.path().join("w.gpkg"), &mut doc).unwrap();
    let project = &doc.project;
    assert!(project.is_collapsed(project.world_collection()));
    drop(session);
}

/// Holds a row or a grip and drags it to `to`, in small steps.
fn hold_and_drag(h: &mut Pad, name: &str, to: Pos2) {
    let from = hold(h, name);
    for i in 1..=8 {
        touch(
            h,
            egui::TouchPhase::Move,
            from.lerp(to, i as f32 / 8.0),
            None,
        );
        h.step();
    }
    touch(h, egui::TouchPhase::End, to, None);
    h.run_steps(3);
}

#[test]
fn a_drag_in_a_card_changes_the_order_of_its_collection_in_one_step() {
    use vale_app::ui::pad::collection::layer_row;
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    three_cards(&mut h);
    let world = ["Height", "Land", "Rivers", "Places"];
    assert_eq!(members_of(&h, "World"), world);
    step_and_save(&mut h, false);
    // Places goes from the top of Travel to its bottom.
    let rivers = control(&h, "Layer Rivers in Travel").unwrap().center();
    hold_and_drag(&mut h, &layer_row("Places"), rivers + vec2(0.0, 6.0));
    assert_eq!(members_of(&h, "Travel"), ["Places", "Rivers"]);
    assert_eq!(members_of(&h, "World"), world);
    assert_eq!(members_of(&h, "Water"), ["Height", "Rivers"]);
    step_and_save(&mut h, false);
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(members_of(&h, "Travel"), ["Rivers", "Places"]);
    h.state_mut().redo();
    h.run_steps(2);
    assert_eq!(members_of(&h, "Travel"), ["Places", "Rivers"]);
}

#[test]
fn a_drop_outside_its_own_card_springs_back() {
    use vale_app::ui::pad::collection::{chevron_name, layer_row};
    let mut h = pad(BOARDS[0]);
    three_cards(&mut h);
    let before: Vec<Vec<String>> = ["World", "Travel", "Water"]
        .map(|c| members_of(&h, c))
        .into();
    let order = layer_names(&h);
    let land = control(&h, &layer_row("Land")).unwrap();
    // Land drops on the card of Water.
    let water = control(&h, &chevron_name("Water", false)).unwrap();
    hold_and_drag(&mut h, &layer_row("Land"), water.center() + vec2(0.0, 50.0));
    let after: Vec<Vec<String>> = ["World", "Travel", "Water"]
        .map(|c| members_of(&h, c))
        .into();
    assert_eq!(after, before);
    assert_eq!(layer_names(&h), order);
    assert_eq!(layer_list(&h).lift, None);
    h.run_steps(30);
    assert_eq!(control(&h, &layer_row("Land")).unwrap(), land);
}

/// Holds the header row of a card until the card lifts, and drags it to
/// `to`.
fn hold_card(h: &mut Pad, name: &str, to: Pos2) {
    use vale_app::ui::pad::collection::header_name;
    let from = control(h, &header_name(name)).unwrap().center();
    touch(h, egui::TouchPhase::Start, from, None);
    for _ in 0..200 {
        h.step();
        if h.state().pad.cards.lift.is_some() {
            break;
        }
    }
    assert!(h.state().pad.cards.lift.is_some(), "{name} did not lift");
    for i in 1..=8 {
        touch(
            h,
            egui::TouchPhase::Move,
            from.lerp(to, i as f32 / 8.0),
            None,
        );
        h.step();
    }
    touch(h, egui::TouchPhase::End, to, None);
    h.run_steps(3);
}

#[test]
fn a_lifted_card_stays_under_the_finger_while_the_cards_close() {
    use vale_app::ui::pad::collection::{chevron_name, header_name};
    let size = BOARDS[0];
    let mut h = Harness::builder()
        .with_size(vec2(size.0, size.1))
        .with_pixels_per_point(1.0)
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state());
    h.run_steps(3);
    h.state_mut().add_height();
    h.run_steps(2);
    three_cards(&mut h);
    // The springs move, as on a device.
    h.state_mut().headless = false;
    h.run_steps(5);
    let header = control(&h, &header_name("World")).unwrap();
    let start = control(&h, &chevron_name("World", false)).unwrap().top();
    let finger = header.center();
    touch(&mut h, egui::TouchPhase::Start, finger, None);
    for _ in 0..60 {
        h.step();
        if h.state().pad.cards.lift.is_some() {
            break;
        }
    }
    assert!(h.state().pad.cards.lift.is_some());
    // Each frame of the close keeps the header where it was, until the
    // cards are a list of header rows.
    let mut closing = 0;
    for _ in 0..60 {
        h.step();
        if h.state().pad.cards.stack.lift.is_some() {
            screenshot::save(&mut h, "pad-collection-restack-first");
            break;
        }
        screenshot::save(&mut h, "pad-collection-closing-last");
        let top = control(&h, &chevron_name("World", false)).unwrap().top();
        assert!(
            (top - start).abs() < 1.0,
            "frame {closing}: {top} and {start}"
        );
        closing += 1;
    }
    assert!(closing > 2, "the cards closed in {closing} frames");
    assert!(h.state().pad.cards.stack.lift.is_some());
    touch(&mut h, egui::TouchPhase::End, finger, None);
    h.run_steps(60);
}

#[test]
fn a_drag_of_a_card_restacks_the_collections_in_one_step() {
    use vale_app::ui::pad::collection::{chevron_name, header_name};
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        three_cards(&mut h);
        // Collapsed cards fit on each screen.
        for name in ["Water", "Travel", "World"] {
            tap(&mut h, &chevron_name(name, false));
        }
        step_and_save(&mut h, false);
        let stack = |h: &Pad| h.state().doc.project.globe_collections().to_vec();
        let ids = ["World", "Travel", "Water"].map(|n| collection_id(&h, n));
        assert_eq!(stack(&h), ids, "{what}");
        // A hold on the header of World, and a drag to the top of the
        // panel.
        let top = control(&h, &chevron_name("Water", true)).unwrap();
        hold_card(
            &mut h,
            "World",
            pos2(top.center().x + 80.0, top.top() + 4.0),
        );
        assert_eq!(h.state().pad.cards.lift, None, "{what}");
        assert_eq!(card_order(&h), ["World", "Water", "Travel"], "{what}");
        assert_eq!(stack(&h), [ids[1], ids[2], ids[0]], "{what}");
        step_and_save(&mut h, false);
        h.state_mut().undo();
        h.run_steps(2);
        assert_eq!(stack(&h), ids, "{what}");

        // A drop next to the card itself changes nothing.
        let travel = control(&h, &header_name("Travel")).unwrap().center();
        hold_card(&mut h, "Travel", travel + vec2(0.0, 10.0));
        assert_eq!(stack(&h), ids, "{what}");
    }
}

#[test]
fn the_collection_popover_checks_and_clears_collections() {
    use vale_app::ui::pad::collection::{COLLECTIONS_SIDE, MAPS_SIDE};
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = pad(size);
        open_layers(&mut h);
        new_collection(&mut h, "Travel");
        new_collection(&mut h, "Water");
        check_controls(&h, &format!("{what} with the collection popover"));
        let menu = h.state().pad.collections_rect.unwrap();
        for name in ["World", "Travel", "Water"].map(collection_row) {
            let row = control(&h, &name).unwrap_or_else(|| panic!("{what}: {name}"));
            assert!(row.height() >= 44.0 && menu.contains_rect(row), "{what}");
        }
        assert!(!disabled(&h, COLLECTIONS_SIDE), "{what}");
        assert!(!disabled(&h, MAPS_SIDE), "{what}");
        // A new collection is checked on top of the stack.
        let ids = ["World", "Travel", "Water"].map(|n| collection_id(&h, n));
        let stack = |h: &Pad| h.state().doc.project.globe_collections().to_vec();
        assert_eq!(stack(&h), ids, "{what}");
        // The popover lists the checked collections from the top.
        let top = |h: &Pad, name: &str| control(h, &collection_row(name)).unwrap().top();
        assert!(top(&h, "Water") < top(&h, "Travel"), "{what}");
        assert!(top(&h, "Travel") < top(&h, "World"), "{what}");

        toggle_collection(&mut h, "Travel");
        assert!(h.state().pad.collections_menu, "{what}");
        assert_eq!(stack(&h), [ids[0], ids[2]], "{what}");
        toggle_collection(&mut h, "Travel");
        assert_eq!(stack(&h), [ids[0], ids[2], ids[1]], "{what}");
        close_collection_menu(&mut h);
        assert_eq!(card_order(&h), ["Travel", "Water", "World"], "{what}");
    }
}

#[test]
fn the_collections_page_keeps_each_layer_in_a_collection() {
    use vale_app::ui::pad::collection::{COLLECTIONS, switch_name};
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        open_panel(&mut h, "Layers");
        let rivers = vector(&h, "Rivers");
        let world = h.state().doc.project.world_collection();
        let names = |h: &Pad| -> Vec<String> {
            let project = &h.state().doc.project;
            let of = project.collections_of(rivers);
            of.iter().map(|c| c.name.clone()).collect()
        };
        // A layer that is only in World cannot leave World.
        tap(&mut h, "Open Rivers");
        tap(&mut h, COLLECTIONS);
        check_controls(&h, &format!("{what} on the Collections page of World"));
        assert!(disabled(&h, &switch_name("World")), "{what}");
        tap(&mut h, "Back to Rivers");
        tap(&mut h, "Back to Layers");

        new_collection(&mut h, "Travel");
        new_collection(&mut h, "Water");
        close_collection_menu(&mut h);
        tap(&mut h, "Open Rivers");
        tap(&mut h, COLLECTIONS);
        check_controls(&h, &format!("{what} on the Collections page"));
        tap(&mut h, &switch_name("Travel"));
        tap(&mut h, &switch_name("Water"));
        assert_eq!(names(&h), ["World", "Travel", "Water"], "{what}");
        tap(&mut h, &switch_name("Water"));
        tap(&mut h, &switch_name("World"));
        assert_eq!(names(&h), ["Travel"], "{what}");
        // Out of its last collection, the layer goes on top of World.
        tap(&mut h, &switch_name("Travel"));
        assert_eq!(names(&h), ["World"], "{what}");
        let project = &h.state().doc.project;
        let top = project.collection(world).unwrap().layers.last();
        assert_eq!(top, Some(&rivers), "{what}");
        assert!(disabled(&h, &switch_name("World")), "{what}");
        assert!(!disabled(&h, &switch_name("Travel")), "{what}");
    }
}

#[test]
fn the_collections_page_is_a_checklist_with_search_and_new_collection() {
    use vale_app::ui::pad::collection::{
        COLLECTION_NAME, COLLECTIONS, NEW_COLLECTION, SEARCH_COLLECTIONS, page_rows, switch_name,
    };
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        open_layers(&mut h);
        for name in ["Water", "Climate", "Travel"] {
            new_collection(&mut h, name);
        }
        close_collection_menu(&mut h);
        let rivers = vector(&h, "Rivers");
        let travel = collection_id(&h, "Travel");
        h.state_mut().set_in_collection(travel, rivers, true);
        h.run_steps(2);
        tap(&mut h, "Open Rivers");
        tap(&mut h, COLLECTIONS);
        check_controls(&h, &format!("{what} on the Collections page"));
        // The collections of the layer come first, then the others, each
        // group by name.
        let names = |h: &Pad, search: &str| -> Vec<String> {
            let project = &h.state().doc.project;
            (page_rows(project, rivers, search).iter())
                .map(|(id, _, _)| project.collection(*id).unwrap().name.clone())
                .collect()
        };
        assert_eq!(
            names(&h, ""),
            ["Travel", "World", "Climate", "Water"],
            "{what}"
        );
        let top = |h: &Pad, name: &str| control(h, &switch_name(name)).unwrap().top();
        assert!(top(&h, "Travel") < top(&h, "World"), "{what}");
        assert!(top(&h, "World") < top(&h, "Climate"), "{what}");
        for name in ["Travel", "World", "Climate", "Water"] {
            assert!(
                control(&h, &switch_name(name)).unwrap().height() >= 44.0,
                "{what}"
            );
        }

        // The search field keeps the rows whose names hold its text.
        tap(&mut h, SEARCH_COLLECTIONS);
        h.event(egui::Event::Text("wa".to_owned()));
        h.run_steps(2);
        assert!(control(&h, &switch_name("Water")).is_some(), "{what}");
        assert!(control(&h, &switch_name("Travel")).is_none(), "{what}");
        tap(&mut h, &switch_name("Water"));
        let of = |h: &Pad| h.state().doc.project.collections_of(rivers).len();
        assert_eq!(of(&h), 3, "{what}");

        // "New collection…" makes a collection that holds the layer, in one
        // step, and its row is a name field.
        tap(&mut h, NEW_COLLECTION);
        assert!(control(&h, COLLECTION_NAME).is_some(), "{what}");
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(1);
        h.event(egui::Event::Text("Coast".to_owned()));
        h.run_steps(1);
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        let coast = collection_id(&h, "Coast");
        assert!(
            h.state()
                .doc
                .project
                .collection(coast)
                .unwrap()
                .layers
                .contains(&rivers)
        );
        assert!(
            h.state().doc.project.globe_collections().contains(&coast),
            "{what}"
        );
        assert_eq!(of(&h), 4, "{what}");
        step_and_save(&mut h, false);
        h.state_mut().undo();
        h.run_steps(2);
        step_and_save(&mut h, false);
        h.state_mut().undo();
        h.run_steps(2);
        assert_eq!(of(&h), 3, "{what}");
        assert!(h.state().doc.project.collection(coast).is_none(), "{what}");
    }
}

#[test]
fn each_change_of_a_collection_is_one_undo_step() {
    use vale_app::ui::pad::widgets::RENAME;
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    open_panel(&mut h, "Layers");
    let names = |h: &Pad| -> Vec<String> {
        let collections = h.state().doc.project.collections().iter();
        collections.map(|c| c.name.clone()).collect()
    };
    let checks = |h: &Pad| h.state().doc.project.globe_collections().len();
    let undo = |h: &mut Pad| {
        step_and_save(h, false);
        h.state_mut().undo();
        h.run_steps(2);
    };
    let redo = |h: &mut Pad| {
        h.state_mut().redo();
        h.run_steps(2);
    };
    // The new collection and its check are one step, and its name is one
    // more.
    new_collection(&mut h, "Travel");
    assert_eq!(names(&h), ["World", "Travel"]);
    assert_eq!(checks(&h), 2);
    undo(&mut h);
    assert_eq!(names(&h), ["World", "Collection 1"]);
    undo(&mut h);
    assert_eq!(names(&h), ["World"]);
    assert_eq!(checks(&h), 1);
    redo(&mut h);
    redo(&mut h);
    assert_eq!(names(&h), ["World", "Travel"]);
    assert_eq!(checks(&h), 2);

    // A rename by a swipe.
    open_collection_menu(&mut h);
    swipe_collection(&mut h, "Travel");
    tap(&mut h, &format!("{RENAME} Travel"));
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.event(egui::Event::Text("Trade".to_owned()));
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(names(&h), ["World", "Trade"]);
    undo(&mut h);
    assert_eq!(names(&h), ["World", "Travel"]);
    redo(&mut h);

    // A tap in the popover clears a check.
    toggle_collection(&mut h, "Trade");
    assert_eq!(checks(&h), 1);
    undo(&mut h);
    assert_eq!(checks(&h), 2);

    // World has no delete action.
    open_collection_menu(&mut h);
    swipe_collection(&mut h, "World");
    assert!(control(&h, "Delete World").is_none());
    assert!(control(&h, &format!("{RENAME} World")).is_none());
    close_collection_menu(&mut h);

    // A delete by a swipe keeps the layers.
    open_collection_menu(&mut h);
    swipe_collection(&mut h, "Trade");
    check_controls(&h, "an open collection row");
    tap(&mut h, "Delete Trade");
    assert_eq!(names(&h), ["World"]);
    assert_eq!(layer_names(&h), ["Height", "Land", "Rivers", "Places"]);
    undo(&mut h);
    assert_eq!(names(&h), ["World", "Trade"]);
}

#[test]
fn a_reopened_project_has_the_same_checks() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[1], dir.path());
    open_panel(&mut h, "Layers");
    new_collection(&mut h, "Travel");
    new_collection(&mut h, "Water");
    toggle_collection(&mut h, "World");
    toggle_collection(&mut h, "Travel");
    close_collection_menu(&mut h);
    assert_eq!(card_order(&h), ["Water"]);
    step_and_save(&mut h, false);
    drop(h);

    let mut doc = Document::sample();
    let session = Session::open(&dir.path().join("w.gpkg"), &mut doc).unwrap();
    let mut state = AppState::new(doc).unwrap();
    state.headless = true;
    state.set_layout(Layout::Pad);
    state.session = Some(session);
    let mut h = Harness::builder()
        .with_size(vec2(BOARDS[1].0, BOARDS[1].1))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(3);
    let project = &h.state().doc.project;
    let water = project.collections().iter().find(|c| c.name == "Water");
    assert_eq!(project.globe_collections(), [water.unwrap().id]);
    open_panel(&mut h, "Layers");
    assert_eq!(card_order(&h), ["Water"]);
}

#[test]
fn manual_collection_screenshots() {
    use vale_app::ui::pad::collection::{COLLECTIONS, chevron_name, header_name};
    for (size, what) in [(BOARDS[0], "landscape"), (BOARDS[3], "narrow")] {
        let mut h = pad(size);
        three_cards(&mut h);
        screenshot::save(&mut h, &format!("pad-collection-cards-{what}"));
        tap(&mut h, "Layer Rivers");
        swipe(&mut h, "Rivers", -120.0);
        screenshot::save(&mut h, &format!("pad-collection-row-swipe-{what}"));
        swipe(&mut h, "Rivers", 120.0);
        swipe(&mut h, "Height", -120.0);
        screenshot::save(&mut h, &format!("pad-collection-last-swipe-{what}"));
        swipe(&mut h, "Height", 120.0);
        // A card in the middle of a restack, with the springs on.
        h.state_mut().headless = false;
        let world = control(&h, &header_name("World")).unwrap().center();
        touch(&mut h, egui::TouchPhase::Start, world, None);
        for _ in 0..2 {
            h.step();
        }
        screenshot::save(&mut h, &format!("pad-collection-closing-{what}"));
        for _ in 0..4 {
            h.step();
        }
        for i in 1..=4 {
            let pos = world - vec2(0.0, 20.0 * i as f32);
            touch(&mut h, egui::TouchPhase::Move, pos, None);
            h.step();
        }
        screenshot::save(&mut h, &format!("pad-collection-restack-{what}"));
        touch(&mut h, egui::TouchPhase::End, world, None);
        h.step();
        h.step();
        screenshot::save(&mut h, &format!("pad-collection-opening-{what}"));
        h.run_steps(30);
        h.state_mut().headless = true;
        tap(&mut h, &chevron_name("Travel", false));
        screenshot::save(&mut h, &format!("pad-collection-collapsed-{what}"));
        open_collection_menu(&mut h);
        screenshot::save(&mut h, &format!("pad-collection-menu-{what}"));
        swipe_collection(&mut h, "Water");
        screenshot::save(&mut h, &format!("pad-collection-swipe-{what}"));
        close_collection_menu(&mut h);
        tap(&mut h, "Open Rivers");
        tap(&mut h, COLLECTIONS);
        screenshot::save(&mut h, &format!("pad-collections-page-{what}"));
    }
}

/// A swipe to the left on the row with this name.
fn swipe_row(h: &mut Pad, row: &str) {
    let rect = control(h, row).unwrap_or_else(|| panic!("no control `{row}`"));
    let from = rect.right_center() - vec2(10.0, 0.0);
    drag(h, from, from - vec2(120.0, 0.0), None);
}

/// Opens the management page from the collection popover.
fn open_manage(h: &mut Pad) {
    use vale_app::ui::pad::manage::{MANAGE_COLLECTIONS, ManagePage};
    open_collection_menu(h);
    tap(h, MANAGE_COLLECTIONS);
    assert_eq!(h.state().pad.manage.page, Some(ManagePage::Manage));
    assert!(!h.state().pad.collections_menu);
}

/// The names of the collections of a layer.
fn collections_of(h: &Pad, layer: vale_store::LayerId) -> Vec<String> {
    let of = h.state().doc.project.collections_of(layer);
    of.iter().map(|c| c.name.clone()).collect()
}

fn undo_step(h: &mut Pad) {
    step_and_save(h, false);
    h.state_mut().undo();
    h.run_steps(2);
}

fn redo_step(h: &mut Pad) {
    h.state_mut().redo();
    h.run_steps(2);
}

#[test]
fn the_page_of_a_collection_adds_and_removes_its_layers() {
    use vale_app::ui::pad::collection::layer_row;
    use vale_app::ui::pad::list::TWO_LINE_ROW;
    use vale_app::ui::pad::manage::{
        ADD_LAYERS, ManagePage, SEARCH, add_row, add_rows, collection_entry, collections_line,
    };
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        open_layers(&mut h);
        new_collection(&mut h, "Travel");
        new_collection(&mut h, "Water");
        close_collection_menu(&mut h);
        let (travel, water) = (collection_id(&h, "Travel"), collection_id(&h, "Water"));
        let world = h.state().doc.project.world_collection();
        let [rivers, places] = ["Rivers", "Places"].map(|n| vector(&h, n));
        assert!(h.state_mut().set_in_collection(water, rivers, true));
        h.run_steps(2);

        open_manage(&mut h);
        tap(&mut h, &collection_entry("Travel"));
        assert_eq!(
            h.state().pad.manage.page,
            Some(ManagePage::Collection(travel)),
            "{what}"
        );
        check_controls(&h, &format!("{what} on the page of a collection"));

        // "Add layers…" lists each layer by name, with its collections.
        tap(&mut h, ADD_LAYERS);
        check_controls(&h, &format!("{what} on Add layers"));
        let project = &h.state().doc.project;
        let names: Vec<String> = (add_rows(project, travel, "").iter())
            .map(|(l, _, _)| project.layer(*l).unwrap().name.clone())
            .collect();
        assert_eq!(names, ["Height", "Land", "Places", "Rivers"], "{what}");
        assert_eq!(collections_line(project, rivers), "World, Water", "{what}");
        for name in &names {
            let rect = control(&h, &add_row(name)).unwrap();
            assert!(rect.height() >= TWO_LINE_ROW - 1.0, "{what} {name}");
        }
        // A check adds the layer and keeps its other collections.
        tap(&mut h, &add_row("Rivers"));
        tap(&mut h, &add_row("Places"));
        assert_eq!(members_of(&h, "Travel"), ["Rivers", "Places"], "{what}");
        assert_eq!(
            collections_of(&h, rivers),
            ["World", "Travel", "Water"],
            "{what}"
        );
        let project = &h.state().doc.project;
        let checks: Vec<bool> = (add_rows(project, travel, "").iter())
            .map(|r| r.1)
            .collect();
        assert_eq!(checks, [false, false, true, true], "{what}");
        // The search field keeps the layers whose names hold its text.
        tap(&mut h, SEARCH);
        h.event(egui::Event::Text("pla".to_owned()));
        h.run_steps(2);
        assert!(control(&h, &add_row("Places")).is_some(), "{what}");
        assert!(control(&h, &add_row("Rivers")).is_none(), "{what}");
        tap(&mut h, "Back to Travel");

        // The page lists the layers of the collection from the top, and a
        // swipe shows Remove.
        let top = |h: &Pad, name: &str| control(h, &layer_row(name)).unwrap().top();
        assert!(top(&h, "Places") < top(&h, "Rivers"), "{what}");
        swipe_row(&mut h, &layer_row("Places"));
        check_controls(&h, &format!("{what} with an open row"));
        tap(&mut h, "Remove Places");
        assert_eq!(members_of(&h, "Travel"), ["Rivers"], "{what}");
        undo_step(&mut h);
        assert_eq!(members_of(&h, "Travel"), ["Rivers", "Places"], "{what}");
        redo_step(&mut h);
        assert_eq!(members_of(&h, "Travel"), ["Rivers"], "{what}");

        // A layer that is only in World has no Remove in World, and its row
        // in "Add layers…" cannot be cleared.
        tap(&mut h, "Back to Collections");
        tap(&mut h, &collection_entry("World"));
        swipe_row(&mut h, &layer_row("Places"));
        assert!(control(&h, "Remove Places").is_none(), "{what}");
        tap(&mut h, ADD_LAYERS);
        assert!(disabled(&h, &add_row("Places")), "{what}");
        assert!(!disabled(&h, &add_row("Rivers")), "{what}");
        tap(&mut h, "Back to World");

        // Out of its last collection, a layer goes on top of World.
        swipe_row(&mut h, &layer_row("Rivers"));
        tap(&mut h, "Remove Rivers");
        assert_eq!(collections_of(&h, rivers), ["Travel", "Water"], "{what}");
        tap(&mut h, "Back to Collections");
        tap(&mut h, &collection_entry("Travel"));
        swipe_row(&mut h, &layer_row("Rivers"));
        tap(&mut h, "Remove Rivers");
        tap(&mut h, "Back to Collections");
        tap(&mut h, &collection_entry("Water"));
        swipe_row(&mut h, &layer_row("Rivers"));
        tap(&mut h, "Remove Rivers");
        assert_eq!(collections_of(&h, rivers), ["World"], "{what}");
        let project = &h.state().doc.project;
        let top = project.collection(world).unwrap().layers.last();
        assert_eq!(top, Some(&rivers), "{what}");
        let _ = places;
    }
}

#[test]
fn delete_collection_puts_its_layers_in_world_in_one_step() {
    use vale_app::ui::pad::collection::{COLLECTION_NAME, layer_row};
    use vale_app::ui::pad::manage::{DELETE_COLLECTION, ManagePage, collection_entry};
    use vale_app::ui::pad::widgets::RENAME;
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    open_panel(&mut h, "Layers");
    new_collection(&mut h, "Travel");
    close_collection_menu(&mut h);
    let travel = collection_id(&h, "Travel");
    let world = h.state().doc.project.world_collection();
    let rivers = vector(&h, "Rivers");
    let state = h.state_mut();
    assert!(state.set_in_collection(travel, rivers, true));
    assert!(state.set_in_collection(world, rivers, false));
    h.run_steps(2);
    assert_eq!(collections_of(&h, rivers), ["Travel"]);

    // World has no Delete collection.
    open_manage(&mut h);
    tap(&mut h, &collection_entry("World"));
    assert!(control(&h, DELETE_COLLECTION).is_none());
    tap(&mut h, "Back to Collections");

    // A rename on the management page shows on the page of the collection.
    swipe_row(&mut h, &collection_entry("Travel"));
    tap(&mut h, &format!("{RENAME} Travel"));
    assert!(control(&h, COLLECTION_NAME).is_some());
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.event(egui::Event::Text("Trade".to_owned()));
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(
        h.state().doc.project.collection(travel).unwrap().name,
        "Trade"
    );
    tap(&mut h, &collection_entry("Trade"));
    assert_eq!(
        h.state().pad.manage.page,
        Some(ManagePage::Collection(travel))
    );
    assert!(control(&h, &layer_row("Rivers")).is_some());

    tap(&mut h, DELETE_COLLECTION);
    assert!(h.state().doc.project.collection(travel).is_none());
    assert_eq!(collections_of(&h, rivers), ["World"]);
    assert_eq!(h.state().pad.manage.page, Some(ManagePage::Manage));
    undo_step(&mut h);
    assert_eq!(collections_of(&h, rivers), ["Trade"]);
}

#[test]
fn the_management_page_lists_the_collections() {
    use vale_app::ui::pad::collection::{COLLECTION_NAME, NEW_COLLECTION};
    use vale_app::ui::pad::manage::{ManagePage, SEARCH, collection_entry, collection_rows};
    use vale_app::ui::pad::widgets::RENAME;
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        open_layers(&mut h);
        new_collection(&mut h, "Travel");
        new_collection(&mut h, "Water");
        close_collection_menu(&mut h);
        let rivers = vector(&h, "Rivers");
        let water = collection_id(&h, "Water");
        assert!(h.state_mut().set_in_collection(water, rivers, true));
        h.run_steps(2);
        open_manage(&mut h);
        check_controls(&h, &format!("{what} on the management page"));

        // The segment Collections lists each collection with its count.
        let names = |h: &Pad, search: &str| -> Vec<String> {
            let project = &h.state().doc.project;
            (collection_rows(project, search).iter())
                .map(|id| project.collection(*id).unwrap().name.clone())
                .collect()
        };
        assert_eq!(names(&h, ""), ["Water", "Travel", "World"], "{what}");
        for name in ["Water", "Travel", "World"] {
            assert!(control(&h, &collection_entry(name)).is_some(), "{what}");
        }
        tap(&mut h, SEARCH);
        h.event(egui::Event::Text("wa".to_owned()));
        h.run_steps(2);
        assert!(control(&h, &collection_entry("Water")).is_some(), "{what}");
        assert!(control(&h, &collection_entry("Travel")).is_none(), "{what}");
        type_text(&mut h, SEARCH, "");
        h.key_press(egui::Key::Backspace);
        h.run_steps(2);
        assert!(control(&h, &collection_entry("Travel")).is_some(), "{what}");

        // World has no Rename and no Delete on its swipe.
        swipe_row(&mut h, &collection_entry("World"));
        assert!(control(&h, "Delete World").is_none(), "{what}");
        assert!(control(&h, &format!("{RENAME} World")).is_none(), "{what}");

        // Rename and Delete on a swipe.
        swipe_row(&mut h, &collection_entry("Travel"));
        tap(&mut h, &format!("{RENAME} Travel"));
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(1);
        h.event(egui::Event::Text("Trade".to_owned()));
        h.run_steps(1);
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        assert_eq!(names(&h, ""), ["Water", "Trade", "World"], "{what}");
        swipe_row(&mut h, &collection_entry("Water"));
        tap(&mut h, "Delete Water");
        assert_eq!(names(&h, ""), ["Trade", "World"], "{what}");
        assert_eq!(collections_of(&h, rivers), ["World"], "{what}");

        // "New collection…" makes a collection, and its row is a name field.
        tap(&mut h, NEW_COLLECTION);
        assert!(control(&h, COLLECTION_NAME).is_some(), "{what}");
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        assert_eq!(names(&h, "").len(), 3, "{what}");

        // A tap on a collection opens its page.
        tap(&mut h, &collection_entry("Trade"));
        let trade = collection_id(&h, "Trade");
        assert_eq!(
            h.state().pad.manage.page,
            Some(ManagePage::Collection(trade)),
            "{what}"
        );
        tap(&mut h, "Back to Collections");

        // The arrow of a layer on the page of a collection opens the panel
        // of the layer, and back goes to the page.
        tap(&mut h, &collection_entry("World"));
        tap(&mut h, "Open Rivers");
        assert_eq!(
            h.state().pad.layer,
            Some(LayerRef::Vector(rivers)),
            "{what}"
        );
        tap(&mut h, "Back to World");
        assert_eq!(h.state().pad.layer, None, "{what}");
        assert_eq!(
            h.state().pad.manage.page,
            Some(ManagePage::Collection(
                h.state().doc.project.world_collection()
            )),
            "{what}"
        );
        tap(&mut h, "Back to Collections");
        assert_eq!(h.state().pad.layer, None, "{what}");
        assert_eq!(
            h.state().pad.manage.page,
            Some(ManagePage::Manage),
            "{what}"
        );
        tap(&mut h, "Back to Layers");
        assert_eq!(h.state().pad.manage.page, None, "{what}");
    }
}

#[test]
fn a_check_on_the_collections_page_of_a_layer_is_one_step() {
    use vale_app::ui::pad::collection::{COLLECTIONS, switch_name};
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    open_panel(&mut h, "Layers");
    new_collection(&mut h, "Travel");
    close_collection_menu(&mut h);
    let rivers = vector(&h, "Rivers");
    tap(&mut h, "Open Rivers");
    tap(&mut h, COLLECTIONS);
    tap(&mut h, &switch_name("Travel"));
    assert_eq!(collections_of(&h, rivers), ["World", "Travel"]);
    tap(&mut h, &switch_name("World"));
    assert_eq!(collections_of(&h, rivers), ["Travel"]);
    undo_step(&mut h);
    assert_eq!(collections_of(&h, rivers), ["World", "Travel"]);
    undo_step(&mut h);
    assert_eq!(collections_of(&h, rivers), ["World"]);
}

#[test]
fn manual_collection_page_screenshots() {
    use vale_app::ui::pad::collection::layer_row;
    use vale_app::ui::pad::manage::{ADD_LAYERS, collection_entry};
    for (size, what) in [(BOARDS[0], "landscape"), (BOARDS[3], "narrow")] {
        let mut h = pad(size);
        three_cards(&mut h);
        open_manage(&mut h);
        screenshot::save(&mut h, &format!("pad-manage-collections-{what}"));
        swipe_row(&mut h, &collection_entry("Travel"));
        screenshot::save(&mut h, &format!("pad-manage-swipe-{what}"));
        // The first tap shuts the open row, and the second opens the page.
        tap(&mut h, &collection_entry("Travel"));
        tap(&mut h, &collection_entry("Travel"));
        swipe_row(&mut h, &layer_row("Rivers"));
        screenshot::save(&mut h, &format!("pad-collection-page-{what}"));
        tap(&mut h, ADD_LAYERS);
        screenshot::save(&mut h, &format!("pad-add-layers-{what}"));
    }
}

/// A collection that the globe does not check, made with no undo step.
fn unchecked_collection(h: &mut Pad, name: &str) -> vale_store::CollectionId {
    let id = h.state_mut().doc.project.add_collection(name).unwrap();
    h.run_steps(1);
    id
}

/// Opens the menu of the new layers in the Layers panel.
fn open_add_menu(h: &mut Pad) {
    if panel(h, Panel::Layers).is_none() {
        open_panel(h, "Layers");
    }
    if control(h, "Back to Layers").is_some() {
        tap(h, "Back to Layers");
    }
    tap(h, ADD_LAYER);
    assert!(h.state().pad.add);
}

/// The layer of the panel that the Layers panel shows.
fn shown_vector(h: &Pad) -> vale_store::LayerId {
    match h.state().pad.layer {
        Some(LayerRef::Vector(id)) => id,
        other => panic!("no vector layer: {other:?}"),
    }
}

#[test]
fn each_form_that_makes_a_layer_has_a_collection_row() {
    use vale_app::ui::pad::collection_choice::COLLECTION;
    for size in BOARDS {
        let what = format!("{size:?}");
        let (mut h, _) = islands_pad();
        h.set_size(vec2(size.0, size.1));
        h.run_steps(2);
        open_add_menu(&mut h);
        let row = control(&h, COLLECTION).unwrap_or_else(|| panic!("{what}: menu"));
        assert!(h.state().pad.add_rect.unwrap().contains_rect(row), "{what}");
        h.state_mut().pad.add = false;
        h.run_steps(2);
        open_raster_form(&mut h);
        assert!(control(&h, COLLECTION).is_some(), "{what}: raster form");
        h.state_mut().raster_form = None;
        h.run_steps(2);
        open_polygonize(&mut h);
        for _ in 0..8 {
            if control(&h, COLLECTION).is_some() {
                break;
            }
            let card = panel(&h, Panel::Toolbox).unwrap();
            let from = pos2(card.left() + 6.0, card.bottom() - 60.0);
            drag(&mut h, from, from - vec2(0.0, 200.0), None);
        }
        assert!(control(&h, COLLECTION).is_some(), "{what}: Polygonize");
    }
}

#[test]
fn the_collection_row_starts_on_the_top_collection_of_the_map_on_the_globe() {
    let mut h = pad(BOARDS[0]);
    let roads = unchecked_collection(&mut h, "Roads");
    h.state_mut().add_collection("Coast");
    let state = h.state_mut();
    let world = state.doc.project.world_collection();
    let map = state.doc.project.atlas.add_map();
    assert!(state.doc.project.set_map_stack(map, vec![roads, world]));
    state.globe_map = Some(map);
    assert_eq!(state.collection_choice_name(None), "World");
    assert!(state.doc.project.set_map_stack(map, vec![world, roads]));
    assert_eq!(state.collection_choice_name(None), "Roads");
    // The map on the globe checks its collections, so it stays.
    state.show_map_on_globe(map);
    open_add_menu(&mut h);
    tap(&mut h, "Lines");
    let id = shown_vector(&h);
    assert_eq!(collections_of(&h, id), ["Roads"]);
    // The globe checks the collection of the new layer.
    let project = &h.state().doc.project;
    assert_eq!(project.globe_collections().last(), Some(&roads));
}

#[test]
fn the_collection_row_starts_on_the_topmost_checked_collection_or_world() {
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    new_collection(&mut h, "Travel");
    close_collection_menu(&mut h);
    assert_eq!(h.state().collection_choice_name(None), "Travel");
    open_add_menu(&mut h);
    tap(&mut h, "Lines");
    assert_eq!(collections_of(&h, shown_vector(&h)), ["Travel"]);

    // With no check, the row starts on World, and the globe checks World.
    let world = h.state().doc.project.world_collection();
    h.state_mut().doc.project.set_globe_collections(vec![]);
    h.run_steps(1);
    assert_eq!(h.state().collection_choice_name(None), "World");
    open_add_menu(&mut h);
    tap(&mut h, "Points");
    assert_eq!(collections_of(&h, shown_vector(&h)), ["World"]);
    assert_eq!(h.state().doc.project.globe_collections(), [world]);
}

#[test]
fn a_choice_in_the_collection_row_replaces_the_default() {
    use vale_app::ui::pad::collection_choice::{COLLECTION, row_name};
    let mut h = pad(BOARDS[0]);
    h.state_mut().add_collection("Coast");
    h.state_mut().add_collection("Travel");
    open_add_menu(&mut h);
    tap(&mut h, COLLECTION);
    assert!(h.state().pad.add_picking);
    tap(&mut h, &row_name("Coast"));
    // The pick closes the picker, and the menu keeps the choice.
    assert!(!h.state().pad.add_picking);
    tap(&mut h, "Lines");
    assert_eq!(collections_of(&h, shown_vector(&h)), ["Coast"]);

    // The next menu starts on the default again.
    open_add_menu(&mut h);
    tap(&mut h, "Polygons");
    assert_eq!(collections_of(&h, shown_vector(&h)), ["Travel"]);
}

#[test]
fn new_collection_in_the_picker_holds_the_new_layer_in_one_undo_step() {
    use vale_app::ui::pad::collection_choice::{
        COLLECTION, NEW_COLLECTION_NAME, NEW_COLLECTION_ROW,
    };
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("coast.geojson");
    let json = r#"{"type":"FeatureCollection","features":[
      {"type":"Feature","properties":{},"geometry":{"type":"LineString","coordinates":[[0,0],[10,5]]}}
    ]}"#;
    std::fs::write(&file, json).unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    open_add_menu(&mut h);
    tap(&mut h, COLLECTION);
    tap(&mut h, NEW_COLLECTION_ROW);
    tap(&mut h, NEW_COLLECTION_NAME);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.event(egui::Event::Text("Vesperan".to_owned()));
    h.run_steps(2);
    tap(&mut h, &format!("Back to {ADD_LAYER}"));
    tap(&mut h, NEW_GEOJSON);
    assert_eq!(h.state().actions, [Action::GeoJsonDialog]);
    h.state_mut().actions.clear();
    let layers = h.state().doc.project.layers().len();
    h.state_mut().run_action(Action::ImportGeoJson(file));
    h.run_steps(2);
    assert_eq!(members_of(&h, "Vesperan"), ["coast"]);
    let vesperan = collection_id(&h, "Vesperan");
    assert_eq!(
        h.state().doc.project.globe_collections().last(),
        Some(&vesperan)
    );
    undo_step(&mut h);
    let project = &h.state().doc.project;
    assert!(project.collection(vesperan).is_none());
    assert_eq!(project.layers().len(), layers);
    redo_step(&mut h);
    assert_eq!(members_of(&h, "Vesperan"), ["coast"]);
}

#[test]
fn the_globe_checks_the_collection_of_the_output_of_polygonize() {
    use vale_app::ui::pad::collection_choice::{COLLECTION, row_name};
    use vale_app::ui::pad::toolbox::RUN;
    let (mut h, _) = islands_pad();
    let rivers = unchecked_collection(&mut h, "Rivers");
    open_polygonize(&mut h);
    tap(&mut h, COLLECTION);
    tap(&mut h, &row_name("Rivers"));
    assert!(control(&h, RUN).is_some());
    tap(&mut h, RUN);
    h.run_steps(2);
    let project = &h.state().doc.project;
    let outputs = h.state().polygonize_outputs();
    assert!(!outputs.is_empty());
    for id in outputs {
        assert_eq!(collections_of(&h, id), ["Rivers"]);
    }
    assert_eq!(project.globe_collections().last(), Some(&rivers));
}

#[test]
fn the_collection_row_and_its_picker_have_touch_size_controls() {
    use vale_app::ui::pad::collection_choice::COLLECTION;
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = pad(size);
        for name in ["Coast", "Travel", "Harbor of Lys"] {
            h.state_mut().add_collection(name);
        }
        open_add_menu(&mut h);
        check_controls(&h, &format!("{what} with the menu"));
        tap(&mut h, COLLECTION);
        check_controls(&h, &format!("{what} with the picker of the menu"));
        let menu = h.state().pad.add_rect.unwrap();
        assert!(menu.bottom() <= size.1, "{what}: {menu:?}");
        screenshot::save(&mut h, &format!("pad-collection-picker-{what}"));
        h.state_mut().pad.add = false;
        h.run_steps(2);
        open_raster_form(&mut h);
        tap(&mut h, COLLECTION);
        assert!(h.state().raster_form.as_ref().unwrap().picking, "{what}");
        check_controls(&h, &format!("{what} with the picker of the raster form"));
    }
}

#[test]
fn a_swipe_on_a_header_row_takes_the_collection_off_the_globe_in_one_step() {
    use vale_app::ui::pad::collection::header_name;
    use vale_app::ui::pad::list::REMOVE;
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[0], dir.path());
    three_cards(&mut h);
    step_and_save(&mut h, false);
    let stack = |h: &Pad| h.state().doc.project.globe_collections().to_vec();
    let ids = ["World", "Travel", "Water"].map(|n| collection_id(&h, n));
    assert_eq!(stack(&h), ids);
    swipe_row(&mut h, &header_name("Travel"));
    h.run_steps(5);
    tap(&mut h, &format!("{REMOVE} Travel"));
    assert_eq!(stack(&h), [ids[0], ids[2]]);
    assert!(h.state().doc.project.collection(ids[1]).is_some());
    step_and_save(&mut h, false);
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(stack(&h), ids);
}

#[test]
fn selected_rules_take_one_dash_pattern() {
    use vale_app::ui::pad::rules::{DASHED, DOTTED, LENGTHS, PATTERN, ROUND};
    use vale_store::GeometryKind;
    use vale_style::{DashPattern, StrokeKind};
    let mut h = pad(BOARDS[1]);
    let rivers = vector(&h, "Rivers");
    let entry = h.state_mut().doc.entry_mut(rivers).unwrap();
    entry.style.add_rule(GeometryKind::Line);
    h.state_mut().touch();
    let kinds = |h: &Pad| -> Vec<StrokeKind> {
        rules(h, rivers)
            .iter()
            .map(|r| r.stroke().unwrap().kind)
            .collect()
    };
    open_panel(&mut h, "Layers");
    tap(&mut h, "Open Rivers");
    scroll_to_control(&mut h, "Default");
    swipe_right(&mut h, "Default");
    swipe_right(&mut h, "Rule 1");
    quick_tap(&mut h, "Rule 1");
    assert_eq!(h.state().pad.page, Some(Page::Rules));
    scroll_to_control(&mut h, DASHED);
    tap(&mut h, DASHED);
    assert_eq!(kinds(&h), [StrokeKind::dashed(); 2]);
    scroll_to_control(&mut h, PATTERN);
    tap(&mut h, PATTERN);
    assert_eq!(h.state().pad.page, Some(Page::DashPattern(None)));
    tap(&mut h, DOTTED);
    assert_eq!(kinds(&h), [StrokeKind::Dashed(DashPattern::DOTTED); 2]);
    tap(&mut h, "Back to 2 rules");
    assert_eq!(h.state().pad.page, Some(Page::Rules));
    // The lengths and the ends of the shared pattern show.
    scroll_to_control(&mut h, ROUND);
    // The field sets the lengths of both patterns.
    type_text(&mut h, LENGTHS, "3 1");
    let lengths = DashPattern::parse("3 1", true).unwrap();
    assert_eq!(kinds(&h), [StrokeKind::Dashed(lengths); 2]);
    check_controls(&h, "selected dash patterns");
}

/// A layout of the sample world with a project file, so that each edit is an
/// undo step, and the first map of the atlas.
fn mapped_pad(dir: &std::path::Path) -> (Pad, vale_store::MapId) {
    let mut s = state();
    s.session = Some(Session::open(&dir.join("p.gpkg"), &mut s.doc).unwrap());
    let map = s.doc.project.atlas.maps[0].id;
    let mut h = Harness::builder()
        .with_size(vec2(BOARDS[0].0, BOARDS[0].1))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), s);
    h.run_steps(3);
    h.state_mut().save_waiting().unwrap();
    (h, map)
}

/// The width of the stroke of the first rule of Rivers: in the globe style,
/// or in the style of a map or a map style.
fn rivers_width_in(h: &Pad, target: Option<vale_app::document::Target>) -> f64 {
    let doc = &h.state().doc;
    let rivers = doc.project.layers().iter().find(|l| l.name == "Rivers");
    let rivers = rivers.unwrap().id;
    let style = match target {
        Some(target) => doc.map_style(target, rivers).unwrap(),
        None => doc.layer_style(rivers).unwrap(),
    };
    style.style.rules[0].stroke().unwrap().width
}

#[test]
fn copy_style_from_makes_the_style_of_a_map_the_globe_style() {
    use vale_app::document::Target;
    use vale_app::ui::pad::copy_style::{COPY_STYLE_FROM, map_row, map_style_row};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, map) = mapped_pad(dir.path());
    let rivers = h
        .state()
        .doc
        .project
        .layers()
        .iter()
        .find(|l| l.name == "Rivers");
    let rivers = rivers.unwrap().id;
    let before = rivers_width_in(&h, None);

    // The map style has the old width, and the map has a wider stroke.
    let style = h.state_mut().save_as_map_style(map).unwrap();
    let s = h.state_mut();
    let mut wide = s.doc.map_style(map, rivers).unwrap();
    let mut stroke = wide.style.rules[0].stroke().unwrap();
    stroke.width = before + 1.5;
    wide.style.rules[0].set_stroke(Some(stroke));
    assert!(s.doc.set_map_style(map, rivers, &wide));
    s.touch();
    s.save_waiting().unwrap();
    let (map_name, style_name) = {
        let atlas = &h.state().doc.project.atlas;
        (atlas.maps[0].name.clone(), atlas.map_styles[0].name.clone())
    };

    let s = h.state_mut();
    s.pad.open(Panel::Layers);
    s.pad.layer = Some(LayerRef::Vector(rivers));
    h.run_steps(2);
    scroll_to_control(&mut h, COPY_STYLE_FROM);
    check_controls(&h, "copy style from");
    tap(&mut h, COPY_STYLE_FROM);
    assert_eq!(h.state().pad.page, Some(Page::CopyStyle));
    check_controls(&h, "copy style page");
    // The map style has the globe style, so its row has a check.
    assert_eq!(toggled(&h, &map_row(&map_name)), Some(false));
    assert_eq!(toggled(&h, &map_style_row(&style_name)), Some(true));

    tap(&mut h, &map_row(&map_name));
    assert_eq!(h.state().pad.page, None);
    assert_eq!(rivers_width_in(&h, None), before + 1.5);
    // The maps and the map styles keep their styles.
    assert_eq!(rivers_width_in(&h, Some(Target::Map(map))), before + 1.5);
    assert_eq!(rivers_width_in(&h, Some(Target::Style(style))), before);

    // The copy is one undo step.
    h.state_mut().save_waiting().unwrap();
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(rivers_width_in(&h, None), before);
    assert_eq!(rivers_width_in(&h, Some(Target::Map(map))), before + 1.5);
}

#[test]
fn copy_style_from_gives_a_raster_layer_the_look_of_the_map() {
    use vale_store::BlendMode;
    let dir = tempfile::tempdir().unwrap();
    let (mut h, map) = mapped_pad(dir.path());
    let s = h.state_mut();
    let height = s.add_height();
    s.save_waiting().unwrap();
    let layer = s.doc.project.raster_layer(height).unwrap().id;
    let mut look = s.look(Some(map), layer).unwrap();
    look.opacity = 0.25;
    look.blend = BlendMode::Screen;
    look.display = RasterDisplay::Grey;
    s.set_look(Some(map), layer, look);
    assert_ne!(s.look(None, layer), Some(look));

    s.copy_to_globe_style(vale_app::document::Target::Map(map), layer);
    assert_eq!(s.look(None, layer), Some(look));
    let record = s.doc.project.raster(height).unwrap();
    assert_eq!(record.opacity, 0.25);
    assert_eq!(record.blend, BlendMode::Screen);
    assert_eq!(record.display, RasterDisplay::Grey);
    assert!(!s.differs_from_globe(map, layer));

    s.save_waiting().unwrap();
    s.undo();
    assert_eq!(s.doc.project.raster(height).unwrap().opacity, 1.0);
    assert_eq!(s.look(Some(map), layer), Some(look));
}

#[test]
fn a_popover_from_the_sheet_stays_in_its_room_on_each_compact_screen() {
    use vale_app::ui::pad::ADD_LAYER;
    use vale_app::ui::pad::collection::{COLLECTION_MENU, NEW_COLLECTION};
    let (_, size, safe, camera) = DUO_OUTER[0];
    for (what, mut h) in [
        ("iphone", phone_pad()),
        ("duo", duo_outer(size, safe, camera, false)),
    ] {
        if !h.state().pad.is_open(Panel::Layers) {
            open_panel(&mut h, "Layers");
        }
        let rects = h.state().pad.rects.unwrap();
        let screen = rects.screen;
        // The room: inside the screen, below the top row, above the card of
        // the rows, and clear of the rail.
        let mut room = screen.shrink(8.0);
        room.min.y = rects.column_top - 12.0 + 8.0;
        if let Some(footer) = rects.footer {
            room.max.y = footer.top() - 8.0;
        }
        if rects.rail {
            room.max.x = rects.tools.left() - 8.0;
        }
        tap(&mut h, COLLECTION_MENU);
        let popover = h.state().pad.collections_rect.expect(what);
        assert!(
            room.expand(0.5).contains_rect(popover),
            "{what}: {popover:?} {room:?}"
        );
        // The popover is not cut by the sheet: its rows reach past the
        // header of the sheet, and each takes a finger.
        let new = control(&h, NEW_COLLECTION).expect(what);
        assert!(popover.contains_rect(new), "{what}: {new:?}");
        check_controls(&h, &format!("{what}: collections"));
        tap(&mut h, COLLECTION_MENU);
        // The menu of a new layer opens from its button, inside the room,
        // with the height of the room on its side.
        tap(&mut h, ADD_LAYER);
        let menu = h.state().pad.add_rect.expect(what);
        let button = control(&h, ADD_LAYER).expect(what);
        assert!(
            room.expand(0.5).contains_rect(menu),
            "{what}: {menu:?} {room:?}"
        );
        assert!(!menu.intersects(button), "{what}: {menu:?} {button:?}");
        check_controls(&h, &format!("{what}: add layer"));
        // Its rows scroll to the last row, and the drag chooses no row.
        let layers = h.state().doc.project.layers().len();
        // The last row is Heightmap… in a world with no height layer, and
        // else GeoJSON….
        let inside = |r: &Rect| menu.contains_rect(*r);
        let last = |h: &Pad| {
            let heightmap = control(h, NEW_HEIGHTMAP);
            let geojson = control(h, NEW_GEOJSON).filter(inside);
            geojson.filter(|_| heightmap.is_none_or(|r| inside(&r)))
        };
        assert!(last(&h).is_none(), "{what}: the menu fits");
        let (low, high) = (
            menu.center_bottom() - vec2(0.0, 30.0),
            menu.center_top() + vec2(0.0, 30.0),
        );
        for _ in 0..3 {
            drag(&mut h, low, high, None);
            h.run_steps(10);
        }
        assert!(h.state().pad.add, "{what}");
        assert!(last(&h).is_some(), "{what}: no last row");
        assert_eq!(h.state().doc.project.layers().len(), layers, "{what}");
        // A tap still chooses a row.
        for _ in 0..3 {
            drag(&mut h, high, low, None);
            h.run_steps(10);
        }
        tap(&mut h, "Polygons");
        assert_eq!(h.state().doc.project.layers().len(), layers + 1, "{what}");
    }
}

#[test]
fn a_long_collection_name_stops_before_the_label() {
    let mut h = painted_pad(BOARDS[0]);
    let long = "Settlements & Roads of the Northern Kingdoms and the Western Isles";
    let rivers = vector(&h, "Rivers");
    let id = h.state_mut().add_collection_with(long, rivers).unwrap();
    h.state_mut().pad.add_collection = Some(CollectionChoice::Existing(id));
    open_panel(&mut h, "Layers");
    tap(&mut h, ADD_LAYER);
    h.run_steps(2);
    let texts = painted_texts(&h);
    let (_, label) = (texts.iter())
        .find(|(t, _)| t == collection_choice::COLLECTION)
        .unwrap();
    let (_, value) = (texts.iter())
        .find(|(t, r)| t == long && (r.center().y - label.center().y).abs() < 4.0)
        .unwrap();
    assert!(value.left() > label.right(), "{label:?} {value:?}");
}

/// Gives the first map of a pad one regional frame, and adds a second map,
/// "Isles", with the collection "Travel" as its stack.
fn maps_pad(size: (f32, f32)) -> (Pad, [vale_store::MapId; 2]) {
    let mut h = pad(size);
    let state = h.state_mut();
    let first = state.doc.first_map();
    let spec = state.doc.projection(first);
    let projection = vale_sphere::Projection::new(spec, 6_371_000.0).unwrap();
    let project = &mut state.doc.project;
    let travel = project.add_collection("Travel").unwrap();
    let atlas = &mut project.atlas;
    let mut frame = vale_app::atlas::new_frame(&atlas.pages[0], &atlas.maps[0], &projection);
    frame.shape = vale_store::FrameShape::Rectangle([20.0, 20.0, 180.0, 120.0]);
    frame.center = [10.0, 45.0];
    frame.scale = 20_000_000.0;
    atlas.pages[0].frames = vec![frame];
    let isles = atlas.add_map();
    atlas.map_mut(isles).unwrap().name = "Isles".to_owned();
    assert!(project.set_map_stack(isles, vec![travel]));
    h.run_steps(2);
    (h, [first, isles])
}

#[test]
fn the_maps_side_lists_each_map_and_shows_a_map_on_the_globe() {
    use vale_app::ui::pad::collection::{MAPS_SIDE, map_row};
    use vale_app::ui::pad::map_card::CLOSE_MAP;
    for size in BOARDS {
        let what = format!("{size:?}");
        let (mut h, [first, isles]) = maps_pad(size);
        open_panel(&mut h, "Layers");
        open_collection_menu(&mut h);
        tap(&mut h, MAPS_SIDE);
        check_controls(&h, &format!("{what} on the Maps side"));
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-maps-side");
        }
        let menu = h.state().pad.collections_rect.unwrap();
        let names: Vec<String> = (h.state().doc.project.atlas.maps.iter())
            .map(|m| m.name.clone())
            .collect();
        for name in &names {
            let row = control(&h, &map_row(name)).unwrap_or_else(|| panic!("{what}: {name}"));
            assert!(
                row.height() >= 44.0 && menu.contains_rect(row),
                "{what}: {name}"
            );
        }
        assert!(control(&h, CLOSE_MAP).is_none(), "{what}");

        tap(&mut h, &map_row("Isles"));
        assert_eq!(h.state().globe_map, Some(isles), "{what}");
        let travel = collection_id(&h, "Travel");
        let stack = h.state().doc.project.globe_collections().to_vec();
        assert_eq!(stack.last(), Some(&travel), "{what}");
        // The card shows the name of the map and a close button.
        h.get_by_label("Isles");
        let close = control(&h, CLOSE_MAP).unwrap_or_else(|| panic!("{what}: no close"));
        assert!(close.width() >= 44.0 && close.height() >= 44.0, "{what}");

        tap(&mut h, &map_row(&names[0]));
        assert_eq!(h.state().globe_map, Some(first), "{what}");
        assert!(h.state().globe.extent.is_some(), "{what}");
    }
}

#[test]
fn the_close_button_of_the_map_card_keeps_the_checks() {
    use vale_app::ui::pad::map_card::CLOSE_MAP;
    for size in [BOARDS[0], BOARDS[3], (393.0, 852.0)] {
        let what = format!("{size:?}");
        let (mut h, [_, isles]) = maps_pad(size);
        h.state_mut().show_map_on_globe(isles);
        h.run_steps(2);
        check_controls(&h, &format!("{what} with the map card"));
        screenshot::save(&mut h, &format!("pad-map-card-{}", size.0));
        let card = h.state().pad.map_card.unwrap();
        let rects = h.state().pad.rects.unwrap();
        assert!(
            card.top() >= rects.column_top && card.left() >= 0.0,
            "{what}"
        );
        assert!(card.right() <= size.0, "{what}");
        let stack = h.state().doc.project.globe_collections().to_vec();
        tap(&mut h, CLOSE_MAP);
        assert_eq!(h.state().globe_map, None, "{what}");
        assert!(h.state().pad.map_card.is_none(), "{what}");
        assert_eq!(h.state().doc.project.globe_collections(), stack, "{what}");
    }
}

#[test]
fn a_clear_of_a_check_of_the_map_removes_the_card() {
    use vale_app::ui::pad::map_card::CLOSE_MAP;
    let (mut h, [_, isles]) = maps_pad(BOARDS[0]);
    h.state_mut().show_map_on_globe(isles);
    h.run_steps(2);
    assert!(control(&h, CLOSE_MAP).is_some());
    open_panel(&mut h, "Layers");
    toggle_collection(&mut h, "Travel");
    assert_eq!(h.state().globe_map, None);
    assert!(control(&h, CLOSE_MAP).is_none());
}

#[test]
fn the_style_section_sets_the_reference_scale() {
    use vale_app::ui::pad::rules::{REFERENCE_SCALE, USE_CURRENT_SCALE};
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let rivers = vector(&h, "Rivers");
        let reference = |h: &Pad| h.state().doc.entry(rivers).unwrap().style.reference_scale;
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Rivers");
        assert_eq!(reference(&h), None, "{what}");

        type_scrolled_keys(&mut h, REFERENCE_SCALE, "5000000");
        assert_eq!(reference(&h), Some(5_000_000.0), "{what}");
        check_controls(&h, &format!("{what} with a reference scale"));
        if size == BOARDS[0] {
            scroll_to_control(&mut h, USE_CURRENT_SCALE);
            screenshot::save(&mut h, "pad-reference-scale");
        }

        // The button takes the scale of the globe.
        scroll_to_control(&mut h, USE_CURRENT_SCALE);
        tap(&mut h, USE_CURRENT_SCALE);
        let state = h.state();
        let current = vale_style::scale_denominator(
            state.doc.project.world.radius_km * 1000.0 / state.globe.radius(),
        );
        assert_eq!(reference(&h), Some(current.round()), "{what}");
    }
}

/// Opens the range page of the height layer, with the segmented control
/// of its modes.
fn open_range(h: &mut Pad) {
    use vale_app::ui::pad::height_range::RANGE;
    open_height(h);
    scroll_to(h, RANGE);
    tap(h, RANGE);
    h.run_steps(3);
}

#[test]
fn a_drag_of_the_thumb_of_a_segmented_control_chooses_the_segment_below_it() {
    use vale_app::ui::pad::height_range::MODES;
    let mut h = painted_pad(BOARDS[0]);
    open_range(&mut h);
    assert_eq!(toggled(&h, MODES[0]), Some(true));
    let from = control(&h, MODES[0]).unwrap().center();
    let to = control(&h, MODES[1]).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, from, None);
    h.step();
    for i in 1..=6 {
        touch(
            &mut h,
            egui::TouchPhase::Move,
            from.lerp(to, i as f32 / 6.0),
            None,
        );
        h.step();
    }
    // The choice changes only at the end of the drag.
    assert_eq!(toggled(&h, MODES[0]), Some(true));
    touch(&mut h, egui::TouchPhase::End, to, None);
    h.run_steps(3);
    assert_eq!(toggled(&h, MODES[1]), Some(true));
}

#[test]
#[ignore = "gpu"]
fn manual_the_glass_thumb_of_a_dragged_segmented_control() {
    use vale_app::ui::pad::height_range::MODES;
    let mut h = gpu_pad(BOARDS[0]);
    open_range(&mut h);
    screenshot::save(&mut h, "segments-rest");
    let from = control(&h, MODES[0]).unwrap().center();
    let to = control(&h, MODES[1]).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, from, None);
    h.step();
    screenshot::save(&mut h, "segments-held");
    for i in 1..=3 {
        touch(
            &mut h,
            egui::TouchPhase::Move,
            from.lerp(to, i as f32 / 6.0),
            None,
        );
        h.step();
    }
    h.run_steps(2);
    screenshot::save(&mut h, "segments-drag");
    touch(&mut h, egui::TouchPhase::Move, to, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, to, None);
    h.run_steps(30);
    screenshot::save(&mut h, "segments-chosen");
}

#[test]
fn the_range_page_of_a_height_layer_applies_keep_and_stretch() {
    use vale_app::ui::pad::height_range::{APPLY, HIGHEST_FIELD, LOWEST_FIELD, MODES, RANGE};
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = painted_pad(size);
        let height = open_height(&mut h);
        let map = &mut h.state_mut().globe.map;
        map.set(0, 1, 0, Elevation::default().level(5000.0));
        h.run_steps(2);
        scroll_to(&mut h, RANGE);
        tap(&mut h, RANGE);
        assert_eq!(h.state().pad.page, Some(Page::Range), "{what}");
        for name in [LOWEST_FIELD, HIGHEST_FIELD, MODES[0], MODES[1]] {
            scroll_to(&mut h, name);
            let card = panel(&h, Panel::Layers).unwrap();
            let rect = control(&h, name).unwrap_or_else(|| panic!("{what}: no {name}"));
            assert!(card.contains_rect(rect), "{what}: {name} is {rect:?}");
            assert!(rect.height() >= 44.0, "{what}: {name} is {rect:?}");
        }
        check_controls(&h, &format!("{what} with the range page"));
        screenshot::save(&mut h, &format!("pad-range-{}", size.0));
        // Keep elevations is first and on. The range of the layer changes
        // nothing.
        assert!(disabled(&h, APPLY), "{what}");
        type_text(&mut h, LOWEST_FIELD, "50");
        assert!(disabled(&h, APPLY), "{what}");

        // Keep elevations: the peak stops at the new highest elevation.
        type_text(&mut h, LOWEST_FIELD, "-3000");
        type_text(&mut h, HIGHEST_FIELD, "3000");
        scroll_to(&mut h, APPLY);
        let card = panel(&h, Panel::Layers).unwrap();
        let rect = control(&h, APPLY).unwrap_or_else(|| panic!("{what}: no {APPLY}"));
        assert!(card.contains_rect(rect), "{what}: {APPLY} is {rect:?}");
        check_controls(&h, &format!("{what} with a new range"));
        tap(&mut h, APPLY);
        let raster = h.state().doc.project.raster(height).unwrap().clone();
        assert_eq!((raster.value_min, raster.value_max), (-3000.0, 3000.0));
        let map = h.state().globe.raster_map(height).unwrap();
        assert_eq!(map.get(0, 1, 0), u16::MAX, "{what}");
        let range = map.elevation();
        let kept = range.meters(map.get(0, 0, 0));
        assert!(
            (kept - 100.0).abs() <= range.meters_per_level(),
            "{what}: {kept}"
        );
        let before = (map.get(0, 0, 0), map.get(0, 1, 0), map.base());

        // Stretch terrain: depths and heights that scale by the same amount
        // keep each level.
        scroll_to(&mut h, MODES[1]);
        tap(&mut h, MODES[1]);
        type_text(&mut h, LOWEST_FIELD, "-6000");
        type_text(&mut h, HIGHEST_FIELD, "6000");
        scroll_to(&mut h, APPLY);
        tap(&mut h, APPLY);
        let raster = h.state().doc.project.raster(height).unwrap();
        assert_eq!((raster.value_min, raster.value_max), (-6000.0, 6000.0));
        let map = h.state().globe.raster_map(height).unwrap();
        assert_eq!((map.get(0, 0, 0), map.get(0, 1, 0), map.base()), before);
        assert!(disabled(&h, APPLY), "{what}");
    }
}

#[test]
fn the_scarp_mode_is_in_the_terrain_cell_and_has_its_settings() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Scarp");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Scarp)
    );
    assert_eq!(toggled(&h, TERRAIN), Some(true));
    let brush = s.globe.brush;
    assert_eq!((brush.scarp_drop_m, brush.scarp_width_km), (2000.0, 20.0));
    assert_eq!((brush.scarp_steps, brush.scarp_scars), (1, false));
    // The strip has Size and Drop.
    assert!(control(&h, "Strip size").is_some());
    assert!(control(&h, "Strip drop").is_some());
    let label = vale_app::ui::pad::slider_label(Mode::Scarp, vale_app::strip::Slider::Strength);
    assert_eq!(label, "Drop");
    assert!(h.query_by_label(vale_app::ui::panels::SCARP_HINT).is_some());
    // The panel has the size, the hardness, the flow, the drop, the width,
    // the steps, the slide scars, and the seed.
    for row in [
        "Brush size",
        "Brush hardness",
        "Brush flow",
        "Brush strength",
        "Brush width",
        "Brush steps value",
        "Brush slide scars",
        "Brush seed value",
    ] {
        assert!(control(&h, row).is_some(), "{row}");
    }
    for row in ["Brush age", "Brush density", "Brush erosion", "Apply"] {
        assert!(control(&h, row).is_none(), "{row}");
    }
    // A typed value past an end gives the end.
    for (row, text, value) in [
        ("Brush strength", "10", 50.0),
        ("Brush strength", "90000", 6000.0),
        ("Brush strength", "800", 800.0),
        ("Brush width", "0", 1.0),
        ("Brush width", "900", 300.0),
        ("Brush width", "45", 45.0),
        ("Brush steps", "0", 1.0),
        ("Brush steps", "9", 5.0),
        ("Brush steps", "3", 3.0),
    ] {
        type_value(&mut h, row, text);
        let brush = h.state().globe.brush;
        let got = match row {
            "Brush width" => brush.scarp_width_km,
            "Brush steps" => f64::from(brush.scarp_steps),
            _ => brush.scarp_drop_m,
        };
        assert!((got - value).abs() < 1e-6, "{row} {text}: {got}");
    }
    step(&mut h, "Brush steps", true);
    assert_eq!(h.state().globe.brush.scarp_steps, 4);
    tap(&mut h, "Brush slide scars");
    assert!(h.state().globe.brush.scarp_scars);
    // The drop and the width do not change the other modes.
    let defaults = BrushSettings::default();
    let brush = h.state().globe.brush;
    assert_eq!(brush.strength_m, defaults.strength_m);
    assert_eq!(brush.plateau_height_m, defaults.plateau_height_m);
    assert_eq!(brush.range_spacing_km, defaults.range_spacing_km);
    // The seed stepper sets the seed of the world.
    let seed = h.state().doc.project.world.seed;
    step(&mut h, "Brush seed", true);
    assert_eq!(h.state().doc.project.world.seed, seed + 1);
    check_controls(&h, "the Scarp mode");
    screenshot::save(&mut h, "pad-scarp");
}

#[test]
fn the_scarp_mode_fits_on_the_smallest_ipad() {
    for board in [(1133.0, 744.0), (1194.0, 834.0)] {
        let mut h = pad(board);
        open_group(&mut h, ModeGroup::Terrain);
        let menu = h.state().pad.flyouts.rect.unwrap();
        let screen = h.state().pad.rects.unwrap().screen;
        assert!(screen.contains_rect(menu), "{menu:?}");
        // The flyout scrolls to its last row.
        let from = menu.center();
        drag(&mut h, from, from - vec2(0.0, menu.height()), None);
        let row = control(&h, "Scarp").unwrap();
        assert!(menu.contains_rect(row), "{row:?}");
        screenshot::save(&mut h, &format!("pad-scarp-modes-{}", board.1));
        tap(&mut h, "Scarp");
        assert_eq!(h.state().globe.brush.mode, Mode::Scarp);
        tap(&mut h, "Brush settings");
        let (_, panel) = h.state().pad.panels[0];
        assert!(screen.contains_rect(panel), "{panel:?}");
        for row in [
            "Brush strength",
            "Brush width",
            "Brush steps value",
            "Brush slide scars",
            "Brush seed value",
        ] {
            let rect = control(&h, row).unwrap_or_else(|| panic!("no control `{row}`"));
            assert!(panel.contains_rect(rect), "{row}: {rect:?} in {panel:?}");
        }
        let name = format!("{} high with the Scarp panel", board.1);
        check_controls(&h, &name);
        screenshot::save(&mut h, &format!("pad-scarp-{}", board.1));
    }
}

/// Draws a hotspot track with the pen API, one sample in each frame, and
/// lifts the pen. The track and its erosion run after the pen goes up.
fn hotspot_pen_line(h: &mut Pad) {
    use vale_app::globe::math::lonlat_to_dir;
    h.state_mut().globe.pen_down();
    for i in 0..=30 {
        let t = f64::from(i);
        let sample = vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(-25.0 + 1.6 * t, 0.3 * t - 5.0)),
            flow: 0.8,
            radius: 0.08,
        };
        h.state_mut()
            .globe
            .pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
}

/// A harness in the Hotspot track mode on an ocean floor, with the erosion
/// on its worker thread, and with the work of a stroke shown at once.
fn hotspot_pad() -> Pad {
    hotspot_pad_at((1194.0, 834.0), 256, 1.0)
}

fn hotspot_pad_at(size: (f32, f32), face_size: usize, scale: f64) -> Pad {
    let mut state = state();
    state.globe.set_face_size(face_size);
    state.add_height();
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let size = (f64::from(size.0), f64::from(size.1));
    let mut h = headless::ui_harness(state, size, scale, setup);
    h.set_render_every_step(true);
    let globe = &mut h.state_mut().globe;
    globe.map.fill(Elevation::default().level(-4500.0));
    globe.set_rivers_sync(false);
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Hotspot;
    globe.brush.erosion = 1.0;
    globe.finish_show = std::time::Duration::ZERO;
    h.run_steps(3);
    h
}

#[test]
#[ignore = "gpu"]
fn the_work_of_a_hotspot_stroke_after_pen_up_shows_on_the_canvas() {
    use vale_app::globe::Finish;
    let _gpu = one_gpu_test();
    let mut h = hotspot_pad();
    hotspot_pen_line(&mut h);
    let (mut eroding, mut card) = (false, false);
    for _ in 0..4000 {
        h.step();
        // The card shows the state of this frame or of the frame before.
        if h.query_by_label(panels::ERODING).is_some() {
            if !card {
                screenshot::save(&mut h, "pad-finish-eroding");
            }
            card = true;
        }
        let globe = &h.state().globe;
        match globe.finishing() {
            None => break,
            Some(Finish::Drawing(share)) => assert!((0.0..=1.0).contains(&share), "{share}"),
            Some(Finish::Eroding) => {
                assert!(globe.erode_pending());
                eroding = true;
            }
            Some(Finish::Finishing) => {}
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(eroding && card, "{eroding} {card}");
    assert!(!h.state().globe.busy());
    h.run_steps(4);
    for text in [panels::DRAWING, panels::ERODING, panels::FINISHING] {
        assert!(h.query_by_label(text).is_none(), "{text}");
    }
    assert!(h.state().globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn pen_strokes_while_a_stroke_finishes_do_not_wait() {
    use vale_app::globe::math::lonlat_to_dir;
    let _gpu = one_gpu_test();
    let mut h = hotspot_pad();
    let edits = h.state().globe.edits();
    hotspot_pen_line(&mut h);
    h.step();
    assert!(h.state().globe.finishing().is_some());
    // Three more strokes while the first one works. None of them waits.
    for _ in 0..3 {
        let globe = &mut h.state_mut().globe;
        globe.pen_down();
        for i in 0..10 {
            let sample = vale_app::globe::brush::Sample {
                dir: Some(lonlat_to_dir(f64::from(i), 10.0)),
                flow: 0.8,
                radius: 0.08,
            };
            globe.pen_sample(sample, std::time::Instant::now());
        }
        globe.pen_up();
    }
    assert!(h.state().globe.finishing().is_some());
    settle(&mut h);
    assert_eq!(h.state().globe.edits(), edits + 1);
    // After the work, the pen draws again.
    hotspot_pen_line(&mut h);
    h.step();
    assert!(h.state().globe.busy());
    settle(&mut h);
    assert_eq!(h.state().globe.edits(), edits + 2);
}

/// A harness in the Island chain mode on an ocean floor. The chain waits
/// before the last texels of its erosion, until `hold_island_erosion(false)`.
fn island_chain_pad(size: (f32, f32)) -> Pad {
    let mut h = hotspot_pad_at(size, 256, 1.0);
    let globe = &mut h.state_mut().globe;
    globe.brush.mode = Mode::IslandChain;
    globe.set_rivers_sync(true);
    globe.hold_island_erosion(true);
    h.run_steps(2);
    h
}

/// The levels of each texel of the heightmap that the brush paints.
fn brush_levels(h: &Pad) -> Vec<u16> {
    let map = &h.state().globe.map;
    let n = map.face_size();
    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    texels
        .map(|(face, x, y)| map.get(face, x as i64, y as i64))
        .collect()
}

/// Draws an island chain and checks that its erosion waits.
fn island_chain_waits(h: &mut Pad) {
    use vale_app::globe::Finish;
    hotspot_pen_line(h);
    h.run_steps(3);
    let globe = &h.state().globe;
    assert_eq!(globe.finishing(), Some(Finish::Eroding));
    assert!(globe.can_cancel_finish());
}

/// Checks that the stroke ended with no change: the levels are `before`,
/// and the edits are as before the stroke. One undo puts back the ground
/// from before the ocean floor.
fn island_chain_canceled(h: &mut Pad, before: &[u16], edits: u64) {
    h.state_mut().globe.hold_island_erosion(false);
    settle(h);
    let globe = &h.state().globe;
    assert!(globe.finishing().is_none() && !globe.can_cancel_finish());
    assert_eq!(globe.edits(), edits);
    assert!(brush_levels(h) == before);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(brush_levels(h) != before);
    assert!(!h.state().globe.can_undo());
    h.run_steps(4);
    assert!(h.query_by_label(panels::CANCEL_FINISH).is_none());
}

#[test]
#[ignore = "gpu"]
fn the_cancel_button_stops_an_island_chain_with_no_change() {
    let _gpu = one_gpu_test();
    let mut h = island_chain_pad((1194.0, 834.0));
    let (before, edits) = (brush_levels(&h), h.state().globe.edits());
    island_chain_waits(&mut h);
    screenshot::save(&mut h, "pad-finish-cancel");
    tap(&mut h, panels::CANCEL_FINISH);
    island_chain_canceled(&mut h, &before, edits);
}

#[test]
#[ignore = "gpu"]
fn a_tap_of_two_fingers_stops_an_island_chain_with_no_change() {
    let _gpu = one_gpu_test();
    let mut h = island_chain_pad((1194.0, 834.0));
    let (before, edits) = (brush_levels(&h), h.state().globe.edits());
    island_chain_waits(&mut h);
    tap_fingers(&mut h, 2);
    island_chain_canceled(&mut h, &before, edits);
}

#[test]
#[ignore = "gpu"]
fn the_finish_card_of_an_island_chain_fits_an_iphone() {
    let _gpu = one_gpu_test();
    let ((width, height), insets) = IPHONES[0];
    let mut h = island_chain_pad((width as f32, height as f32));
    let [top, right, bottom, left] = insets;
    let insets = egui::epaint::MarginF32 {
        left,
        right,
        top,
        bottom,
    };
    h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(insets));
    island_chain_waits(&mut h);
    h.run_steps(20);
    let button = control(&h, panels::CANCEL_FINISH).expect("the Cancel button");
    assert!(h.ctx.content_rect().contains_rect(button), "{button:?}");
    screenshot::save(&mut h, "phone-finish-cancel");
}

/// Saves the pictures of the card of a hotspot stroke that works after pen
/// up, on an iPad and on an iPhone, for each state that lasts 2 frames or
/// more.
#[test]
#[ignore = "gpu"]
fn manual_finish_card_pictures() {
    use vale_app::globe::Finish;
    let _gpu = one_gpu_test();
    let ((width, height), [top, right, bottom, left]) = IPHONES[0];
    let phone = ((width as f32, height as f32), [top, right, bottom, left]);
    for (name, (size, [top, right, bottom, left])) in
        [("pad", ((1194.0, 834.0), [0.0; 4])), ("phone", phone)]
    {
        let mut h = hotspot_pad_at(size, 2048, 2.0);
        let insets = egui::epaint::MarginF32 {
            left,
            right,
            top,
            bottom,
        };
        h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(insets));
        hotspot_pen_line(&mut h);
        let mut last = None;
        for _ in 0..20000 {
            h.step();
            let finish = h.state().globe.finishing();
            let Some(finish) = finish else {
                break;
            };
            let kind = std::mem::discriminant(&finish);
            let same = last.replace(kind) == Some(kind);
            let state = match finish {
                Finish::Drawing(_) => "drawing",
                Finish::Eroding => "eroding",
                Finish::Finishing => "finishing",
            };
            // The card shows the state of the frame before, and the last
            // picture of a state has the card after it fades in.
            if same {
                screenshot::save(&mut h, &format!("{name}-finish-{state}"));
            }
        }
    }
}

#[test]
fn the_tool_strip_has_the_mountains_mode() {
    use vale_app::ui::pad::icons::Icon;
    let mountains = (panels::MOUNTAINS, Icon::Mountains, Mode::Mountains);
    assert!(ModeGroup::Terrain.modes().contains(&mountains));
    for size in [BOARDS[0], (1133.0, 744.0)] {
        let mut h = pad(size);
        open_group(&mut h, ModeGroup::Terrain);
        let flyout = h.state().pad.flyouts.rect.unwrap();
        // The flyout scrolls to its last row.
        let from = flyout.center();
        drag(&mut h, from, from - vec2(0.0, flyout.height()), None);
        let row = control(&h, "Mountains").unwrap();
        assert!(flyout.contains_rect(row), "{size:?}: {row:?}");
        tap(&mut h, "Mountains");
        let s = h.state();
        assert_eq!(
            (s.globe.tool, s.globe.brush.mode),
            (Tool::Brush, Mode::Mountains)
        );
        assert_eq!(s.pad.brush_faces[1], Some(("Mountains", Icon::Mountains)));
        assert_eq!(toggled(&h, TERRAIN), Some(true));
        check_controls(&h, &format!("{size:?} with the Mountains mode"));
    }
}

/// The rows of the mountains mode in the brush panel.
const MOUNTAINS_ROWS: [&str; 7] = [
    "Brush size",
    "Brush strength",
    MOUNTAINS_PLATEAU,
    MOUNTAINS_BASINS,
    MOUNTAINS_VALLEYS,
    MOUNTAINS_VARIANCE,
    "Brush seed",
];

#[test]
fn the_brush_panel_has_the_settings_of_the_mountains_mode() {
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    for row in [MOUNTAINS_PLATEAU, "Brush seed"] {
        assert!(row_of(&h, row).is_none(), "{row}");
    }
    choose_mode(&mut h, "Mountains");
    assert_eq!(h.state().globe.brush.mode, Mode::Mountains);
    for row in MOUNTAINS_ROWS {
        assert!(row_of(&h, row).is_some(), "{row}");
    }
    for row in [
        "Brush hardness",
        "Brush flow",
        "Brush erosion",
        "Brush branching",
        "Brush wind",
        "Brush rain shadow",
        "Brush angle",
        "Brush scale",
    ] {
        assert!(row_of(&h, row).is_none(), "{row}");
    }
    // The height goes from 200 to 7,000 m, and the strength of the other
    // modes does not change.
    let defaults = BrushSettings::default();
    assert_eq!(h.state().globe.brush.mountains_height_m, 3000.0);
    slide_to_end(&mut h, "Brush strength", false);
    assert!((h.state().globe.brush.mountains_height_m - 200.0).abs() < 1e-6);
    slide_to_end(&mut h, "Brush strength", true);
    assert!((h.state().globe.brush.mountains_height_m - 7000.0).abs() < 1e-6);
    assert_eq!(h.state().globe.brush.strength_m, defaults.strength_m);
    // The plateau goes from 0 to 100 percent.
    assert_eq!(h.state().globe.brush.mountains_plateau, 0.0);
    slide_to_end(&mut h, MOUNTAINS_PLATEAU, true);
    assert_eq!(h.state().globe.brush.mountains_plateau, 1.0);
    // The basins go from 0 to 100 percent.
    assert_eq!(h.state().globe.brush.mountains_basins, 0.0);
    slide_to_end(&mut h, MOUNTAINS_BASINS, true);
    assert_eq!(h.state().globe.brush.mountains_basins, 1.0);
    // The valleys and the variance go from 0 to 100 percent.
    assert_eq!(h.state().globe.brush.mountains_valleys, 0.3);
    slide_to_end(&mut h, MOUNTAINS_VALLEYS, true);
    assert_eq!(h.state().globe.brush.mountains_valleys, 1.0);
    assert_eq!(h.state().globe.brush.mountains_variance, 0.5);
    slide_to_end(&mut h, MOUNTAINS_VARIANCE, false);
    assert_eq!(h.state().globe.brush.mountains_variance, 0.0);
    // The brush panel has no area paint: the area cell of the strip has it.
    for name in ["Add", "Subtract"] {
        assert!(row_of(&h, name).is_none(), "{name}");
    }
    // The seed stepper sets the seed of the world, as in the Warp mode.
    type_value(&mut h, "Brush seed", "999");
    assert_eq!(h.state().doc.project.world.seed, 999);
    assert_eq!(h.state().globe.world_seed, 999);
    // The strip has the size and the height.
    assert!(control(&h, STRIP_SIZE).is_some());
    assert!(control(&h, "Strip relief").is_some());
    check_controls(&h, "the Range mode");
    screenshot::save(&mut h, "pad-mountains");
}

#[test]
fn the_mountains_mode_fits_on_the_smallest_ipad() {
    let mut h = pad((1133.0, 744.0));
    let screen = h.state().pad.rects.unwrap().screen;
    open_group(&mut h, ModeGroup::Terrain);
    let menu = h.state().pad.flyouts.rect.unwrap();
    let from = menu.center();
    drag(&mut h, from, from - vec2(0.0, menu.height()), None);
    tap(&mut h, "Mountains");
    let cell = control(&h, vale_app::ui::pad::AREA_PAINT).expect("the area cell");
    assert!(screen.contains_rect(cell), "{cell:?}");
    check_controls(&h, "744 high with the area cell");
    tap(&mut h, "Brush settings");
    // Each row of the panel shows, and the rows below the first ones scroll
    // up. A scroll changes no value.
    let brush = h.state().globe.brush;
    let (_, panel) = h.state().pad.panels[0];
    assert!(screen.contains_rect(panel), "{panel:?}");
    for row in MOUNTAINS_ROWS
        .into_iter()
        .chain(["Brush floor", "Brush ceiling"])
    {
        for _ in 0..4 {
            if row_of(&h, row).is_some_and(|rect| panel.contains_rect(rect)) {
                break;
            }
            let from = control(&h, "Brush size")
                .or_else(|| control(&h, MOUNTAINS_PLATEAU))
                .unwrap()
                .center();
            drag(&mut h, from, from - vec2(4.0, 120.0), None);
        }
        let rect = row_of(&h, row).unwrap_or_else(|| panic!("no control `{row}`"));
        assert!(panel.contains_rect(rect), "{row}: {rect:?} in {panel:?}");
        check_controls(&h, &format!("744 high with the Range panel at {row}"));
    }
    assert_eq!(h.state().globe.brush, brush);
}

/// The rows of the Island mode in the brush panel.
const ISLAND_ROWS: [&str; 6] = [
    "Brush size",
    "Brush strength",
    ISLAND_FIDELITY,
    "Brush seed",
    "Brush erosion",
    "Brush branching",
];

#[test]
fn the_terrain_cell_has_the_island_mode_and_its_settings() {
    use vale_app::ui::pad::icons::Icon;
    let island = (panels::ISLAND, Icon::Island, Mode::Island);
    assert!(ModeGroup::Terrain.modes().contains(&island));
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    assert!(row_of(&h, ISLAND_FIDELITY).is_none());
    choose_mode(&mut h, "Island");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Island)
    );
    assert_eq!(s.pad.brush_faces[1], Some(("Island", Icon::Island)));
    assert_eq!(toggled(&h, TERRAIN), Some(true));
    for row in ISLAND_ROWS {
        assert!(row_of(&h, row).is_some(), "{row}");
    }
    for row in [
        "Brush hardness",
        "Brush flow",
        "Brush land",
        "Brush wind",
        MOUNTAINS_PLATEAU,
        "Apply",
        "Discard",
    ] {
        assert!(row_of(&h, row).is_none(), "{row}");
    }
    // The height goes from 200 to 6,000 m, and the height of the island
    // chain does not change.
    let defaults = BrushSettings::default();
    assert_eq!(h.state().globe.brush.island_height_m, 2500.0);
    slide_to_end(&mut h, "Brush strength", false);
    assert!((h.state().globe.brush.island_height_m - 200.0).abs() < 1e-6);
    slide_to_end(&mut h, "Brush strength", true);
    assert!((h.state().globe.brush.island_height_m - 6000.0).abs() < 1e-6);
    assert_eq!(
        h.state().globe.brush.islands_height_m,
        defaults.islands_height_m
    );
    let label = vale_app::ui::pad::slider_label(Mode::Island, vale_app::strip::Slider::Strength);
    assert_eq!(label, "Height");
    // The fidelity goes from 0 to 100 percent, and it starts at 40 percent.
    assert_eq!(h.state().globe.brush.island_follow, 0.4);
    slide_to_end(&mut h, ISLAND_FIDELITY, true);
    assert_eq!(h.state().globe.brush.island_follow, 1.0);
    slide_to_end(&mut h, ISLAND_FIDELITY, false);
    assert_eq!(h.state().globe.brush.island_follow, 0.0);
    // Add and Subtract are in the area cell of the tool column, not in the
    // panel.
    assert!(control(&h, vale_app::ui::pad::AREA_PAINT).is_some());
    for (name, ..) in vale_app::ui::pad::AREA_PAINTS {
        assert!(row_of(&h, name).is_none(), "{name}");
    }
    // The seed stepper sets the seed of the world.
    type_value(&mut h, "Brush seed", "999");
    assert_eq!(h.state().doc.project.world.seed, 999);
    // The strip has the size and the height.
    assert!(control(&h, STRIP_SIZE).is_some());
    assert!(control(&h, "Strip height").is_some());
    check_controls(&h, "the Island mode");
    screenshot::save(&mut h, "pad-island");
}

#[test]
fn the_terrain_cell_has_the_coastline_mode_and_its_settings() {
    use vale_app::ui::pad::icons::Icon;
    use vale_app::ui::pad::{INLET_DEPTH, INLET_KIND_NAMES, INLET_REACH, INLET_WIDTH};
    let coastline = (panels::COASTLINE, Icon::Coastline, Mode::Coastline);
    assert!(ModeGroup::Terrain.modes().contains(&coastline));
    let mut h = pad(BOARDS[0]);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Coastline");
    let s = h.state();
    assert_eq!(
        (s.globe.tool, s.globe.brush.mode),
        (Tool::Brush, Mode::Coastline)
    );
    assert_eq!(s.pad.brush_faces[1], Some(("Coastline", Icon::Coastline)));
    let rows = [
        "Brush size",
        "Brush hardness",
        "Brush flow",
        "Brush raise",
        "Brush lower",
        "Brush scale",
        "Brush grain",
        "Brush detail",
        "Brush seed",
    ];
    for row in rows.into_iter().chain(INLET_KIND_NAMES) {
        assert!(row_of(&h, row).is_some(), "{row}");
    }
    // The inlet settings show while the inlets are on.
    let inlet_rows = [INLET_WIDTH, INLET_DEPTH, INLET_REACH];
    for row in inlet_rows
        .into_iter()
        .chain(["Brush strength", "Brush ridged"])
    {
        assert!(row_of(&h, row).is_none(), "{row}");
    }
    let label = |slider| vale_app::ui::pad::slider_label(Mode::Coastline, slider);
    use vale_app::strip::Slider;
    assert_eq!(
        (label(Slider::Raise), label(Slider::Lower)),
        ("Land", "Sea")
    );
    // The land goes from 10 to 2,000 m, and the noise of the Noise mode
    // does not change.
    slide_to_end(&mut h, "Brush raise", true);
    assert!((h.state().globe.brush.coast_land_m - 2000.0).abs() < 1e-6);
    let defaults = BrushSettings::default();
    assert_eq!(h.state().globe.brush.noise_raise_m, defaults.noise_raise_m);
    // Fjords give the inlets the defaults of fjords.
    tap(&mut h, INLET_KIND_NAMES[2]);
    let brush = h.state().globe.brush;
    assert_eq!(brush.inlet_kind, vale_terrain::InletKind::Fjord);
    assert_eq!(brush.inlet_depth_m, vale_terrain::FJORD_DEPTH_M);
    for row in inlet_rows {
        assert!(row_of(&h, row).is_some(), "{row}");
    }
    check_controls(&h, "the Coastline mode with fjords");
    screenshot::save(&mut h, "pad-coastline-fjords");
    tap(&mut h, INLET_KIND_NAMES[0]);
    assert_eq!(
        h.state().globe.brush.inlet_kind,
        vale_terrain::InletKind::None
    );
    for row in inlet_rows {
        assert!(row_of(&h, row).is_none(), "{row}");
    }
    // The strip has the size and the scale.
    assert!(control(&h, STRIP_SIZE).is_some());
    assert!(control(&h, "Strip scale").is_some());
    check_controls(&h, "the Coastline mode");
    screenshot::save(&mut h, "pad-coastline");
}

/// Scrolls the brush panel until each row of the Island mode shows in it.
/// A scroll changes no value.
fn island_rows_fit(h: &mut Pad, what: &str) {
    let brush = h.state().globe.brush;
    let panel = h.state().pad.panels[0].1;
    let screen = h.state().pad.rects.unwrap().screen;
    assert!(screen.contains_rect(panel), "{what}: {panel:?}");
    for row in ISLAND_ROWS
        .into_iter()
        .chain(["Brush floor", "Brush ceiling"])
    {
        for _ in 0..6 {
            if row_of(h, row).is_some_and(|rect| panel.contains_rect(rect)) {
                break;
            }
            let from = control(h, "Brush size")
                .or_else(|| control(h, ISLAND_FIDELITY))
                .or_else(|| control(h, "Brush erosion"))
                .unwrap()
                .center();
            drag(h, from, from - vec2(4.0, 120.0), None);
        }
        let rect = row_of(h, row).unwrap_or_else(|| panic!("{what}: no control `{row}`"));
        assert!(
            panel.contains_rect(rect),
            "{what}, {row}: {rect:?} in {panel:?}"
        );
        check_controls(h, &format!("{what} at {row}"));
    }
    assert_eq!(h.state().globe.brush, brush);
}

#[test]
fn the_island_mode_fits_on_the_smallest_ipad_and_on_an_iphone() {
    let mut h = pad((1133.0, 744.0));
    choose_mode(&mut h, "Island");
    assert_eq!(h.state().globe.brush.mode, Mode::Island);
    tap(&mut h, "Brush settings");
    island_rows_fit(&mut h, "744 high with the Island panel");
    let mut h = phone_pad();
    h.state_mut().globe.brush.mode = Mode::Island;
    h.run_steps(2);
    quick_tap(&mut h, "Brush settings");
    pull_sheet(&mut h, Panel::Brush, -300.0);
    island_rows_fit(&mut h, "an iPhone with the Island sheet");
    screenshot::save(&mut h, "pad-island-iphone");
}

#[test]
fn the_area_cell_chooses_the_area_paint_of_the_mountains_the_island_and_the_basin_on_each_board() {
    use vale_app::ui::pad::{AREA_PAINT, AREA_PAINTS};
    let open = |h: &Pad| h.state().pad.flyouts.open == Some(Flyout::AreaPaint);
    let paint = |h: &Pad| h.state().globe.brush.area_paint;
    for size in BOARDS.into_iter().chain([(1133.0, 744.0)]) {
        let mut h = pad(size);
        // The other modes have no area cell.
        assert_eq!(h.state().globe.brush.mode, Mode::Raise);
        assert!(control(&h, AREA_PAINT).is_none(), "{size:?}");
        for (mode, rows) in [(Mode::Basin, 3), (Mode::Island, 2), (Mode::Mountains, 2)] {
            let what = format!("{size:?} {mode:?}");
            h.state_mut().globe.brush.mode = mode;
            h.state_mut().globe.brush.area_paint = AreaPaint::Add;
            h.run_steps(3);
            assert_eq!(toggled(&h, AREA_PAINT), Some(false), "{what}");
            check_controls(&h, &format!("{what}: the area cell"));
            quick_tap(&mut h, AREA_PAINT);
            assert!(open(&h), "{what}");
            let flyout = h.state().pad.flyouts.rect.unwrap();
            for (i, (name, ..)) in AREA_PAINTS.into_iter().enumerate() {
                let row = control(&h, name).filter(|r| flyout.contains_rect(*r));
                assert_eq!(row.is_some(), i < rows, "{what}: {name}");
            }
            check_controls(&h, &format!("{what}: the flyout of the area paint"));
            if size == BOARDS[0] && mode == Mode::Basin {
                screenshot::save(&mut h, "pad-area-paint");
            }
            let last = AREA_PAINTS[rows - 1];
            let at = control(&h, last.0).unwrap().center();
            finger_tap_at(&mut h, at);
            assert_eq!(paint(&h), last.2, "{what}");
            assert!(!open(&h), "{what}");
            assert_eq!(toggled(&h, AREA_PAINT), Some(true), "{what}");
        }
        // The Mountains mode paints River as Add, and its cell shows Add.
        h.state_mut().globe.brush.area_paint = AreaPaint::River;
        h.run_steps(2);
        assert_eq!(toggled(&h, AREA_PAINT), Some(false), "{size:?}");
        // A change of the mode or of the tool closes the flyout.
        quick_tap(&mut h, AREA_PAINT);
        assert!(open(&h), "{size:?}");
        h.state_mut().globe.brush.mode = Mode::Raise;
        h.run_steps(3);
        assert!(!open(&h), "{size:?}");
        assert!(control(&h, AREA_PAINT).is_none(), "{size:?}");
        h.state_mut().globe.brush.mode = Mode::Basin;
        h.run_steps(3);
        quick_tap(&mut h, AREA_PAINT);
        assert!(open(&h), "{size:?}");
        h.state_mut().globe.tool = Tool::Pan;
        h.run_steps(3);
        assert!(!open(&h), "{size:?}");
        assert!(control(&h, AREA_PAINT).is_none(), "{size:?}");
    }
}

#[test]
#[ignore = "gpu"]
fn a_held_mountains_area_has_its_buttons_on_the_canvas() {
    use vale_app::globe::math::lonlat_to_dir;
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state(), (1194.0, 834.0), 2.0, setup);
    h.set_render_every_step(true);
    h.state_mut().add_height();
    h.run_steps(4);
    tap(&mut h, "Brush settings");
    choose_mode(&mut h, "Mountains");
    for _ in 0..2 {
        h.state_mut().globe.pen_down();
        for i in 0..=30 {
            let sample = vale_app::globe::brush::Sample {
                dir: Some(lonlat_to_dir(-15.0 + f64::from(i), 0.0)),
                flow: 0.5,
                radius: 0.05,
            };
            h.state_mut()
                .globe
                .pen_sample(sample, std::time::Instant::now());
            h.step();
        }
        h.state_mut().globe.pen_up();
        for _ in 0..400 {
            h.step();
            if h.state().globe.held_idle() {
                break;
            }
        }
        h.run_steps(4);
        assert_eq!(h.state().globe.holding(), Some(Mode::Mountains));
    }
    screenshot::save(&mut h, "pad-held-mountains");
    // The buttons are on the canvas, beside the open panel.
    let (_, panel) = h.state().pad.panels[0];
    for name in [panels::APPLY, panels::DISCARD] {
        let rect = control(&h, name).unwrap();
        assert!(!panel.intersects(rect), "{name}: {rect:?}");
    }
    // The pill above the buttons shows the peak of the held area.
    let peak = panels::peak_text(h.state().globe.held_peak_m().unwrap());
    let pill = h.get_by_label(&peak).rect();
    let apply = control(&h, panels::APPLY).unwrap();
    assert!(
        !panel.intersects(pill) && pill.bottom() < apply.top(),
        "{pill:?}"
    );
    check_controls(&h, "a held range area");
    // Undo takes back the last stroke, and Redo paints it again. The area
    // stays held.
    let wait = |h: &mut Pad| {
        for _ in 0..400 {
            h.step();
            if h.state().globe.held_idle() {
                break;
            }
        }
        h.run_steps(2);
    };
    assert!(!disabled(&h, "Undo") && disabled(&h, "Redo"));
    tap(&mut h, "Undo");
    wait(&mut h);
    assert_eq!(h.state().globe.holding(), Some(Mode::Mountains));
    assert!(!disabled(&h, "Undo") && !disabled(&h, "Redo"));
    tap(&mut h, "Redo");
    wait(&mut h);
    assert_eq!(h.state().globe.holding(), Some(Mode::Mountains));
    assert!(disabled(&h, "Redo"));
    tap(&mut h, panels::APPLY);
    for _ in 0..400 {
        h.step();
        if !h.state().globe.busy() {
            break;
        }
    }
    assert!(h.state().globe.holding().is_none());
    assert!(h.state().globe.can_undo());
}

/// Pictures of the card of a band: one band with the line off, with the
/// picker page of the fill, with the line colored from the fill, with a
/// custom line color and its picker page, and two bands.
#[test]
fn manual_band_card_pictures() {
    use vale_app::ui::pad::raster::{CUSTOM, FILL_COLOR, FROM_FILL, LINE, LINE_COLOR};
    for size in [BOARDS[0], BOARDS[1]] {
        let tag = format!("{}x{}", size.0, size.1);
        let mut h = painted_pad(size);
        open_height(&mut h);
        open_stops(&mut h);
        let sea = h.state().globe.map.bands.sea().unwrap();
        let index = sea + 2;
        show_stop(&mut h, index);
        tap_handle(&mut h, index);
        screenshot::save(&mut h, &format!("band-card-off-{tag}"));
        tap(&mut h, FILL_COLOR);
        screenshot::save(&mut h, &format!("band-card-fill-{tag}"));
        close_picker(&mut h);
        tap(&mut h, LINE);
        tap(&mut h, FROM_FILL);
        screenshot::save(&mut h, &format!("band-card-from-fill-{tag}"));
        tap(&mut h, CUSTOM);
        screenshot::save(&mut h, &format!("band-card-custom-{tag}"));
        tap(&mut h, LINE_COLOR);
        screenshot::save(&mut h, &format!("band-card-line-{tag}"));
        swipe_band(&mut h, index + 1);
        screenshot::save(&mut h, &format!("band-card-two-{tag}"));
    }
}

/// Pictures of the picker of the shade color of the hillshade: beside the
/// dock on an iPad, and as a page of the sheet on a phone.
#[test]
fn manual_color_picker_pictures() {
    use raster::HILLSHADE_COLOR;
    for size in [BOARDS[0], BOARDS[1], BOARDS[3]] {
        let tag = format!("{}x{}", size.0, size.1);
        let (mut h, _) = hillshade_page(size);
        scroll_to(&mut h, HILLSHADE_COLOR);
        tap(&mut h, HILLSHADE_COLOR);
        screenshot::save(&mut h, &format!("color-picker-{tag}"));
    }
}
