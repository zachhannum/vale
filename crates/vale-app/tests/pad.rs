//! The iPad layout of the world workspace. Each part of the layout has its own
//! file in `tests/pad`.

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
    ADD_HEIGHT, ADD_LAYER, CLEAR_PATH, DESELECT, EXPORT_LAYER, GRATICULE, IMPORT_HEIGHTMAP,
    ISLAND_FIDELITY, LAYER_NAME, LINE, LayerRef, MEASURE, MOUNTAINS_BASINS, MOUNTAINS_DIVIDE,
    MOUNTAINS_PLATEAU, MOUNTAINS_ROCK, MOUNTAINS_VALLEYS, MOUNTAINS_VARIANCE, ModeGroup,
    NEW_GEOJSON, NEW_HEIGHTMAP, NEW_IMAGE, NEW_RASTER, OPACITY, PANELS, POLYGON, PROJECTION, Page,
    Panel, RECENTER, RESET, SCULPT, SMOOTHING, SNAP, SNAP_DISTANCE, SNAPPING, TERRAIN,
    TERRAIN_BALANCE, TERRAIN_FIT, TERRAIN_FIT_SWITCH, TOOLBOX, VECTOR, VIEW, VIEWS,
    WORLD_PROPERTIES, WORLDS, WORLDS_ROW, brush_size_text, collection::collection_row, panels_menu,
    readout_line, readout_text, theme,
};
use vale_app::ui::raster_export_form;
use vale_app::ui::raster_form::{self, PRESETS, RasterForm, face_size_name};
use vale_app::ui::select;
use vale_app::ui::table::SHOW_IN_TABLE;
use vale_app::ui::world_form::{CREATE, FormMode, NAME, NEW_WORLD, RADIUS_SLIDER, WorldForm};
use vale_app::ui::{
    Action, AppState, FontTarget, Layout, RampApply, Screen, Workspace, draw, panels,
};
use vale_app::world::{radius_fraction, three_significant};
use vale_store::{GeometryKind, Hillshade, LayerKind, RasterDisplay, RasterId, Units, World};
use vale_terrain::{Elevation, FarSide, Mode, Rain, TrenchMargin, TrenchSide};

mod pad {
    mod android;
    mod back_key;
    mod brush_panel;
    mod collections;
    mod compile_cards;
    mod dock;
    mod drawing;
    mod editing;
    mod effects;
    mod export;
    mod eyedropper;
    mod fit;
    mod glass;
    mod hillshade;
    mod import;
    mod labels;
    mod layers;
    mod maps;
    mod mask;
    mod measure;
    mod pencil;
    mod phone;
    mod picker;
    mod points;
    mod ramps;
    mod raster_form;
    mod rock;
    mod rules;
    mod screens;
    mod section;
    mod select;
    mod settings;
    mod snap;
    mod stops;
    mod symbols;
    mod terrain_modes;
    mod tool_strip;
    mod toolbox;
    mod undo;
    mod view;
    mod worlds;
}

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

/// The open list that holds the brush modes: the submenu of the open
/// section, or else the flyout.
fn menu_of(h: &Pad) -> Rect {
    let flyouts = &h.state().pad.flyouts;
    flyouts.sub_rect.or(flyouts.rect).unwrap()
}

/// Opens the section of the open flyout of a brush cell that has the mode
/// with this name.
fn show_section(h: &mut Pad, name: &str) {
    let group = group_of(name);
    let index = group.modes().iter().position(|(mode, ..)| *mode == name);
    let Some(&(_, section, ..)) = group.sections().get(group.section_of(index.unwrap())) else {
        return;
    };
    if control(h, name).is_none() {
        quick_tap(h, section);
    }
}

/// Chooses a brush mode in the flyout of its group. The flyout scrolls to
/// a row below its bottom.
fn choose_mode(h: &mut Pad, name: &str) {
    open_group(h, group_of(name));
    show_section(h, name);
    scroll_flyout_to(h, name);
    tap(h, name);
}

/// Scrolls the open flyout to its last rows if the row `name` is not
/// visible, and then to its first rows if it is still not visible.
fn scroll_flyout_to(h: &mut Pad, name: &str) {
    let menu = menu_of(h);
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

/// Makes sure that a finger can hit each control of the frame.
fn check_controls(h: &Pad, what: &str) {
    let rects = h.state().pad.rects.unwrap();
    let screen = rects.screen;
    let controls = &h.state().pad.controls;
    // A sheet at half or full height covers the rows of the tool strip.
    let least = if rects.row && rects.sheet.is_some() && rects.tool_cells == 0 {
        3
    } else if h.state().raster_export_form.is_some() {
        // The rows of the form scroll on a short screen.
        5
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
    let in_list = h.state().pad.view_list_rect.is_some();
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
                        || vale_app::ui::pad::TERRAIN_SECTIONS
                            .iter()
                            .any(|s| s.1 == name)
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
                use vale_app::ui::pad::{OVERLAY_SETTINGS, ROCK_OVERLAY};
                let rock = name == ROCK_OVERLAY || name == OVERLAY_SETTINGS;
                let view = in_view && (rock || view_rows().contains(&name));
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

/// The raster layer of the readout.
fn shown(h: &Pad) -> Option<vale_store::RasterId> {
    h.state().shown_raster().map(|raster| raster.id)
}

/// Taps the off cell `name`, and returns the reason that it shows.
fn why_off(h: &mut Pad, name: &str) -> String {
    assert!(disabled(h, name), "{name} is on");
    assert!(control(h, name).is_none(), "{name} takes a tap");
    let at = h.get_by_label(name).rect().center();
    finger_tap(h, at);
    let card = h.state().pad.flyouts.tip_rect.expect("no reason");
    let texts = painted_texts(h).into_iter();
    let reasons: Vec<String> = texts
        .filter(|t| card.contains_rect(t.1))
        .map(|t| t.0)
        .collect();
    assert_eq!(reasons.len(), 1, "{name}: {reasons:?}");
    reasons[0].clone()
}

fn rain() -> vale_app::ui::RasterSpec {
    vale_app::ui::RasterSpec {
        name: "Rain".to_string(),
        unit: "mm".to_string(),
        min: 0.0,
        max: 4000.0,
        face_size: 256,
        rock_cell: None,
    }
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

fn layer_names(h: &Pad) -> Vec<String> {
    let layers = h.state().doc.project.layers();
    layers.iter().map(|l| l.name.clone()).collect()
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

/// A sideways drag of a finger on the row of a layer, from near the right
/// end of its body.
fn swipe(h: &mut Pad, name: &str, dx: f32) {
    let body = control(h, &format!("Layer {name}")).unwrap_or_else(|| panic!("no row {name}"));
    let from = body.right_center() - vec2(10.0, 0.0);
    drag(h, from, from + vec2(dx, 0.0), None);
}

/// Writes a 16-bit greyscale PNG with a slope from west to east.
fn heightmap_file(name: &str, width: u32, height: u32) -> std::path::PathBuf {
    // Each call has a folder of its own, so a test does not read a file
    // that another test writes.
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/app/test-import");
    let dir = dir.join(call.to_string());
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let level = |x: u32, _| image::Luma([(x * 65535 / width) as u16]);
    let image = image::ImageBuffer::<image::Luma<u16>, _>::from_fn(width, height, level);
    image.save(&path).unwrap();
    path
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
    scroll_to_control(&mut h, EXPORT_LAYER);
    h
}

/// The card of the layer export form.
fn layer_export_card(h: &Pad) -> Rect {
    let id = egui::Id::new(raster_export_form::CARD);
    h.ctx
        .memory(|m| m.area_rect(id))
        .expect("the card of the form")
}

/// Scrolls the layer export form until the control `name` is in its card.
fn scroll_form_to(h: &mut Pad, name: &str) {
    for down in [true, false] {
        for _ in 0..12 {
            let card = layer_export_card(h);
            let body = card.shrink2(vec2(0.0, 10.0));
            let body = Rect::from_min_max(pos2(body.left(), body.top() + 60.0), body.max);
            // The controls of the bar do not scroll.
            let bar = |r: Rect| card.contains_rect(r) && r.bottom() <= body.top();
            if control(h, name).is_some_and(|r| body.contains_rect(r) || bar(r)) {
                return;
            }
            let x = card.left() + 6.0;
            let (from, to) = match down {
                true => (body.bottom() - 20.0, body.bottom() - 220.0),
                false => (body.top() + 20.0, body.top() + 220.0),
            };
            drag(h, pos2(x, from), pos2(x, to), None);
        }
    }
    panic!("no control `{name}` in the form");
}

/// Taps the control `name` of the layer export form.
fn tap_form(h: &mut Pad, name: &str) {
    scroll_form_to(h, name);
    tap(h, name);
}

/// The height pad with the layer export form open, in a world named Terra.
fn layer_export_pad(size: (f32, f32)) -> Pad {
    let mut h = height_pad(size);
    h.state_mut().doc.project.world.name = "Terra".to_string();
    tap(&mut h, EXPORT_LAYER);
    assert!(h.state().raster_export_form.is_some(), "{size:?}");
    h.run_steps(2);
    h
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

/// The label of the cell of a group.
fn face(h: &Pad, group: ModeGroup) -> &'static str {
    let i = ModeGroup::ALL.iter().position(|g| *g == group).unwrap();
    h.state().pad.brush_faces[i].unwrap().0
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

/// Whether the switch with this name is on.
fn switch_is_on(h: &Pad, name: &str) -> bool {
    let switch = h.get_by_label(name);
    switch.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
}

/// One test at a time makes a wgpu device.
fn one_gpu_test() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The layout on the wgpu renderer, with a height layer that the pen paints.
fn gpu_pad(size: (f32, f32)) -> Pad {
    gpu_pad_at(size, 1.0)
}

/// `gpu_pad` with `scale` pixels per point.
fn gpu_pad_at(size: (f32, f32), scale: f64) -> Pad {
    let mut state = state();
    state.globe.set_face_size(256);
    state.add_height();
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let size = (f64::from(size.0), f64::from(size.1));
    let mut h = headless::ui_harness(state, size, scale, setup);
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

fn mean(row: &[i32]) -> i32 {
    row.iter().sum::<i32>() / row.len() as i32
}

/// The row of the layer `name` in the Layers panel, in a collection or not.
fn layer_row(h: &Pad, name: &str) -> Option<Rect> {
    let (top, inside) = (format!("Layer {name}"), format!("Layer {name} in "));
    let controls = &h.state().pad.controls;
    let found = controls
        .iter()
        .find(|c| c.name == top || c.name.starts_with(&inside));
    found.map(|c| c.rect)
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

/// The size of an iPhone 16 in portrait and in landscape, and its safe area:
/// the bands at the top, the right, the bottom, and the left.
const IPHONES: [((f64, f64), [f32; 4]); 2] = [
    ((393.0, 852.0), [59.0, 0.0, 34.0, 0.0]),
    ((852.0, 393.0), [0.0, 59.0, 21.0, 59.0]),
];

/// The screens of iPhone Duo in each pose, and their safe areas: the bands at
/// the top, the right, the bottom, and the left. The app hides the status
/// bar, so only the home indicator has a band.
const DUO: [(&str, (f64, f64), [f32; 4]); 4] = [
    ("outer-portrait", (466.0, 678.0), [0.0, 0.0, 34.0, 0.0]),
    ("outer-landscape", (678.0, 466.0), [0.0, 0.0, 34.0, 0.0]),
    ("inner-portrait", (669.0, 951.0), [0.0, 0.0, 34.0, 0.0]),
    ("inner-landscape", (951.0, 669.0), [0.0, 0.0, 34.0, 0.0]),
];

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

/// Opens the page of an effect of the open raster layer with a tap on its
/// row in the Effects section.
fn open_effect(h: &mut Pad, name: &str, page: Page) {
    scroll_to(h, name);
    tap(h, name);
    assert_eq!(h.state().pad.page, Some(page), "{name}");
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

/// The middle of the color cell of the row of a band.
fn cell(h: &Pad, index: usize) -> Pos2 {
    h.get_by_label(&cell_name(index)).rect().center()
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

/// Scrolls the Brush panel until a control or its value field is inside it,
/// with drags on the margin at the left of the rows: first down to the last
/// row, and then up to the first row.
fn scroll_brush_to(h: &mut Pad, name: &str) {
    for step in 0..16 {
        let card = panel(h, Panel::Brush).unwrap();
        let inside = |rect: Rect| card.contains_rect(rect);
        if row_of(h, name).is_some_and(inside) {
            return;
        }
        let up = if step < 8 { 120.0 } else { -120.0 };
        let from = pos2(card.left() + 6.0, card.bottom() - 120.0 + up / 2.0);
        let from = clear_of_handle(h, from);
        drag(h, from, from - vec2(0.0, up), None);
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

/// The snap targets of the layer `layer` in the layer `target`.
fn snap_types(h: &Pad, layer: vale_store::LayerId, target: vale_store::LayerId) -> [bool; 3] {
    let targets = h.state().doc.project.snap_targets(layer);
    let types = targets
        .iter()
        .find(|(id, _)| *id == target)
        .map(|(_, t)| *t);
    types.map_or([false; 3], |t| [t.vertices, t.edges, t.stops])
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

/// A swipe to the left on the row `name`, from near its top right corner,
/// that opens the buttons behind it. The top of a group card is its head.
fn swipe_left_from_top(h: &mut Pad, name: &str) {
    scroll_to_control(h, name);
    let rect = control(h, name).unwrap_or_else(|| panic!("no control `{name}`"));
    let from = rect.right_top() + vec2(-10.0, (rect.height() / 2.0).min(26.0));
    drag(h, from, from - vec2(120.0, 0.0), None);
}

/// The text of the filter of the first rule of a layer.
fn filter_text(h: &Pad, id: vale_store::LayerId) -> Option<String> {
    let rule = rules(h, id)[0].clone();
    rule.filter.source().map(|s| s.text().to_owned())
}

/// The test symbols that the symbol tests add to the project.
const TEST_SYMBOLS: [&str; 5] = ["city", "pine", "castle", "tree", "mountain"];

/// Adds the test symbols to the project of the harness.
fn add_test_symbols(h: &mut Pad) {
    common::add_symbols(&mut h.state_mut().doc, &TEST_SYMBOLS);
    h.run_steps(2);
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

/// Chooses Split in the list of the Vector cell.
fn choose_split(h: &mut Pad) {
    use vale_app::ui::pad::SPLIT;
    hold_cell(h, VECTOR);
    tap(h, SPLIT);
    assert_eq!(h.state().globe.tool, Tool::Split);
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

/// The layout of an iPhone 16 in portrait, with a height layer.
fn phone_pad() -> Pad {
    let ((w, h), safe) = IPHONES[0];
    safe_pad((w as f32, h as f32), safe)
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

/// A touch of finger `id` in the next frame, with the force that the Android
/// build gives a finger: none, as on iOS. The first finger is also the
/// pointer. The events of one frame stay in that frame.
fn finger(h: &mut Pad, id: u64, phase: egui::TouchPhase, pos: Pos2) {
    let force = winit::android_input::touch_force(false, 0.8).map(|f| f.normalized() as f32);
    let events = &mut h.input_mut().events;
    events.push(egui::Event::Touch {
        device_id: egui::TouchDeviceId(0),
        id: egui::TouchId(id),
        phase,
        pos,
        force,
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

fn folded(h: &Pad) -> Vec<bool> {
    let panes = &h.state().pad.docks.world.panes;
    panes.iter().map(|p| p.folded).collect()
}

/// A drag of a finger on the header control `name` by `by`.
fn drag_header(h: &mut Pad, name: &str, by: egui::Vec2) {
    let from = control(h, name)
        .unwrap_or_else(|| panic!("no control `{name}`"))
        .center();
    drag(h, from, from + by, None);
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

/// Opens the Toolbox panel and the page of "Polygonize".
fn open_polygonize(h: &mut Pad) {
    use vale_app::ui::polygonize::POLYGONIZE;
    h.state_mut().pad.open(Panel::Toolbox);
    h.run_steps(2);
    tap(h, POLYGONIZE);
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

/// Checks a collection, or clears its check, with the popover.
fn toggle_collection(h: &mut Pad, name: &str) {
    open_collection_menu(h);
    tap(h, &collection_row(name));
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

fn undo_step(h: &mut Pad) {
    step_and_save(h, false);
    h.state_mut().undo();
    h.run_steps(2);
}

fn redo_step(h: &mut Pad) {
    h.state_mut().redo();
    h.run_steps(2);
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

/// Opens the range page of the height layer, with the segmented control
/// of its modes.
fn open_range(h: &mut Pad) {
    use vale_app::ui::pad::height_range::RANGE;
    open_height(h);
    scroll_to(h, RANGE);
    tap(h, RANGE);
    h.run_steps(3);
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

/// Draws an island chain and checks that its erosion waits.
fn island_chain_waits(h: &mut Pad) {
    use vale_app::globe::Finish;
    hotspot_pen_line(h);
    h.run_steps(3);
    let globe = &h.state().globe;
    assert_eq!(globe.finishing(), Some(Finish::Eroding));
    assert!(globe.can_cancel_finish());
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

/// A world with a painted Height layer of a small heightmap, and the fit
/// of an imported slope from black in the west to white in the east.
fn fit_pad(size: (f32, f32)) -> (Pad, RasterId) {
    let path = heightmap_file("pad-fit.png", 256, 128);
    let mut h = empty_pad(size);
    h.state_mut().globe.set_face_size(64);
    h.state_mut().add_height();
    let level = Elevation::default().level(100.0);
    h.state_mut().globe.map.set(0, 0, 0, level);
    h.run_steps(2);
    h.state_mut().run_action(Action::ImportHeightmap(path));
    h.run_steps(3);
    let id = h.state().height_fit.as_ref().expect("the fit").raster;
    (h, id)
}

/// The input of the open fit.
fn fit_input(h: &Pad) -> vale_app::globe::level_fit::FitInput {
    h.state().height_fit.as_ref().expect("the fit").fit.input
}

/// The card of the fit.
fn fit_card(h: &Pad) -> Rect {
    h.state().pad.fit_card.expect("the card of the fit")
}

/// Scrolls the card of the fit until the control `name` is inside it.
fn fit_scroll_to(h: &mut Pad, name: &str) {
    for _ in 0..8 {
        let card = fit_card(h);
        let inside = |r: Rect| card.shrink2(vec2(0.0, 30.0)).contains_rect(r);
        if control(h, name).is_some_and(inside) {
            return;
        }
        let from = pos2(card.left() + 6.0, card.bottom() - 30.0);
        drag(
            h,
            from,
            from - vec2(0.0, (card.height() / 2.0).min(200.0)),
            None,
        );
    }
}

/// A tap on a control of the card of the fit.
fn fit_tap(h: &mut Pad, name: &str) {
    fit_scroll_to(h, name);
    quick_tap(h, name);
}

/// A place on the globe that no panel and no card covers.
fn globe_spot(h: &Pad) -> Pos2 {
    let rect = h.state().globe.rect;
    let mut at = rect.center();
    let card = h.state().pad.fit_card;
    for panel in h.state().pad.panels.iter().map(|(_, r)| *r).chain(card) {
        if panel.contains(at) && panel.width() > rect.width() * 0.6 {
            // A card at the bottom of a compact screen.
            at.y = panel.top() - 24.0;
        } else if panel.contains(at) {
            at.x = panel.left() - 80.0;
        }
    }
    assert!(h.state().globe.unproject(at).is_some(), "{at:?}");
    at
}
