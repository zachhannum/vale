//! Tool bar, left panel, and status bar.

use eframe::egui;
use vale_sphere::{ProjectionKind, ProjectionSpec};
use vale_store::{CollectionId, GeometryKind, LayerId, MapId, World};

use super::export_form::{self, ExportForm};
use super::number;
use super::pad::PAN;
use super::pad::atlas::{
    EXIT_FRAME, LAYOUT_GRID, MAPS, MOVE, NEXT_PAGE, NO_FRAMES, PREVIOUS_PAGE, SNAP_TO_LAYOUT,
    page_title,
};
use super::pad::manage::{self, MANAGE_COLLECTIONS, ManagePage};
use super::pad::rock_set;
use super::raster_form::RasterForm;
use super::world_form::{self, WorldForm};
use super::{
    Action, AppState, LayerRef, SaveMark, Workspace, atlas, elevation, orient, pad, polygonize,
    select, taper,
};
use vale_terrain::{
    CoastPreset, FOLDS_TAPER_LENGTH, FarSide, InletKind, Mode, ROCK_LAYER_M, ROCK_SET_LAYERS,
    TRENCH_DIP_DEG, TrenchMargin,
};

use crate::globe::brush::{
    ABYSSAL_RATE_MM, AreaPaint, BASIN_AGE, BASIN_DENSITY, BASIN_DEPOSITION, BASIN_LAKES,
    BASIN_RIVER_CUT, BRANCHING, BrushSettings, CHANNEL_HELP, CHANNEL_KM, COAST_KM, COAST_WIDTH_KM,
    COMPRESS_CURVE_LIMITS, COMPRESS_FEATHER_LIMITS, COMPRESS_TARGET_LIMITS, CoastSides, DEPOSITION,
    EROSION, FLATTEN_RATE, FLOODPLAIN_WIDTH_KM, FLOOR_AGE_MYR, FLOW, FOLDS_SKEW, FOLDS_UNEVEN,
    HILL_BEND, HILL_LENGTH, HILL_SCALE, HOTSPOT_CHAIN_AGE, HOTSPOT_SPACING_LIMITS, HOTSPOT_SPEED,
    INLET_WIDTH_KM, IRREGULARITY, LAND_ROUGHNESS_LIMITS, LAND_SHELF_NOISE_LIMITS, NOISE_GRAIN,
    OPACITY as BRUSH_OPACITY, RIDGE_HILLS, RIDGE_MAGMA, RIDGE_OFFSET_KM, RIDGE_SEGMENT_KM,
    RIDGE_SPREAD_MM, RIVER_BENDS, RIVER_SIZE, SCALE_KM, SCARP_DROP, SCARP_STEP_COUNT, SCARP_WIDTH,
    SEAMOUNT_DENSITY, SEED, SHAPE, TALUS_DEG, TERRACE_STEP_M, TILT_ANGLES, TRENCH_BEND,
    TRENCH_DEPTH_M, TRENCH_GAP_KM, WARP_KM, range_spacing_limits, shape_text,
};
use crate::globe::combine::PolygonMode;
use crate::globe::preview::RockLook;
use crate::globe::sweep;
use crate::globe::{Globe, Tool, WorldView, rivers, snap, stats, stroke_test, zoom_test};
use crate::projects;
use crate::rock_sets::{self, RockSetRef};
use crate::ui::pad::{DELETE_VERTEX, DESELECT, MOVE_SHARED, SMOOTH_VERTICES, vector_tools};
use crate::world::{self, three_significant};

/// The name of the ocean ridge mode of the brush.
pub const OCEAN_RIDGE: &str = "Ocean ridge";
/// The name of the range mode of the brush.
pub const RANGE: &str = "Range";
/// The name of the folds mode of the brush.
pub const FOLDS: &str = "Folds";
/// The label of the fold height of the folds mode.
pub const FOLD_HEIGHT: &str = "Fold height";
/// The name of the basin mode of the brush.
pub const BASIN: &str = "Basin";
/// The name of the seamounts mode of the brush.
pub const SEAMOUNTS: &str = "Seamounts";
/// The name of the abyssal hills mode of the brush.
pub const ABYSSAL_HILLS: &str = "Abyssal hills";
/// The name of the margin mode of the brush.
pub const MARGIN: &str = "Margin";
/// The name of the trench mode of the brush.
pub const TRENCH: &str = "Trench";
/// The hint of the trench mode.
pub const TRENCH_HINT: &str = "Draw the axis of the trench.";
/// The button that moves the overriding plate of the trench mode to the
/// other side of the line, and the setting of the kind of its margin, with
/// the names of its choices.
pub const FLIP_SIDE: &str = "Flip side";
pub const TRENCH_MARGIN: &str = "Margin";
pub const TRENCH_MARGINS: [(TrenchMargin, &str); 2] = [
    (TrenchMargin::Accretionary, "Accretionary"),
    (TrenchMargin::Eroding, "Eroding"),
];
/// The setting of the ground on the far side of the back-arc basin of the
/// trench mode, with the names of its choices.
pub const TRENCH_FAR_SIDE: &str = "Far side";
pub const TRENCH_FAR_SIDES: [(FarSide, &str); 2] = [
    (FarSide::RemnantArc, "Remnant arc"),
    (FarSide::Continent, "Continent"),
];
/// The hint of the margin mode.
pub const MARGIN_HINT: &str = "Paint over a rough shelf.";
/// The name of the hotspot track mode of the brush.
pub const HOTSPOT: &str = "Hotspot track";
/// The name of the island chain mode of the brush.
pub const ISLAND_CHAIN: &str = "Island chain";
/// The name of the plateau mode of the brush.
pub const PLATEAU: &str = "Plateau";
pub const ROCK_INFLUENCE: &str = "Rock influence";
/// The name of the scarp mode of the brush.
pub const SCARP: &str = "Scarp";
/// The name of the mountains mode of the brush.
pub const MOUNTAINS: &str = "Mountains";
/// The buttons of the tool bar that choose the area paint of the Mountains
/// mode, the Island mode, the Compress mode, the Tilt mode, the Land mode, and the Basin
/// mode. All but the Basin mode have the first two.
pub const AREA_PAINTS: [(AreaPaint, &str); 3] = [
    (AreaPaint::Add, "Add"),
    (AreaPaint::Subtract, "Subtract"),
    (AreaPaint::River, "River"),
];
/// The name of the island mode of the brush, and its setting of how
/// closely the coast follows the paint.
pub const ISLAND: &str = "Island";
pub const ISLAND_FIDELITY: &str = "Fidelity";
/// The name of the compress mode of the brush, and of its settings.
pub const COMPRESS: &str = "Compress";
pub const COMPRESS_TARGET: &str = "Target";
pub const COMPRESS_CURVE: &str = "Curve";
pub const COMPRESS_FEATHER: &str = "Feather";
/// The name of the tilt mode of the brush, and of the direction in which its
/// layers go down.
pub const TILT: &str = "Tilt";
pub const TILT_DIRECTION: &str = "Direction";
/// The name of the land mode of the brush, and of its settings.
pub const LAND: &str = "Land";
pub const ROUGHNESS: &str = "Roughness";
pub const SHELF_NOISE: &str = "Shelf noise";
/// The name of the coastline mode of the brush, and of its inlets.
pub const COASTLINE: &str = "Coastline";
pub const INLETS: &str = "Inlets";
pub const INLET_KINDS: [(InletKind, &str); 3] = [
    (InletKind::None, "None"),
    (InletKind::Ria, "Rias"),
    (InletKind::Fjord, "Fjords"),
];
/// The profile of the coastline mode, its sides, and its presets.
pub const PROFILE: &str = "Profile";
pub const COAST_SIDES: [(CoastSides, &str); 3] = [
    (CoastSides::Both, "Both"),
    (CoastSides::Land, "Land"),
    (CoastSides::Sea, "Sea"),
];
pub const COAST_PRESETS: [(CoastPreset, &str); 3] = [
    (CoastPreset::Beach, "Beach"),
    (CoastPreset::Cliffs, "Cliffs"),
    (CoastPreset::Shelf, "Shelf"),
];
/// The settings of the land and of the sea of the profile.
pub const COAST_SIZES: [&str; 4] = ["Land width", "Land height", "Sea width", "Sea depth"];
/// The hint of the scarp mode.
pub const SCARP_HINT: &str = "The ground on the right of the stroke drops.";
/// The label of the switch of the slide scars of the scarp mode.
pub const SLIDE_SCARS: &str = "Slide scars";
/// The hint of the hotspot track mode.
pub const HOTSPOT_HINT: &str = "Draw the track toward the hotspot.";
/// The hint of the island chain mode.
pub const ISLAND_CHAIN_HINT: &str = "Draw the line of the chain.";
/// The hint of the ocean ridge mode.
pub const RIDGE_HINT: &str = "Draw the center line of the ridge.";
/// The hint of a held ocean ridge.
pub const HELD_HINT: &str = "Draw a fracture zone across the ridge, or apply.";
/// The buttons on the canvas that end a held ocean ridge or basin.
pub const APPLY: &str = "Apply";
pub const DISCARD: &str = "Discard";
/// The state of a held stroke on the canvas, while it follows a change of
/// the settings and after.
pub const UPDATING: &str = "Updating…";
pub const READY: &str = "Ready";

/// The highest elevation of a held mountains area, in meters.
pub fn peak_text(meters: f64) -> String {
    format!("Peak {meters:.0} m")
}
/// The state on the canvas of a stroke that works after the pen goes up.
pub const DRAWING: &str = "Drawing…";
pub const ERODING: &str = "Eroding…";
pub const FINISHING: &str = "Finishing…";
/// The state on the canvas while the layers of a world that opened come
/// from the file.
pub const LOADING_LAYERS: &str = "Loading layers…";
/// The cards on the canvas while the shaders are not ready.
pub const COMPILING_GLOBE: &str = "Compiling globe shaders";
pub const GLOBE_FAILED: &str = "Could not compile globe shaders";
pub const COMPILING_BRUSH: &str = "Compiling brush shaders";
pub const BRUSH_FAILED: &str = "Could not compile brush shaders";
/// The text of a stroke that did not start because the list of the types of
/// rock is full.
pub const ROCK_FULL: &str = "This layer has no room for more types of rock";
/// The button on the canvas that stops an island chain before it is done.
pub const CANCEL_FINISH: &str = "Cancel";

/// The button of the tool bar that opens the properties of the world.
pub const WORLD_BUTTON: &str = "World…";
pub use super::raster_export_form::EXPORT_LAYER;
/// The button of the line tool.
pub const LINE_TOOL: &str = "Line";
/// The button of the polygon tool.
pub const POLYGON_TOOL: &str = "Polygon";
pub const POLYGON_BRUSH_TOOL: &str = "Polygon brush";
/// The slider of the radius of the Polygon brush, in points.
pub const BRUSH_SIZE: &str = "Size";
/// The button of the point tool.
pub const POINT_TOOL: &str = "Point";
/// The button of the Measure tool.
pub const MEASURE_TOOL: &str = "Measure";
/// The button of the Atlas tool bar that chooses the Frame tool. Its text
/// is "Frame", as the text of the Frame tab.
pub const FRAME_TOOL: &str = "Frame tool";
/// The button of the Atlas tool bar that chooses the Vertex tool.
pub const VERTEX_TOOL: &str = "Vertex";
/// The slider of the smoothing of the line tool.
pub const SMOOTHING: &str = "Smoothing";
/// The check box of the terrain fit of the line tool.
pub const TERRAIN_FIT: &str = "Terrain fit";
/// The switch that makes a stroke from an outline reshape the feature.
pub const RESHAPE: &str = "Reshape";
/// The check box that makes a reshape of a polygon also reshape the
/// polygons that share its border.
pub const SHARED_BORDERS: &str = "Shared borders";
/// The slider of the balance between the sketch and the terrain.
pub const BALANCE: &str = "Balance";
/// The check box that turns all snapping on and off.
pub const SNAP: &str = "Snap";
/// The menu of the snap targets and the snap distance.
pub const SNAP_OPTIONS: &str = "Snap options";
pub const SNAP_DISTANCE: &str = "Snap distance";

/// The buttons of the area paint, while the brush paints an area. A mode
/// with no rivers paints River as Add.
fn area_buttons(ui: &mut egui::Ui, globe: &mut Globe) {
    let paints = match globe.brush.mode {
        _ if !globe.brushing() => return,
        Mode::Mountains | Mode::Island | Mode::Compress | Mode::Tilt | Mode::Land => {
            &AREA_PAINTS[..2]
        }
        Mode::Basin => &AREA_PAINTS[..],
        _ => return,
    };
    let paint = &mut globe.brush.area_paint;
    let current = paints
        .iter()
        .find(|p| p.0 == *paint)
        .map_or(AreaPaint::Add, |p| p.0);
    for &(choice, name) in paints {
        if ui.selectable_label(current == choice, name).clicked() {
            *paint = choice;
        }
    }
}

pub fn toolbar(ui: &mut egui::Ui, state: &mut AppState) {
    egui::Panel::top("toolbar").show(ui, |ui| {
        // In a narrow window, the buttons go to a second row.
        ui.horizontal_wrapped(|ui| {
            ui.strong("Vale");
            ui.separator();
            if state.projects.any() {
                file_menu(ui, state);
                save_mark(ui, state);
                ui.separator();
            }
            ui.selectable_value(&mut state.workspace, Workspace::Globe, "Globe");
            ui.selectable_value(&mut state.workspace, Workspace::Atlas, "Atlas");
            ui.separator();
            if ui.button(world_form::NEW_WORLD).clicked() {
                state.world_form = Some(WorldForm::new_world());
            }
            if ui.button(WORLD_BUTTON).clicked() {
                let form = WorldForm::properties(&state.doc.project.world);
                state.world_form = Some(form);
            }
            if state.workspace == Workspace::Atlas {
                ui.separator();
                super::atlas::clip::edit_menu(ui, state);
            }
            if state.workspace == Workspace::Globe {
                ui.separator();
                select::edit_menu(ui, state);
                select::view_menu(ui, state);
                ui.separator();
                // With no layer for the tool, the tool is Pan.
                let blocks = state.blocks();
                let globe = &mut state.globe;
                let (paintable, lineable) = (globe.paintable, globe.lineable);
                let pan = !globe.brushing()
                    && !globe.editing()
                    && !globe.measuring()
                    && !globe.selecting();
                if ui.selectable_label(pan, PAN).clicked() {
                    globe.tool = Tool::Pan;
                }
                let brush = egui::Button::selectable(globe.brushing(), "Brush");
                let why = blocks.raster().map_or("", |b| b.text());
                let resp = ui.add_enabled(paintable, brush).on_disabled_hover_text(why);
                if resp.clicked() {
                    globe.tool = Tool::Brush;
                }
                // A polygon layer has the polygon tool in the place of the
                // line tool, and a point layer has the point tool.
                let (name, tool) = if globe.fillable {
                    (POLYGON_TOOL, Tool::Polygon)
                } else if globe.pointable {
                    (POINT_TOOL, Tool::Point)
                } else {
                    (LINE_TOOL, Tool::Line)
                };
                let draw = egui::Button::selectable(globe.editing() && globe.tool == tool, name);
                let able = lineable || globe.fillable || globe.pointable;
                let why = blocks.tool(tool).map_or("", |b| b.text());
                if ui
                    .add_enabled(able, draw)
                    .on_disabled_hover_text(why)
                    .clicked()
                {
                    globe.tool = tool;
                }
                if globe.fillable {
                    let on = globe.sweeping();
                    if ui.selectable_label(on, POLYGON_BRUSH_TOOL).clicked() {
                        globe.tool = Tool::PolygonBrush;
                    }
                }
                // The tools that edit show for the kind of the selected
                // layer.
                let kind = if globe.fillable {
                    Some(GeometryKind::Polygon)
                } else {
                    lineable.then_some(GeometryKind::Line)
                };
                let edits = kind.map(vector_tools).unwrap_or_default();
                for t in edits.into_iter().filter(|t| !t.draws) {
                    let on = globe.editing() && globe.tool == t.tool;
                    let mut label = ui.selectable_label(on, t.name);
                    if t.tool == Tool::Vertex {
                        label = label.on_hover_text("A");
                    }
                    if label.clicked() {
                        globe.tool = t.tool;
                    }
                }
                if ui
                    .selectable_label(globe.selecting(), select::TOOL)
                    .clicked()
                {
                    globe.tool = Tool::Select;
                }
                if ui
                    .selectable_label(globe.measuring(), MEASURE_TOOL)
                    .clicked()
                {
                    globe.tool = Tool::Measure;
                }
                if globe.rock_overlay()
                    && (ui.selectable_label(globe.sectioning(), pad::SECTION)).clicked()
                {
                    globe.tool = Tool::Section;
                }
                area_buttons(ui, globe);
                if globe.editing() || globe.measuring() {
                    // Smooth vertices smooths as the line tool does.
                    if globe.stroking() || globe.vertexing() {
                        number::slider(SMOOTHING, &mut globe.line.smoothing, 0.0..=1.0)
                            .percent()
                            .show(ui);
                    }
                    if globe.sweeping() {
                        let (lo, hi) = (*sweep::SIZE.start(), *sweep::SIZE.end());
                        number::slider(BRUSH_SIZE, &mut globe.line.brush_size, lo..=hi)
                            .log()
                            .step(1.0)
                            .suffix(" pt")
                            .show(ui);
                    }
                    if globe.filling() || globe.sweeping() {
                        let mode = &mut globe.line.polygon_mode;
                        ui.selectable_value(mode, PolygonMode::New, "New");
                        ui.selectable_value(mode, PolygonMode::Add, "Add")
                            .on_hover_text("Shift during a stroke");
                        ui.selectable_value(mode, PolygonMode::Subtract, "Subtract")
                            .on_hover_text("Option during a stroke");
                    }
                    if globe.drawing() {
                        let new = !globe.filling() || globe.line.polygon_mode == PolygonMode::New;
                        ui.add_enabled(new, egui::Checkbox::new(&mut globe.line.reshape, RESHAPE));
                        if globe.filling() {
                            let line = &mut globe.line;
                            let shared =
                                egui::Checkbox::new(&mut line.reshape_shared, SHARED_BORDERS);
                            ui.add_enabled(new && line.reshape, shared);
                        }
                    }
                    if globe.lining() {
                        let terrain = globe.fit_layer.is_some();
                        let fit = egui::Checkbox::new(&mut globe.line.fit, TERRAIN_FIT);
                        ui.add_enabled(terrain, fit);
                        number::slider(BALANCE, &mut globe.line.terrain, 0.0..=1.0)
                            .percent()
                            .enabled(terrain && globe.line.fit)
                            .show(ui);
                    }
                    if !state.globe.sweeping() {
                        snap_controls(ui, state);
                    }
                    if state.globe.vertexing() {
                        vertex_buttons(ui, state);
                    }
                }
                if state.globe.measuring() {
                    path_buttons(ui, state);
                }
                if state.globe.selecting() {
                    select::selectable_menu(ui, state);
                }
                if !state.feature_selection.is_empty() && ui.button(DESELECT).clicked() {
                    state.set_feature_selection(Vec::new());
                }
                // The menu stays open while the user works on the list.
                let stay = egui::containers::menu::MenuConfig::new()
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
                let menu = egui::containers::menu::MenuButton::new(LAYERS_MENU).config(stay);
                menu.ui(ui, |ui| {
                    let mut choice = state.pad.add_collection.take();
                    pad::collection_choice::desktop(ui, state, "layers-menu", &mut choice);
                    let valid = state.collection_choice_is_valid(choice.as_ref());
                    ui.separator();
                    ui.label(egui::RichText::new(pad::NEW_SECTION).weak().small());
                    if ui
                        .add_enabled(valid, egui::Button::new(ADD_RASTER))
                        .clicked()
                    {
                        let mut form = RasterForm::open(state);
                        form.collection = choice.take();
                        state.raster_form = Some(form);
                        ui.close();
                    }
                    ui.separator();
                    ui.label(egui::RichText::new(pad::IMPORT_SECTION).weak().small());
                    let free = state.image_import.is_none() && valid;
                    if ui.add_enabled(free, egui::Button::new(ADD_IMAGE)).clicked() {
                        state.import_collection = choice.take();
                        state.actions.push(Action::ImageLayerDialog);
                        ui.close();
                    }
                    if ui
                        .add_enabled(valid, egui::Button::new(ADD_GEOJSON))
                        .clicked()
                    {
                        state.import_collection = choice.take();
                        state.actions.push(Action::GeoJsonDialog);
                        ui.close();
                    }
                    state.pad.add_collection = choice;
                    ui.separator();
                    layer_rows(ui, state);
                    selected_layer(ui, state);
                });
                manage_window(ui.ctx(), state);
                super::pad::height_fit::window(ui.ctx(), state);
                ui.separator();
                let mut flat = state.globe.world_view == WorldView::Flat;
                if ui.toggle_value(&mut flat, "Flat").changed() {
                    state.globe.world_view = if flat {
                        WorldView::Flat
                    } else {
                        WorldView::Globe
                    };
                }
                if flat {
                    flat_projection(ui, state);
                }
                ui.toggle_value(&mut state.globe.preview.graticule, "Graticule");
                if state.globe.has_rock() {
                    let name = super::pad::ROCK_OVERLAY;
                    ui.toggle_value(&mut state.globe.preview.rock, name);
                    ui.menu_button(super::pad::OVERLAY_SETTINGS, |ui| {
                        let look = &mut state.settings.rock_look;
                        let range = RockLook::LEAST..=1.0;
                        ui.add(egui::Slider::new(&mut look.opacity, range).text("Opacity"));
                        ui.toggle_value(&mut look.plain, super::pad::PLAIN_ROCK);
                    });
                }
                ui.toggle_value(&mut state.globe.preview.panel, elevation::PANEL);
                ui.toggle_value(&mut state.globe.debug, "Debug");
                ui.separator();
                let import = egui::Button::new("Import heightmap…");
                if ui.add_enabled(!state.globe.busy(), import).clicked() {
                    state.import_new_height = false;
                    state.actions.push(Action::ImportHeightmapDialog);
                }
                let export = egui::Button::new(EXPORT_LAYER);
                if ui.add_enabled(state.can_export(), export).clicked()
                    && let Some(id) = state.selected_raster()
                {
                    state.open_raster_export(id);
                }
            }
            // Cmd+E opens the export form in both workspaces.
            let shortcut = export_form::shortcut();
            if state.export_form.is_none() && ui.input_mut(|i| i.consume_shortcut(&shortcut)) {
                state.export_form = Some(ExportForm::new(state));
            }
            if state.workspace != Workspace::Atlas {
                return;
            }
            ui.separator();
            select::view_menu(ui, state);
            ui.separator();
            atlas_buttons(ui, state);
            if !state.file_buttons {
                return;
            }
            ui.separator();
            if ui.button("Open GeoJSON…").clicked() {
                state.actions.push(Action::OpenDialog);
            }
            let shortcut = export_form::shortcut();
            let export = egui::Button::new(export_form::EXPORT)
                .shortcut_text(ui.ctx().format_shortcut(&shortcut));
            if ui.add(export).clicked() {
                state.export_form = Some(ExportForm::new(state));
            }
        });
    });
}

/// The menu of the taper of the Folds mode: the switch, the length, and the
/// graph. It stays open while the user works in it.
fn taper_menu(ui: &mut egui::Ui, brush: &mut BrushSettings) {
    let stay = egui::containers::menu::MenuConfig::new()
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    let menu = egui::containers::menu::MenuButton::new(pad::TAPER_PAGE).config(stay);
    menu.ui(ui, |ui| {
        ui.checkbox(&mut brush.folds_taper, pad::TAPER_PAGE);
        if !brush.folds_taper {
            return;
        }
        number::slider(
            "Taper length",
            &mut brush.folds_taper_length,
            FOLDS_TAPER_LENGTH,
        )
        .step(0.1)
        .decimals(1)
        .suffix("×")
        .show(ui);
        let mut active = taper::active(ui.ctx());
        ui.horizontal(|ui| {
            for (index, name) in taper::CURVES.into_iter().enumerate() {
                ui.selectable_value(&mut active, index, name);
            }
        });
        taper::set_active(ui.ctx(), active);
        let curves = [&mut brush.folds_taper_width, &mut brush.folds_taper_height];
        taper::editor(ui, None, &taper::DESKTOP, curves);
        let reset = egui::Button::new(taper::RESETS[active]);
        if ui.add_enabled(brush.taper_changed(active), reset).clicked() {
            brush.reset_taper(active);
        }
    });
}

/// The menu of the Rock setting: the sets, and the form of a set of the user.
/// It stays open while the user works in it.
fn rock_menu(ui: &mut egui::Ui, globe: &mut Globe, project: &mut vale_store::Project) {
    let chosen = globe.brush.rock_set.known(project);
    let stay = egui::containers::menu::MenuConfig::new()
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    ui.horizontal(|ui| {
        ui.label(ROCK);
        let name = rock_sets::name(project, chosen).to_owned();
        let menu = egui::containers::menu::MenuButton::new(name).config(stay);
        menu.ui(ui, |ui| {
            for set in rock_sets::all(project) {
                let name = rock_sets::name(project, set);
                ui.selectable_value(&mut globe.brush.rock_set, set, name);
            }
            if ui.button(rock_set::NEW_SET).clicked() {
                let id = rock_sets::copy(project, chosen);
                globe.brush.rock_set = RockSetRef::User(id);
            }
            if let RockSetRef::User(id) = chosen {
                ui.separator();
                rock_form(ui, project, id);
            }
        });
    });
}

/// The form that edits a set of the user.
fn rock_form(ui: &mut egui::Ui, project: &mut vale_store::Project, id: vale_store::Uuid) {
    let mut name = rock_sets::name(project, RockSetRef::User(id)).to_owned();
    let changed = ui.text_edit_singleline(&mut name).changed();
    let free = rock_sets::name_is_free(project, id, &name);
    let Some(set) = project.rock_set_mut(id) else {
        return;
    };
    if changed && free {
        set.name = name;
    }
    let layers = &mut set.layers;
    let last = layers.len() - 1;
    let (mut moved, mut removed) = (None, None);
    egui::Grid::new("rock-layers").show(ui, |ui| {
        for (k, layer) in layers.iter_mut().enumerate() {
            ui.label(rock_set::layer_name(k));
            let thickness = egui::DragValue::new(&mut layer.thickness_m)
                .range(ROCK_LAYER_M)
                .speed(10.0)
                .max_decimals(0)
                .suffix(" m");
            ui.add_enabled(k < last, thickness);
            let mut percent = (100.0 * layer.hardness).round();
            let hardness = egui::DragValue::new(&mut percent)
                .range(0.0..=100.0)
                .max_decimals(0)
                .suffix(" %");
            if ui.add(hardness).changed() {
                layer.hardness = percent / 100.0;
            }
            if ui.add_enabled(k > 0, egui::Button::new("Up")).clicked() {
                moved = Some((k, k - 1));
            }
            if ui
                .add_enabled(k < last, egui::Button::new("Down"))
                .clicked()
            {
                moved = Some((k, k + 1));
            }
            let delete = egui::Button::new(rock_set::DELETE_LAYER);
            if ui.add_enabled(last > 0, delete).clicked() {
                removed = Some(k);
            }
            ui.end_row();
        }
    });
    if let Some((from, to)) = moved {
        rock_sets::move_layer(layers, from, to);
    }
    if let Some(k) = removed {
        rock_sets::remove_layer(layers, k);
    }
    let add = egui::Button::new(rock_set::ADD_LAYER);
    if ui
        .add_enabled(layers.len() < ROCK_SET_LAYERS, add)
        .clicked()
    {
        rock_sets::add_layer(layers, layers.len() - 1);
    }
    if ui.button(rock_set::DELETE_SET).clicked() {
        project.remove_rock_set(id);
    }
}

/// The menu of the profile of the Coastline mode: the switch, the sides, the
/// presets, the graph, and the sizes. It stays open while the user works in
/// it.
fn profile_menu(ui: &mut egui::Ui, brush: &mut BrushSettings, units: vale_store::Units) {
    let stay = egui::containers::menu::MenuConfig::new()
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    let menu = egui::containers::menu::MenuButton::new(PROFILE).config(stay);
    menu.ui(ui, |ui| {
        ui.checkbox(&mut brush.coast_profile, PROFILE);
        if !brush.coast_profile {
            return;
        }
        ui.horizontal(|ui| {
            for (sides, name) in COAST_SIDES {
                ui.selectable_value(&mut brush.coast_sides, sides, name);
            }
        });
        ui.horizontal(|ui| {
            for (preset, name) in COAST_PRESETS {
                let on = brush.has_coast_preset(preset);
                if ui.selectable_label(on, name).clicked() {
                    brush.set_coast_preset(preset);
                }
            }
        });
        let sides = brush.coast_sides;
        let curves = [&mut brush.coast_land.curve, &mut brush.coast_sea.curve];
        taper::coast_editor(ui, None, &taper::DESKTOP, sides, curves);
        let limits = [brush.coast_height_limits(), brush.coast_depth_limits()];
        let grounds = [&mut brush.coast_land, &mut brush.coast_sea];
        let shown = [sides.land(), sides.sea()];
        for (i, (ground, limits)) in grounds.into_iter().zip(limits).enumerate() {
            if !shown[i] {
                continue;
            }
            let name = COAST_SIZES[2 * i];
            distance_slider(ui, name, &mut ground.width_km, COAST_WIDTH_KM, units);
            number::slider(COAST_SIZES[2 * i + 1], &mut ground.height_m, limits)
                .log()
                .decimals(0)
                .suffix(" m")
                .show(ui);
        }
    });
}

/// The Snap check box and the menu of the snap settings: the distance, and
/// on the globe a line for each visible layer, the active layer first, with
/// the check boxes of its types of snap target of the active layer.
fn snap_controls(ui: &mut egui::Ui, state: &mut AppState) {
    ui.checkbox(&mut state.globe.snap.on, SNAP);
    ui.menu_button(SNAP_OPTIONS, |ui| {
        let snap = &mut state.globe.snap;
        number::slider(SNAP_DISTANCE, &mut snap.distance, snap::DISTANCE_RANGE)
            .step(1.0)
            .suffix(" pt")
            .show(ui);
        if state.workspace == Workspace::Atlas {
            return;
        }
        let Some(active) = state.active_layer_id() else {
            ui.weak(pad::NO_SNAP_LAYER);
            return;
        };
        let layers = pad::snap_layers(state);
        if !layers.is_empty() {
            ui.separator();
        }
        let targets = state.doc.project.snap_targets(active);
        egui::Grid::new("snap targets").show(ui, |ui| {
            for layer in layers {
                let mut types = pad::snap_types(&targets, layer.id);
                let before = types;
                let enabled = layer.kind.enabled();
                ui.add_enabled(enabled, egui::Label::new(&layer.name));
                for (label, kind) in layer.kind.toggles() {
                    let check = egui::Checkbox::new(kind.of(&mut types), *label);
                    ui.add_enabled(enabled, check);
                }
                ui.end_row();
                if types != before {
                    state.set_snap_target(active, layer.id, types);
                }
            }
        });
    });
}

/// The button of the Measure tool that clears the path.
fn path_buttons(ui: &mut egui::Ui, state: &mut AppState) {
    let path = &mut state.measure;
    let clear = egui::Button::new(pad::CLEAR_PATH);
    if ui.add_enabled(!path.is_empty(), clear).clicked() {
        path.clear();
    }
}

/// The row of the Add menu that adds a map frame to the open page.
pub const ADD_MAP_FRAME: &str = "Map frame";
/// The menu of the tool bar that adds a frame or an item of furniture.
pub const ADD_MENU: &str = "Add";

/// The page buttons of the tool bar in the Atlas workspace: the page before,
/// the name of the open page, the page after, and a new map frame.
fn atlas_buttons(ui: &mut egui::Ui, state: &mut AppState) {
    let (index, count) = atlas::page_index(state);
    let back = ui.add_enabled(index > 0, egui::Button::new("◀"));
    named(&back, egui::WidgetType::Button, false, PREVIOUS_PAGE.into());
    if back.clicked() {
        atlas::go_to_page(state, -1);
    }
    let (index, _) = atlas::page_index(state);
    ui.label(page_title(index, &atlas::open_page(state).name));
    let next = ui.add_enabled(index + 1 < count, egui::Button::new("▶"));
    named(&next, egui::WidgetType::Button, false, NEXT_PAGE.into());
    if next.clicked() {
        atlas::go_to_page(state, 1);
    }
    ui.menu_button(ADD_MENU, |ui| {
        if ui.button(ADD_MAP_FRAME).clicked() {
            atlas::add_frame(state);
        }
        if ui.button(super::region::MAP_FROM_REGION).clicked() {
            super::region::start(state);
        }
        for kind in atlas::ItemKind::ALL {
            if ui.button(kind.name()).clicked() {
                atlas::add_item(state, kind);
            }
        }
    });
    let editing = matches!(state.atlas.selection, atlas::AtlasSelection::Frame(_));
    let vertexing = state.atlas.tool == atlas::AtlasTool::Vertex;
    let entered = state.atlas.entered.is_some();
    // The Frame tool, and the Select tool outside an entered frame, move
    // and resize the frames and the items.
    let arranging = match state.atlas.tool {
        atlas::AtlasTool::Frame => true,
        atlas::AtlasTool::Select => !entered,
        _ => false,
    };
    if editing && (vertexing || arranging) {
        let snap = ui.selectable_label(state.atlas.snap, SNAP_TO_LAYOUT);
        if snap.clicked() {
            state.atlas.snap = !state.atlas.snap;
        }
    }
    let on = state.doc.project.atlas.grid.on;
    if ui.selectable_label(on, LAYOUT_GRID).clicked() {
        atlas::edit_grid(state, |g| g.on = !on);
    }
    // With a frame selected, Maps shows and hides its panel. With none, it
    // lists the map frames of the page.
    if state.atlas.frame().is_some() {
        if ui.selectable_label(true, MAPS).clicked() {
            atlas::clear_selection(state);
        }
    } else {
        ui.menu_button(MAPS, |ui| {
            let frames = atlas::frame_names(state);
            if frames.is_empty() {
                ui.weak(NO_FRAMES);
            }
            for (id, name) in frames {
                if ui.button(name).clicked() {
                    atlas::open_frame(state, id);
                    ui.close();
                }
            }
        });
    }
    ui.separator();
    let panning = state.atlas.tool == atlas::AtlasTool::Pan;
    if ui
        .selectable_label(panning, PAN)
        .on_hover_text("H")
        .clicked()
    {
        state.atlas.tool = atlas::AtlasTool::Pan;
    }
    let framing = state.atlas.tool == atlas::AtlasTool::Frame;
    let frame = ui.selectable_label(framing, "Frame");
    frame.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, framing, FRAME_TOOL)
    });
    if frame.on_hover_text("F").clicked() {
        state.atlas.tool = atlas::AtlasTool::Frame;
    }
    let selecting = state.atlas.tool == atlas::AtlasTool::Select;
    if ui
        .selectable_label(selecting, select::TOOL)
        .on_hover_text("V")
        .clicked()
    {
        state.atlas.tool = atlas::AtlasTool::Select;
    }
    let vertex = ui
        .selectable_label(vertexing, VERTEX_TOOL)
        .on_hover_text("A");
    if vertex.clicked() {
        state.atlas.tool = if vertexing {
            atlas::AtlasTool::Frame
        } else {
            atlas::AtlasTool::Vertex
        };
    }
    let moving = state.atlas.tool == atlas::AtlasTool::Move;
    if ui.selectable_label(moving, MOVE).clicked() {
        state.atlas.tool = atlas::AtlasTool::Move;
    }
    let measuring = state.measuring();
    if ui.selectable_label(measuring, MEASURE_TOOL).clicked() {
        pad::toggle_measure(state);
    }
    if editing && vertexing {
        let delete = egui::Button::new(DELETE_VERTEX);
        let can = atlas::can_delete_vertices(state);
        if ui
            .add_enabled(can, delete)
            .on_hover_text("Delete")
            .clicked()
        {
            atlas::delete_vertices(state);
        }
        if ui.button(DESELECT).on_hover_text("Esc").clicked() {
            atlas::deselect(state);
        }
    }
    let tool = state.atlas.tool;
    if arranging
        && atlas::has_selection(state)
        && ui.button(select::DELETE).on_hover_text("Delete").clicked()
    {
        atlas::delete_selection(state);
    }
    if selecting && entered {
        select::selectable_menu(ui, state);
        if ui.button(EXIT_FRAME).on_hover_text("Esc").clicked() {
            atlas::exit_frame(state);
        }
    }
    let features = !state.feature_selection.is_empty();
    let deselect = match tool {
        atlas::AtlasTool::Frame | atlas::AtlasTool::Pan | atlas::AtlasTool::Move => {
            atlas::has_selection(state)
        }
        atlas::AtlasTool::Select if entered => features,
        atlas::AtlasTool::Select => atlas::has_selection(state) || features,
        _ => false,
    };
    if deselect {
        // In an entered frame, Esc exits the frame.
        let button = ui.button(DESELECT);
        let button = if entered {
            button
        } else {
            button.on_hover_text("Esc")
        };
        if button.clicked() {
            if selecting {
                atlas::deselect(state);
            } else {
                atlas::clear_selection(state);
            }
        }
    }
    if measuring {
        snap_controls(ui, state);
        path_buttons(ui, state);
    }
}

/// The button of the tool bar that opens the list of the layers.
pub const LAYERS_MENU: &str = "Layers";
/// The button that opens the form of a new raster layer.
pub const ADD_RASTER: &str = "Add raster…";
/// The button that adds an image layer from a file.
pub const ADD_IMAGE: &str = "Add reference image…";
/// The button that adds vector layers from a GeoJSON file.
pub const ADD_GEOJSON: &str = "Add GeoJSON…";
/// The field of the Layers menu with the name of the selected layer.
pub const LAYER_NAME: &str = "Layer name";
/// The slider of the Layers menu with the opacity of the selected raster
/// layer.
pub const OPACITY: &str = "Layer opacity";
/// The menu of the blend mode of a raster layer.
pub const BLEND: &str = "Blend mode";
/// The button of the Layers menu that deletes the selected layer.
pub const DELETE_LAYER: &str = "Delete layer";

/// A widget with a name for a screen reader and for a test.
fn named(resp: &egui::Response, kind: egui::WidgetType, on: bool, name: String) {
    resp.widget_info(|| egui::WidgetInfo::selected(kind, true, on, name.clone()));
}

/// The collection menu, and a group for each checked collection from the
/// top of the stack, with the top layer first.
fn layer_rows(ui: &mut egui::Ui, state: &mut AppState) {
    collection_menu(ui, state);
    let stack: Vec<CollectionId> = state.doc.project.globe_collections().to_vec();
    if stack.is_empty() {
        ui.weak(super::pad::collection::NO_CHECKED);
    }
    let count = stack.len();
    for (index, id) in stack.into_iter().rev().enumerate() {
        ui.separator();
        ui.push_id(("collection", id.0), |ui| {
            collection_header(ui, state, id, index, count);
            if !state.doc.project.is_collapsed(id) {
                collection_layers(ui, state, id);
            }
        });
    }
}

/// The name of the button that moves a collection or a layer up or down.
fn move_name(name: &str, up: bool) -> String {
    let way = if up { "up" } else { "down" };
    format!("Move {name} {way}")
}

/// The header of the group of a checked collection: the button that
/// collapses it, its name field, the arrows that restack it, and its
/// Delete button. The name field and the Delete button of World are off.
fn collection_header(
    ui: &mut egui::Ui,
    state: &mut AppState,
    id: CollectionId,
    index: usize,
    count: usize,
) {
    use super::pad::collection::{COLLECTION_NAME, chevron_name};
    let project = &state.doc.project;
    let Some(c) = project.collection(id) else {
        return;
    };
    let name = c.name.clone();
    let collapsed = project.is_collapsed(id);
    let world = project.world_collection();
    ui.horizontal(|ui| {
        let toggle = ui.small_button(if collapsed { "▸" } else { "▾" });
        named(
            &toggle,
            egui::WidgetType::Button,
            false,
            chevron_name(&name, collapsed),
        );
        if toggle.clicked() {
            state.set_collapsed(id, !collapsed);
        }
        // The field keeps its text while it has the focus, and the name
        // changes when it loses the focus.
        let key = ui.id().with(COLLECTION_NAME);
        let mut text: String = ui.data(|d| d.get_temp(key)).unwrap_or_else(|| name.clone());
        let field = ui.add_enabled(
            id != world,
            egui::TextEdit::singleline(&mut text).desired_width(140.0),
        );
        named(
            &field,
            egui::WidgetType::TextEdit,
            false,
            format!("{COLLECTION_NAME} {name}"),
        );
        if field.lost_focus() {
            state.rename_collection(id, &text);
            ui.data_mut(|d| d.remove::<String>(key));
        } else if field.has_focus() {
            ui.data_mut(|d| d.insert_temp(key, text));
        }
        for (text, up, end) in [("▲", true, 0), ("▼", false, count - 1)] {
            let button = ui.add_enabled(index != end, egui::Button::new(text).small());
            named(
                &button,
                egui::WidgetType::Button,
                false,
                move_name(&name, up),
            );
            if button.clicked() {
                let at = count - 1 - index;
                let to = if up { at + 1 } else { at.saturating_sub(1) };
                state.move_globe_collection(id, to);
            }
        }
        let delete = ui.add_enabled(id != world, egui::Button::new(DELETE_COLLECTION).small());
        named(
            &delete,
            egui::WidgetType::Button,
            false,
            format!("{DELETE_COLLECTION} {name}"),
        );
        if delete.clicked() {
            state.delete_collection(id);
        }
    });
}

/// The rows of the layers of a collection, with the top layer first. A
/// checkbox shows or hides a layer, the name selects it, and the arrows
/// move it in the collection. A layer that a higher collection already
/// draws has a gray row with no controls.
fn collection_layers(ui: &mut egui::Ui, state: &mut AppState, id: CollectionId) {
    use super::pad::collection::{EMPTY_COLLECTION, card_rows, dim_row};
    let project = &state.doc.project;
    let Some(collection) = project.collection(id).map(|c| c.name.clone()) else {
        return;
    };
    let rows: Vec<_> = (card_rows(project, id).into_iter())
        .filter_map(|(layer, dim)| {
            let l = project.layer(layer)?;
            Some((l.id, LayerRef::of(l), l.name.clone(), l.visible, dim))
        })
        .collect();
    if rows.is_empty() {
        ui.weak(EMPTY_COLLECTION);
    }
    let count = rows.len();
    for (index, (id_of, layer, name, mut visible, dim)) in rows.into_iter().enumerate() {
        if dim {
            let label = ui.add_enabled(false, egui::Button::selectable(false, &name));
            named(
                &label,
                egui::WidgetType::SelectableLabel,
                false,
                dim_row(&name, &collection),
            );
            continue;
        }
        let selected = state.selected_layer == Some(layer);
        ui.horizontal(|ui| {
            let eye = ui.checkbox(&mut visible, "");
            named(
                &eye,
                egui::WidgetType::Checkbox,
                visible,
                format!("Show {name}"),
            );
            if eye.changed() {
                state.set_layer_visible(id_of, visible);
            }
            for (text, up, end) in [("▲", true, 0), ("▼", false, count - 1)] {
                let button = ui.add_enabled(index != end, egui::Button::new(text).small());
                named(
                    &button,
                    egui::WidgetType::Button,
                    false,
                    move_name(&name, up),
                );
                if button.clicked() {
                    let at = count - 1 - index;
                    let to = if up { at + 1 } else { at.saturating_sub(1) };
                    state.move_in_collection(id, id_of, to);
                }
            }
            let kind = match layer {
                LayerRef::Raster(_) => "raster",
                LayerRef::Image(_) => "image",
                LayerRef::Vector(_) => "vector",
            };
            let pick = ui.selectable_label(selected, &name);
            named(
                &pick,
                egui::WidgetType::SelectableLabel,
                selected,
                format!("Select {name}"),
            );
            if pick.clicked() {
                state.select(Some(layer));
            }
            if let LayerRef::Vector(id) = layer {
                pick.context_menu(|ui| {
                    if ui.button(super::table::OPEN_TABLE).clicked() {
                        state.open_table(id);
                        ui.close();
                    }
                });
            }
            ui.weak(kind);
            let open = ui.small_button("›");
            named(
                &open,
                egui::WidgetType::Button,
                false,
                format!("Open {name}"),
            );
            if open.clicked() {
                state.select(Some(layer));
                state.globe.preview.panel = true;
            }
        });
    }
}

/// The collection menu: a checkbox for each collection, with the checked
/// collections from the top of the stack first, and "New collection…".
fn collection_menu(ui: &mut egui::Ui, state: &mut AppState) {
    use super::pad::collection::{
        COLLECTION_MENU, MAPS_SIDE, NEW_COLLECTION, collection_row, map_row,
    };
    let project = &state.doc.project;
    let checked = project.globe_collections();
    let mut order: Vec<(CollectionId, bool)> = checked.iter().rev().map(|id| (*id, true)).collect();
    order.extend(
        (project.collections().iter())
            .filter(|c| !checked.contains(&c.id))
            .map(|c| (c.id, false)),
    );
    let rows: Vec<(CollectionId, String, bool)> = (order.into_iter())
        .filter_map(|(id, on)| Some((id, project.collection(id)?.name.clone(), on)))
        .collect();
    let menu = ui.menu_button(COLLECTION_MENU, |ui| {
        for (id, name, mut on) in rows {
            let check = ui.checkbox(&mut on, &name);
            named(
                &check,
                egui::WidgetType::Checkbox,
                on,
                collection_row(&name),
            );
            if check.changed() {
                state.check_collection(id, on);
            }
        }
        ui.separator();
        ui.label(MAPS_SIDE);
        let shown = state.map_on_globe();
        let maps: Vec<(MapId, String)> = (state.doc.project.atlas.maps.iter())
            .map(|m| (m.id, m.name.clone()))
            .collect();
        for (map, name) in maps {
            let row = ui.selectable_label(shown == Some(map), &name);
            named(
                &row,
                egui::WidgetType::Button,
                shown == Some(map),
                map_row(&name),
            );
            if row.clicked() {
                if shown == Some(map) {
                    state.close_map_on_globe();
                } else {
                    state.show_map_on_globe(map);
                }
            }
        }
        ui.separator();
        let add = ui.button(NEW_COLLECTION);
        named(
            &add,
            egui::WidgetType::Button,
            false,
            NEW_COLLECTION.to_string(),
        );
        if add.clicked() {
            let name = state.doc.project.free_collection_name();
            state.add_collection(&name);
        }
        let manage = ui.button(MANAGE_COLLECTIONS);
        named(
            &manage,
            egui::WidgetType::Button,
            false,
            MANAGE_COLLECTIONS.to_string(),
        );
        if manage.clicked() {
            state.pad.manage.open(ManagePage::Manage);
            ui.close();
        }
    });
    named(
        &menu.response,
        egui::WidgetType::Button,
        false,
        COLLECTION_MENU.to_string(),
    );
}

/// The name of the button that deletes the shown collection.
pub const DELETE_COLLECTION: &str = "Delete collection";

/// The window of the pages of the collections: the management page, the
/// page of a collection, and "Add layers…".
fn manage_window(ctx: &egui::Context, state: &mut AppState) {
    let Some(page) = state.pad.manage.page else {
        return;
    };
    let project = &state.doc.project;
    let page = match page {
        ManagePage::Collection(id) | ManagePage::AddLayers(id)
            if project.collection(id).is_none() =>
        {
            ManagePage::Manage
        }
        page => page,
    };
    state.pad.manage.page = Some(page);
    let mut open = true;
    egui::Window::new(super::pad::collection::COLLECTIONS)
        .open(&mut open)
        .resizable(true)
        .default_width(320.0)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| match page {
                ManagePage::Manage => manage_page(ui, state),
                ManagePage::Collection(id) => collection_page(ui, state, id),
                ManagePage::AddLayers(id) => add_layers_page(ui, state, id),
            });
        });
    if !open {
        state.pad.manage.page = None;
    }
}

/// A button with a name for a screen reader and for a test.
fn named_button(ui: &mut egui::Ui, text: &str, name: String, enabled: bool) -> bool {
    let button = ui.add_enabled(enabled, egui::Button::new(text));
    named(&button, egui::WidgetType::Button, false, name);
    button.clicked()
}

fn search_box(ui: &mut egui::Ui, text: &mut String) {
    let field = egui::TextEdit::singleline(text).hint_text(manage::SEARCH);
    let field = ui.add(field);
    named(
        &field,
        egui::WidgetType::TextEdit,
        false,
        manage::SEARCH.to_string(),
    );
}

/// The management page of the desktop.
fn manage_page(ui: &mut egui::Ui, state: &mut AppState) {
    search_box(ui, &mut state.pad.manage.search);
    ui.separator();
    let project = &state.doc.project;
    let world = project.world_collection();
    let rows: Vec<(CollectionId, String, usize)> =
        (manage::collection_rows(project, &state.pad.manage.search).into_iter())
            .filter_map(|id| {
                let c = project.collection(id)?;
                Some((id, c.name.clone(), c.layers.len()))
            })
            .collect();
    for (id, name, count) in rows {
        ui.horizontal(|ui| {
            if named_button(ui, &name, manage::collection_entry(&name), true) {
                state.pad.manage.open(ManagePage::Collection(id));
            }
            ui.weak(count.to_string());
            if id != world && named_button(ui, "Delete", format!("Delete {name}"), true) {
                state.delete_collection(id);
            }
        });
    }
    ui.separator();
    let new = super::pad::collection::NEW_COLLECTION;
    if named_button(ui, new, new.to_string(), true) {
        let name = state.doc.project.free_collection_name();
        if let Some(id) = state.add_collection(&name) {
            state.pad.manage.open(ManagePage::Collection(id));
        }
    }
}

/// The page of a collection on the desktop: the name field, the layers
/// with their Remove buttons, "Add layers…", and "Delete collection".
fn collection_page(ui: &mut egui::Ui, state: &mut AppState, id: CollectionId) {
    use super::pad::collection::{COLLECTION_NAME, COLLECTIONS, EMPTY_COLLECTION};
    if named_button(
        ui,
        &format!("‹ {COLLECTIONS}"),
        format!("Back to {COLLECTIONS}"),
        true,
    ) {
        state.pad.manage.page = Some(ManagePage::Manage);
        return;
    }
    let project = &state.doc.project;
    let Some(c) = project.collection(id) else {
        return;
    };
    let name = c.name.clone();
    let world = id == project.world_collection();
    ui.horizontal(|ui| {
        ui.label("Name");
        // The field keeps its text while it has the focus, and the name
        // changes when it loses the focus.
        let key = ui.id().with(("collection-name", id.0));
        let mut text: String = ui.data(|d| d.get_temp(key)).unwrap_or_else(|| name.clone());
        let field = ui.add_enabled(!world, egui::TextEdit::singleline(&mut text));
        named(
            &field,
            egui::WidgetType::TextEdit,
            false,
            COLLECTION_NAME.to_string(),
        );
        if field.lost_focus() {
            state.rename_collection(id, &text);
            ui.data_mut(|d| d.remove::<String>(key));
        } else if field.has_focus() {
            ui.data_mut(|d| d.insert_temp(key, text));
        }
    });
    ui.separator();
    let project = &state.doc.project;
    let rows: Vec<(LayerId, String, bool)> = (project.collection(id).into_iter())
        .flat_map(|c| c.layers.iter().rev())
        .filter_map(|l| {
            let layer = project.layer(*l)?;
            Some((*l, layer.name.clone(), project.can_leave_collection(id, *l)))
        })
        .collect();
    if rows.is_empty() {
        ui.weak(EMPTY_COLLECTION);
    }
    for (layer, layer_name, free) in rows {
        ui.horizontal(|ui| {
            ui.label(&layer_name);
            let remove = super::pad::list::REMOVE;
            if named_button(ui, remove, format!("{remove} {layer_name}"), free) {
                state.set_in_collection(id, layer, false);
            }
        });
    }
    if named_button(ui, manage::ADD_LAYERS, manage::ADD_LAYERS.to_string(), true) {
        state.pad.manage.open(ManagePage::AddLayers(id));
    }
    if !world {
        ui.separator();
        if named_button(ui, DELETE_COLLECTION, DELETE_COLLECTION.to_string(), true)
            && state.delete_collection(id)
        {
            state.pad.manage.page = Some(ManagePage::Manage);
        }
    }
}

/// The page of "Add layers…" on the desktop: the search field, and a check
/// box for each layer with its collections.
fn add_layers_page(ui: &mut egui::Ui, state: &mut AppState, id: CollectionId) {
    let project = &state.doc.project;
    let Some(name) = project.collection(id).map(|c| c.name.clone()) else {
        return;
    };
    if named_button(ui, &format!("‹ {name}"), format!("Back to {name}"), true) {
        state.pad.manage.page = Some(ManagePage::Collection(id));
        return;
    }
    search_box(ui, &mut state.pad.manage.add_search);
    ui.separator();
    let project = &state.doc.project;
    let rows: Vec<(LayerId, String, String, bool, bool)> =
        (manage::add_rows(project, id, &state.pad.manage.add_search).into_iter())
            .filter_map(|(l, on, free)| {
                let layer = project.layer(l)?;
                let line = manage::collections_line(project, l);
                Some((l, layer.name.clone(), line, on, free))
            })
            .collect();
    for (layer, layer_name, line, mut on, free) in rows {
        ui.horizontal(|ui| {
            let check = ui.add_enabled(!on || free, egui::Checkbox::new(&mut on, &layer_name));
            named(
                &check,
                egui::WidgetType::Checkbox,
                on,
                manage::add_row(&layer_name),
            );
            if check.changed() {
                state.set_in_collection(id, layer, on);
            }
            ui.weak(line);
        });
    }
}

/// The controls of the selected layer: its name, the opacity of a raster
/// layer, and the button that deletes the layer.
fn selected_layer(ui: &mut egui::Ui, state: &mut AppState) {
    let Some(layer) = state.selected_layer else {
        return;
    };
    let Some((id, name)) = state.layer_of(layer).map(|l| (l.id, l.name.clone())) else {
        return;
    };
    ui.separator();
    let mut text = name.clone();
    let field = egui::TextEdit::singleline(&mut text).desired_width(160.0);
    let field = ui.add(field);
    named(
        &field,
        egui::WidgetType::TextEdit,
        false,
        LAYER_NAME.to_string(),
    );
    if field.changed() && state.doc.rename_layer(id, &text) {
        state.touch();
    }
    let project = &state.doc.project;
    let member: Vec<(CollectionId, String, bool, bool)> = (project.collections().iter())
        .map(|c| {
            let free = project.can_leave_collection(c.id, id);
            (c.id, c.name.clone(), c.layers.contains(&id), free)
        })
        .collect();
    if !member.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(super::pad::collection::COLLECTIONS);
            for (collection, name, mut on, free) in member {
                let check = ui.add_enabled(free, egui::Checkbox::new(&mut on, &name));
                let switch = super::pad::collection::switch_name(&name);
                named(&check, egui::WidgetType::Checkbox, on, switch);
                if check.changed() {
                    state.set_in_collection(collection, id, on);
                }
            }
        });
    }
    let project = &state.doc.project;
    let look = match layer {
        LayerRef::Raster(id) => project.raster(id).map(|r| (r.opacity, r.blend)),
        LayerRef::Image(id) => project.image(id).map(|i| (i.opacity, i.blend)),
        LayerRef::Vector(_) => None,
    };
    if let Some((opacity, blend)) = look {
        let mut opacity = opacity;
        let slider = number::slider(OPACITY, &mut opacity, 0.0..=1.0)
            .percent()
            .step(1.0)
            .show(ui);
        if slider.changed() {
            match layer {
                LayerRef::Raster(id) => state.set_raster_opacity(id, opacity),
                LayerRef::Image(id) => state.set_image_opacity(id, opacity),
                LayerRef::Vector(_) => false,
            };
        }
        let mut chosen = blend;
        let menu = egui::ComboBox::from_label(BLEND)
            .selected_text(elevation::blend_label(blend))
            .show_ui(ui, |ui| {
                for mode in vale_store::BlendMode::ALL {
                    let label = elevation::blend_label(mode);
                    ui.selectable_value(&mut chosen, mode, label);
                }
            });
        named(
            &menu.response,
            egui::WidgetType::ComboBox,
            false,
            BLEND.to_string(),
        );
        if chosen != blend {
            match layer {
                LayerRef::Raster(id) => state.set_raster_blend(id, chosen),
                LayerRef::Image(id) => state.set_image_blend(id, chosen),
                LayerRef::Vector(_) => false,
            };
        }
    }
    if let LayerRef::Image(id) = layer
        && let Some(image) = state.doc.project.image(id)
    {
        ui.label(format!("{} × {} px", image.width, image.height));
    }
    if let Some((note, of)) = &state.image_note
        && (*of == state.selected_image() || of.is_none())
    {
        ui.label(&note.text);
    }
    if ui.button(DELETE_LAYER).clicked() {
        state.remove_layer(id);
    }
}

/// The button of the tool bar that opens the File menu.
pub const FILE_MENU: &str = "File";
/// The row of a menu that closes the project and shows the start screen.
pub const ALL_WORLDS: &str = "All worlds";

/// The File menu: the actions of the start screen, and the recent list.
fn file_menu(ui: &mut egui::Ui, state: &mut AppState) {
    let open = state.open_project_entry();
    ui.menu_button(FILE_MENU, |ui| {
        if ui.button("New…").clicked() {
            state.world_form = Some(WorldForm::new_world());
        }
        if state.file_buttons && ui.button("Open file…").clicked() {
            state.actions.push(Action::OpenProjectDialog);
        }
        ui.menu_button("Open recent", |ui| {
            let dir = state.projects.state_dir();
            let recent = dir.map(projects::recent).unwrap_or_default();
            if recent.is_empty() {
                ui.weak("No recent worlds");
            }
            for entry in recent.iter().map(|path| projects::entry(path)) {
                if ui.button(&entry.name).clicked() {
                    state.actions.push(Action::OpenWorld(entry.path));
                }
            }
        });
        ui.separator();
        ui.add_enabled_ui(open.is_some(), |ui| {
            let (path, name) = open.clone().unwrap_or_default();
            let shortcut = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::S);
            let save =
                egui::Button::new(pad::SAVE).shortcut_text(ui.ctx().format_shortcut(&shortcut));
            if ui.add(save).clicked() {
                state.actions.push(Action::Save);
            }
            if ui.button("Rename…").clicked() {
                state.browser.ask_rename(path.clone(), name.clone());
            }
            if ui.button("Duplicate").clicked() {
                state.actions.push(Action::CopyProject(path.clone()));
            }
            if ui.button("Delete…").clicked() {
                state.browser.ask_delete(path, name);
            }
        });
        ui.separator();
        if ui.button(ALL_WORLDS).clicked() {
            state.actions.push(Action::ShowProjects);
        }
    });
}

/// The state of the save of the open project, next to the File menu.
fn save_mark(ui: &mut egui::Ui, state: &AppState) {
    match state.save_mark(std::time::Instant::now()) {
        // A test has no clock, so there the mark does not turn.
        Some(SaveMark::Saving) if !state.headless => {
            ui.add(egui::Spinner::new().size(12.0));
        }
        Some(SaveMark::Saving) => drop(ui.weak("Saving")),
        Some(SaveMark::Saved) => drop(ui.weak("Saved")),
        Some(SaveMark::Failed) => drop(ui.colored_label(ui.visuals().warn_fg_color, "Not saved")),
        None => {}
    }
}

fn flat_projection(ui: &mut egui::Ui, state: &mut AppState) {
    let flat = &mut state.globe.flat;
    let spec = flat.spec();
    let mut kind = spec.kind;
    egui::ComboBox::from_id_salt("flat-projection")
        .selected_text(kind.name())
        .show_ui(ui, |ui| {
            for k in ProjectionKind::ALL {
                ui.selectable_value(&mut kind, k, k.name());
            }
        });
    flat.set_spec(ProjectionSpec { kind, ..spec });
    let button = ui.add_enabled(flat.can_center_here(), egui::Button::new(pad::RECENTER));
    let help = "Center the projection on the middle of the view. Move the map first.";
    if button
        .on_hover_text(help)
        .on_disabled_hover_text(help)
        .clicked()
    {
        flat.center_here();
    }
    let button = ui.add_enabled(flat.can_reset(), egui::Button::new(pad::RESET));
    let help = "Reset center and show the whole map";
    if button
        .on_hover_text(help)
        .on_disabled_hover_text(help)
        .clicked()
    {
        flat.reset();
    }
}

/// The numbers of the brush on the GPU, and controls for a test of the brush.
pub fn brush_debug(ui: &mut egui::Ui, state: &mut AppState) {
    if !state.globe.debug {
        return;
    }
    egui::Panel::right("brush_debug")
        .default_size(300.0)
        .show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.heading("Brush debug");
                debug_controls(ui, state);
            });
        });
}

/// The state of the window of small rivers.
fn window_line(globe: &Globe, world: &World) -> String {
    match globe.window() {
        Some(channels) => {
            let km = rivers::cell_angle(&channels.window()) * world.radius_km;
            let size = world::distance(km, world.units);
            format!("River window: cells of {size}")
        }
        None => "River window: off".to_string(),
    }
}

/// The size of the window, the pixel ratio, and the four bands of the safe
/// area. The bands are the raw safe area, without the least bands of the
/// layout.
pub fn screen_lines(screen: egui::Rect, safe: egui::Rect, pixels_per_point: f32) -> [String; 2] {
    let size = screen.size();
    let pixels = size * pixels_per_point;
    [
        format!(
            "Window: {} × {} pt at {}x ({} × {} px)",
            size.x, size.y, pixels_per_point, pixels.x, pixels.y
        ),
        format!(
            "Safe area: top {}, left {}, bottom {}, right {}",
            safe.top() - screen.top(),
            safe.left() - screen.left(),
            screen.bottom() - safe.bottom(),
            screen.right() - safe.right(),
        ),
    ]
}

/// The button that starts and stops the performance trace, and the name
/// of the last trace file or the error.
fn trace_controls(ui: &mut egui::Ui, state: &mut AppState) {
    let id = egui::Id::new("trace_result");
    match crate::trace::running_seconds() {
        Some(seconds) => {
            if !state.headless {
                ui.ctx().request_repaint();
            }
            if ui.button(format!("Stop trace ({seconds:.0} s)")).clicked() {
                let result = crate::trace::stop().map(|path| file_label(&path));
                ui.data_mut(|d| d.insert_temp(id, result));
            }
        }
        None => {
            if ui.button("Start trace").clicked() {
                let result = crate::trace::start(&crate::trace::dir()).err();
                if result.is_none() {
                    crate::trace::name_layers(&state.doc.project);
                }
                ui.data_mut(|d| d.insert_temp(id, result));
            }
            if let Some(Some(text)) = ui.data(|d| d.get_temp::<Option<String>>(id)) {
                ui.label(text);
            }
        }
    }
    ui.separator();
}

fn file_label(path: &std::path::Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    format!("Saved {name}")
}

pub(super) fn debug_controls(ui: &mut egui::Ui, state: &mut AppState) {
    trace_controls(ui, state);
    let failures = vale_shell::compile::failures();
    if failures.is_empty() {
        ui.label("Shader errors: none");
    }
    for failure in failures {
        ui.label(format!("Shader error: {failure}"));
    }
    let [full, part, kept, missed, unshown] = vale_globe::gpu::kept_counts();
    ui.label(format!(
        "Globe picture: {full} full, {part} part, {kept} kept, {missed} passes missed, {unshown} copies missed"
    ));
    let ctx = ui.ctx().clone();
    for line in screen_lines(
        ctx.viewport_rect(),
        ctx.content_rect(),
        ctx.pixels_per_point(),
    ) {
        ui.label(line);
    }
    ui.separator();
    let world = &state.doc.project.world;
    // The undo log of the project file has the strokes.
    let session = state.session.as_ref();
    let log = session.map(|s| (s.undo_bytes(), s.undo_limit()));
    let globe = &mut state.globe;
    ui.label(globe.stats.gpu_line());
    ui.label(globe.stats.frame_time_line());
    ui.checkbox(&mut globe.glass, "Glass cards");
    if let Some(mut on) = globe.particles_on_gpu()
        && ui.checkbox(&mut on, "Particles on GPU").changed()
    {
        globe.set_particles_on_gpu(on);
    }
    match globe.stats.last() {
        Some(stroke) => {
            ui.label(stroke.title());
            ui.label(stroke.delay_line());
            ui.label(stroke.frame_line());
            ui.label(stroke.stamps_line());
            ui.label(stroke.passes_line());
            ui.label(stroke.texels_line());
        }
        None => {
            ui.label("Stroke delay: no stroke");
        }
    }
    ui.label(globe.stats.worst_line());
    ui.label(format!("Backlog: {} stamps", globe.stats.backlog));
    ui.label(window_line(globe, world));
    ui.weak(stats::DELAY_NOTE);
    ui.separator();

    ui.heading("Pen and timing");
    ui.label(globe.pen.source_line());
    ui.label(globe.pen.stats.stroke_line());
    ui.label(globe.pen.stats.force_line());
    ui.label(globe.pen.stats.tilt_line());
    ui.label(globe.pen.stats.hover_line());
    let (pens, fingers) = globe.nav.counts();
    ui.label(format!("Touches: {pens} pen, {fingers} finger"));
    ui.label(format!("Palms ignored: {}", globe.nav.palms));
    ui.separator();

    const MB: f64 = (1 << 20) as f64;
    ui.label(match log {
        Some((bytes, limit)) => format!(
            "Undo log: {:.1} MB of {:.0} MB",
            bytes as f64 / MB,
            limit as f64 / MB
        ),
        None => format!(
            "Undo memory: {:.1} MB of {:.0} MB",
            globe.map.undo_memory_bytes() as f64 / MB,
            globe.map.undo_memory_limit() as f64 / MB,
        ),
    });
    ui.separator();

    let test = egui::Button::new("Run stroke test");
    if ui.add_enabled(!globe.busy(), test).clicked() {
        // The test paints a height layer.
        state.select_height();
        let kind = stroke_test::Kind::Brush(stroke_test::SECONDS);
        state.globe.start_stroke_test(kind);
    }
    let test = egui::Button::new("Run ridge test");
    if ui.add_enabled(!state.globe.busy(), test).clicked() {
        state.select_height();
        state.globe.start_stroke_test(stroke_test::Kind::Ridge);
    }
    if let Some(report) = &state.globe.test_report {
        ui.separator();
        ui.strong("Stroke test");
        ui.label(report);
    }
    ui.separator();
    let test = egui::Button::new("Run zoom test");
    if ui.add_enabled(!state.globe.zoom_testing(), test).clicked() {
        state.globe.start_zoom_test(zoom_test::SECONDS);
    }
    if let Some(report) = &state.globe.zoom_report {
        ui.strong("Zoom test");
        ui.label(report);
    }
}

/// The controls of the brush. The panel is open in the brush tool.
pub fn brush(ui: &mut egui::Ui, state: &mut AppState) {
    if !state.globe.brushing() {
        state.globe.pick_level = false;
        return;
    }
    egui::Panel::left("brush")
        .default_size(240.0)
        .show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.heading("Brush");
                let blocks = state.blocks();
                brush_modes(ui, &mut state.globe.brush.mode, &blocks);
                ui.add_space(6.0);
                brush_size(ui, state);
                brush_limits(ui, state);
                brush_settings(ui, state);
            });
        });
}

/// The buttons of the brush modes. Without `height`, the modes that need
/// heights in meters are off.
fn brush_modes(ui: &mut egui::Ui, current: &mut Mode, blocks: &super::block::Blocks) {
    ui.horizontal_wrapped(|ui| {
        for (mode, name) in [
            (Mode::Raise, "Raise"),
            (Mode::Lower, "Lower"),
            (Mode::Smooth, "Smooth"),
            (Mode::Flatten, "Flatten"),
            (Mode::Paint, "Paint"),
            (Mode::Warp, "Warp"),
            (Mode::Push, "Push"),
            (Mode::Noise, "Noise"),
            (Mode::Mountains, MOUNTAINS),
            (Mode::Range, RANGE),
            (Mode::Folds, FOLDS),
            (Mode::Tilt, TILT),
            (Mode::Uplift, "Uplift"),
            (Mode::Basin, BASIN),
            (Mode::Island, ISLAND),
            (Mode::Compress, COMPRESS),
            (Mode::Land, LAND),
            (Mode::Coastline, COASTLINE),
            (Mode::Erode, "Erode"),
            (Mode::Carve, "Carve"),
            (Mode::Ridge, "Ridge"),
            (Mode::Deposit, "Deposit"),
            (Mode::Weather, "Weather"),
            (Mode::Shape, "Shape"),
            (Mode::Terrace, "Terrace"),
            (Mode::Margin, MARGIN),
            (Mode::OceanRidge, OCEAN_RIDGE),
            (Mode::AbyssalHills, ABYSSAL_HILLS),
            (Mode::Trench, TRENCH),
            (Mode::Plateau, PLATEAU),
            (Mode::Scarp, SCARP),
            (Mode::Seamounts, SEAMOUNTS),
            (Mode::Hotspot, HOTSPOT),
            (Mode::IslandChain, ISLAND_CHAIN),
        ] {
            let button = egui::Button::selectable(*current == mode, name);
            let block = blocks.brush(mode);
            let mut resp = ui.add_enabled(block.is_none(), button);
            if let Some(block) = block {
                resp = resp.on_disabled_hover_text(block.text());
            }
            if resp.clicked() {
                *current = mode;
            }
        }
    });
}

/// A part as a percent with its sign, for example "+5%". Zero has no sign.
pub(super) fn signed_percent(part: f64) -> String {
    let percent = (part * 100.0).round();
    if percent == 0.0 {
        "0%".to_string()
    } else {
        format!("{percent:+.0}%")
    }
}

/// The line with the distance from the axis of a trench to its outer rise,
/// on a plate of an age in millions of years.
pub(super) fn outer_rise_text(age_myr: f64) -> String {
    format!("Outer rise {:.0} km", vale_terrain::outer_rise_km(age_myr))
}

/// The line with the age of the crust at the edge of an ocean ridge
/// stroke. `radius_km` is the brush radius on the ground.
pub(super) fn edge_age_text(brush: &crate::globe::brush::BrushSettings, radius_km: f64) -> String {
    let age = brush.ridge_edge_age(radius_km);
    let age = if age >= 10.0 {
        format!("{age:.0}")
    } else {
        three_significant(age)
    };
    format!("Edge age {age} Myr")
}

/// The age of a hotspot track for each 1,000 km, for example "11 Myr for
/// each 1,000 km".
pub(super) fn hotspot_age_text(brush: &crate::globe::brush::BrushSettings) -> String {
    let age = brush.hotspot_age_per_1000_km();
    let age = if age >= 10.0 {
        format!("{age:.0}")
    } else {
        three_significant(age)
    };
    format!("{age} Myr for each 1,000 km")
}

/// The text of a density of the seamounts mode.
fn density_text(density: f64) -> String {
    format!("{density:.0} per 10,000 km²")
}

/// The switch that keeps the scale of the coastline mode while the brush size
/// changes.
pub const LOCK_SCALE: &str = "Lock scale";

/// A slider of a distance in kilometers, in the large unit of the world.
fn distance_slider(
    ui: &mut egui::Ui,
    name: &str,
    km: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    units: vale_store::Units,
) -> egui::Response {
    let (unit_km, symbol) = world::large_unit(units);
    number::slider(name, km, range)
        .log()
        .smallest(0.5)
        .factor(1.0 / unit_km)
        .suffix(format!(" {symbol}"))
        .show(ui)
}

/// The scale, the grain, the profile, and the inlets of the coastline mode.
/// `radius_km` is the brush radius on the ground.
fn coastline_rows(
    ui: &mut egui::Ui,
    brush: &mut BrushSettings,
    radius_km: f64,
    units: vale_store::Units,
) {
    let mut scale = brush.coast_scale(radius_km);
    if distance_slider(ui, "Scale", &mut scale, SCALE_KM, units).changed() {
        brush.set_coast_scale(scale, radius_km);
    }
    let mut lock = brush.coast_scale_lock;
    if ui.checkbox(&mut lock, LOCK_SCALE).changed() {
        brush.set_coast_scale_lock(lock, radius_km);
    }
    let mut ratio = 1.0 + brush.coast_grain;
    let range = 1.0 + NOISE_GRAIN.start()..=1.0 + NOISE_GRAIN.end();
    let grain = number::slider("Grain", &mut ratio, range)
        .decimals(1)
        .suffix("×")
        .show(ui);
    if grain.changed() {
        brush.coast_grain = ratio - 1.0;
    }
    let detail = crate::globe::brush::COAST_DETAIL;
    number::slider("Detail", &mut brush.coast_detail, detail)
        .percent()
        .show(ui);
    profile_menu(ui, brush, units);
    ui.horizontal(|ui| {
        ui.label(INLETS);
        for (kind, name) in INLET_KINDS {
            if ui
                .selectable_label(brush.inlet_kind == kind, name)
                .clicked()
            {
                brush.set_inlet_kind(kind);
            }
        }
    });
    if brush.inlet_kind == InletKind::None {
        return;
    }
    number::slider("Width", &mut brush.inlet_width_km, INLET_WIDTH_KM)
        .log()
        .suffix(" km")
        .show(ui);
    let depth = brush.inlet_depth_limits();
    number::slider("Depth", &mut brush.inlet_depth_m, depth)
        .log()
        .smallest(10.0)
        .decimals(0)
        .suffix(" m")
        .show(ui);
    let reach = brush.inlet_reach_limits();
    number::slider("Reach", &mut brush.inlet_reach_m, reach)
        .step(50.0)
        .decimals(0)
        .suffix(" m")
        .show(ui);
}

/// The setting of what an uplift or a range stroke does to the rock layers. The
/// second choice lays layers.
pub const ROCK: &str = "Rock";
pub const ROCK_CHOICES: [&str; 2] = ["Keep rock", "Add rock"];

/// The name of the strength slider. In the uplift mode, the strength is the
/// rate of the uplift, and in the range mode and the basin mode the height
/// of the ground.
pub(super) fn strength_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Uplift | Mode::Folds => "Uplift",
        Mode::Range
        | Mode::Basin
        | Mode::Seamounts
        | Mode::Hotspot
        | Mode::IslandChain
        | Mode::Plateau
        | Mode::Island
        | Mode::Tilt => "Height",
        Mode::Mountains => "Relief",
        Mode::Compress => COMPRESS_TARGET,
        Mode::Trench => "Depth",
        Mode::Scarp => "Drop",
        _ => "Strength",
    }
}

/// The hint of the ocean ridge, margin, hotspot track, and scarp modes.
fn held_rows(ui: &mut egui::Ui, globe: &crate::globe::Globe) {
    match globe.brush.mode {
        Mode::OceanRidge if globe.holding().is_some() => ui.label(HELD_HINT),
        Mode::OceanRidge => ui.label(RIDGE_HINT),
        Mode::Margin => ui.label(MARGIN_HINT),
        Mode::Hotspot => ui.label(HOTSPOT_HINT),
        Mode::IslandChain => ui.label(ISLAND_CHAIN_HINT),
        Mode::Trench => ui.label(TRENCH_HINT),
        Mode::Scarp => ui.label(SCARP_HINT),
        _ => return,
    };
}

fn brush_size(ui: &mut egui::Ui, state: &mut AppState) {
    let unit = state.shown_unit().to_string();
    let world_km = state.doc.project.world.radius_km;
    let units = state.doc.project.world.units;
    let (unit_km, symbol) = world::large_unit(units);
    let globe = &mut state.globe;
    let globe_radius = globe.radius();
    held_rows(ui, globe);
    // The settings of a trench set its size.
    if globe.brush.mode != Mode::Trench {
        let mut size = globe.brush.radius_km(globe_radius, world_km);
        let range = globe.brush.radius_km_range(globe_radius, world_km);
        let slider = number::slider("Radius", &mut size, range)
            .log()
            .factor(1.0 / unit_km)
            .suffix(format!(" {symbol}"))
            .show(ui);
        if slider.changed() {
            globe.brush.set_radius_km(size, globe_radius, world_km);
        }
    }
    // The ocean ridge mode has no falloff and no strength, the range mode
    // the hotspot track mode, and the trench mode have no falloff, and the
    // basin mode has no falloff and no flow.
    let ridge = globe.brush.mode == Mode::OceanRidge;
    if !matches!(
        globe.brush.mode,
        Mode::OceanRidge
            | Mode::Range
            | Mode::Folds
            | Mode::Basin
            | Mode::Hotspot
            | Mode::IslandChain
            | Mode::Trench
            | Mode::Mountains
            | Mode::Island
            | Mode::Compress
            | Mode::Tilt
            | Mode::Land
    ) {
        number::slider("Hardness", &mut globe.brush.hardness, 0.0..=1.0).show(ui);
    }
    if !matches!(
        globe.brush.mode,
        Mode::Folds
            | Mode::Basin
            | Mode::Mountains
            | Mode::Island
            | Mode::Compress
            | Mode::Tilt
            | Mode::Land
    ) {
        number::slider("Flow", &mut globe.brush.flow, FLOW).show(ui);
    }
    if ridge {
        let brush = &mut globe.brush;
        let limits = brush.crest_limits();
        number::stepper("Crest", &mut brush.ridge_crest_m)
            .range(limits)
            .step(50.0)
            .decimals(0)
            .suffix(" m")
            .show(ui);
        number::stepper("Spreading", &mut brush.ridge_spread_mm)
            .range(RIDGE_SPREAD_MM)
            .step(1.0)
            .decimals(0)
            .suffix(" mm/yr")
            .show(ui);
        number::slider("Magma", &mut brush.ridge_magma, RIDGE_MAGMA)
            .factor(100.0)
            .step(1.0)
            .format(|percent| signed_percent(percent / 100.0))
            .show(ui);
        number::slider("Hills", &mut brush.ridge_hills, RIDGE_HILLS)
            .percent()
            .show(ui);
        number::slider("Scale", &mut brush.ridge_scale, HILL_SCALE)
            .log()
            .percent()
            .show(ui);
        number::slider("Length", &mut brush.ridge_length, HILL_LENGTH)
            .log()
            .percent()
            .show(ui);
        number::slider("Bend", &mut brush.ridge_bend, HILL_BEND)
            .percent()
            .show(ui);
        ui.checkbox(&mut brush.ridge_fit, "Fit to map");
        number::stepper("Segment", &mut brush.ridge_segment_km)
            .range(RIDGE_SEGMENT_KM)
            .step(10.0)
            .decimals(0)
            .suffix(" km")
            .show(ui);
        number::stepper("Offset", &mut brush.ridge_offset_km)
            .range(RIDGE_OFFSET_KM)
            .step(5.0)
            .decimals(0)
            .suffix(" km")
            .show(ui);
        let radius_km = brush.radius_km(globe_radius, world_km);
        ui.label(edge_age_text(brush, radius_km));
    } else if globe.brush.mode == Mode::Warp {
        for (value, range, name) in [
            (&mut globe.brush.warp_km, WARP_KM, "Strength"),
            (&mut globe.brush.scale_km, SCALE_KM, "Scale"),
        ] {
            number::slider(name, value, range)
                .log()
                .suffix(" km")
                .show(ui);
        }
        seed(ui, state);
    } else if globe.brush.mode == Mode::Push {
        // The motion of the pen and the flow set the distance.
    } else if globe.brush.mode == Mode::AbyssalHills {
        let brush = &mut globe.brush;
        number::slider("Rate", &mut brush.abyssal_rate_mm, ABYSSAL_RATE_MM)
            .step(1.0)
            .decimals(0)
            .suffix(" mm/yr")
            .show(ui);
        number::slider("Hills", &mut brush.abyssal_hills, RIDGE_HILLS)
            .percent()
            .show(ui);
        number::slider("Scale", &mut brush.abyssal_scale, HILL_SCALE)
            .log()
            .percent()
            .show(ui);
        number::slider("Length", &mut brush.abyssal_length, HILL_LENGTH)
            .log()
            .percent()
            .show(ui);
        number::slider("Bend", &mut brush.abyssal_bend, HILL_BEND)
            .percent()
            .show(ui);
        ui.checkbox(&mut brush.abyssal_fit, "Fit to map");
        seed(ui, state);
    } else if globe.brush.mode == Mode::Hotspot {
        let brush = &mut globe.brush;
        let limits = brush.hotspot_height_limits();
        number::stepper("Height", &mut brush.hotspot_height_m)
            .range(limits)
            .step(100.0)
            .decimals(0)
            .suffix(" m")
            .show(ui);
        number::slider(
            "Spacing",
            &mut brush.hotspot_spacing,
            HOTSPOT_SPACING_LIMITS,
        )
        .step(0.1)
        .decimals(1)
        .suffix("×")
        .show(ui);
        ui.checkbox(&mut brush.hotspot_age_progression, "Age progression");
        if brush.hotspot_age_progression {
            number::stepper("Plate speed", &mut brush.hotspot_speed_mm)
                .range(HOTSPOT_SPEED)
                .step(1.0)
                .decimals(0)
                .suffix(" mm/yr")
                .show(ui);
            ui.label(hotspot_age_text(brush));
        } else {
            number::stepper("Age", &mut brush.hotspot_chain_age_myr)
                .range(HOTSPOT_CHAIN_AGE)
                .step(1.0)
                .decimals(0)
                .suffix(" Myr")
                .show(ui);
        }
        ui.checkbox(&mut brush.hotspot_reefs, "Reefs");
        seed(ui, state);
    } else if globe.brush.mode == Mode::IslandChain {
        let brush = &mut globe.brush;
        let limits = brush.islands_height_limits();
        number::stepper("Height", &mut brush.islands_height_m)
            .range(limits)
            .step(100.0)
            .decimals(0)
            .suffix(" m")
            .show(ui);
        number::slider("Land", &mut brush.islands_land, 0.0..=1.0)
            .percent()
            .show(ui);
        seed(ui, state);
    } else if globe.brush.mode == Mode::Folds {
        let brush = &mut globe.brush;
        let limits = (brush.folds_height_limits(), brush.folds_fold_limits());
        for (label, value, limits) in [
            ("Uplift", &mut brush.folds_height_m, limits.0),
            (FOLD_HEIGHT, &mut brush.folds_fold_m, limits.1),
        ] {
            number::slider(label, value, limits)
                .step(50.0)
                .decimals(0)
                .suffix(" m")
                .show(ui);
        }
        for (label, value) in [
            ("Intensity", &mut brush.folds_intensity),
            ("Length", &mut brush.folds_length),
        ] {
            number::slider(label, value, 0.0..=1.0).percent().show(ui);
        }
        for (label, value, limits) in [
            ("Skew", &mut brush.folds_skew, FOLDS_SKEW),
            ("Asymmetry", &mut brush.folds_asymmetry, FOLDS_UNEVEN),
        ] {
            number::slider(label, value, limits)
                .factor(100.0)
                .step(1.0)
                .format(|percent| signed_percent(percent / 100.0))
                .show(ui);
        }
        number::slider("Erosion", &mut brush.folds_erosion, 0.0..=1.0)
            .percent()
            .show(ui);
        taper_menu(ui, brush);
        seed(ui, state);
    } else if globe.brush.mode == Mode::Margin {
        let brush = &mut globe.brush;
        let limits = brush.margin_shelf_limits();
        number::stepper("Shelf depth", &mut brush.margin_shelf_m)
            .range(limits)
            .step(10.0)
            .decimals(0)
            .suffix(" m")
            .show(ui);
        seed(ui, state);
    } else if globe.brush.mode == Mode::Trench {
        let brush = &mut globe.brush;
        number::slider("Depth", &mut brush.trench_depth_m, TRENCH_DEPTH_M)
            .step(50.0)
            .decimals(0)
            .suffix(" m")
            .show(ui);
        number::slider("Age", &mut brush.trench_age_myr, FLOOR_AGE_MYR)
            .suffix(" Myr")
            .show(ui);
        ui.label(outer_rise_text(brush.trench_age_myr));
        if ui.button(FLIP_SIDE).clicked() {
            brush.flip_trench_side();
        }
        ui.horizontal(|ui| {
            ui.label(TRENCH_MARGIN);
            for (margin, name) in TRENCH_MARGINS {
                ui.selectable_value(&mut brush.trench_margin, margin, name);
            }
        });
        ui.checkbox(&mut brush.trench_arc, "Arc");
        if brush.trench_arc {
            number::stepper("Dip", &mut brush.trench_dip_deg)
                .range(TRENCH_DIP_DEG)
                .step(5.0)
                .decimals(0)
                .suffix("°")
                .show(ui);
            ui.checkbox(&mut brush.trench_back_arc, "Back-arc");
            if brush.trench_back_arc {
                ui.horizontal(|ui| {
                    ui.label(TRENCH_FAR_SIDE);
                    for (far_side, name) in TRENCH_FAR_SIDES {
                        ui.selectable_value(&mut brush.trench_far_side, far_side, name);
                    }
                });
                number::stepper("Gap", &mut brush.trench_gap_km)
                    .range(TRENCH_GAP_KM)
                    .step(10.0)
                    .decimals(0)
                    .suffix(" km")
                    .show(ui);
            }
        }
        number::slider("Bend", &mut brush.trench_bend, TRENCH_BEND)
            .percent()
            .show(ui);
        seed(ui, state);
    } else if globe.brush.mode == Mode::Flatten {
        number::slider("Rate", &mut globe.brush.flatten_rate, FLATTEN_RATE)
            .percent()
            .show(ui);
    } else if globe.brush.mode == Mode::Paint {
        let brush = &mut globe.brush;
        number::slider("Opacity", &mut brush.opacity, BRUSH_OPACITY)
            .percent()
            .show(ui);
        let range = brush.value_range;
        let mut value = brush.value(brush.paint_level);
        let slider = number::slider("Value", &mut value, range.0..=range.1)
            .step(value_step(range))
            .decimals(world::value_decimals(range.1 - range.0))
            .suffix(format!(" {unit}"))
            .show(ui);
        if slider.changed() {
            brush.paint_level = brush.level(value);
        }
    } else {
        // The height sliders show a height in meters as a value of the
        // layer.
        let brush = &mut globe.brush;
        let (scale, span) = (
            brush.meters_value(1.0),
            brush.value_range.1 - brush.value_range.0,
        );
        let text = |v: f64| world::value_text(v, span, &unit);
        if brush.mode == Mode::Coastline {
            for (name, km) in [
                ("Land", &mut brush.coast_land_km),
                ("Sea", &mut brush.coast_sea_km),
            ] {
                distance_slider(ui, name, km, COAST_KM, units);
            }
        } else if brush.mode == Mode::Noise {
            let noise = brush.noise_limits();
            for (name, meters) in [
                ("Raise", &mut brush.noise_raise_m),
                ("Lower", &mut brush.noise_lower_m),
            ] {
                number::slider(name, meters, noise.clone())
                    .log()
                    .smallest(10.0)
                    .factor(scale)
                    .format(text)
                    .show(ui);
            }
        } else if brush.mode == Mode::Terrace {
            number::slider("Step", &mut brush.terrace_step_m, TERRACE_STEP_M)
                .log()
                .smallest(10.0)
                .factor(scale)
                .format(text)
                .show(ui);
        } else if brush.mode == Mode::Shape {
            number::slider("Shape", &mut brush.shape, SHAPE)
                .format(shape_text)
                .show(ui);
        } else if brush.mode == Mode::Seamounts {
            let limits = brush.seamount_height_limits();
            number::slider("Height", &mut brush.seamount_height_m, limits)
                .log()
                .smallest(10.0)
                .factor(scale)
                .format(text)
                .show(ui);
            number::slider("Density", &mut brush.seamount_density, SEAMOUNT_DENSITY)
                .log()
                .format(density_text)
                .show(ui);
            number::slider("Age", &mut brush.seamount_age_myr, FLOOR_AGE_MYR)
                .suffix(" Myr")
                .show(ui);
        } else if brush.mode == Mode::Mountains {
            let limits = brush.mountains_height_limits();
            number::slider("Relief", &mut brush.mountains_height_m, limits)
                .log()
                .smallest(10.0)
                .factor(scale)
                .format(text)
                .show(ui);
        } else if brush.mode == Mode::Island {
            let limits = brush.islands_height_limits();
            number::slider("Height", &mut brush.island_height_m, limits)
                .log()
                .smallest(10.0)
                .factor(scale)
                .format(text)
                .show(ui);
        } else if brush.mode == Mode::Tilt {
            let limits = brush.tilt_height_limits();
            number::slider("Height", &mut brush.tilt_height_m, limits)
                .factor(scale)
                .format(text)
                .show(ui);
        } else if brush.mode == Mode::Compress {
            let target = &mut brush.compress_target_m;
            number::slider(COMPRESS_TARGET, target, COMPRESS_TARGET_LIMITS)
                .factor(scale)
                .format(text)
                .show(ui);
        } else if brush.mode == Mode::Plateau {
            let limits = brush.plateau_height_limits();
            number::slider("Height", &mut brush.plateau_height_m, limits)
                .log()
                .smallest(10.0)
                .factor(scale)
                .format(text)
                .show(ui);
            number::slider("Age", &mut brush.plateau_age_myr, FLOOR_AGE_MYR)
                .suffix(" Myr")
                .show(ui);
        } else if brush.mode == Mode::Scarp {
            number::slider("Drop", &mut brush.scarp_drop_m, SCARP_DROP)
                .log()
                .smallest(10.0)
                .factor(scale)
                .format(text)
                .show(ui);
            number::slider("Width", &mut brush.scarp_width_km, SCARP_WIDTH)
                .log()
                .suffix(" km")
                .show(ui);
            number::stepper("Steps", &mut brush.scarp_steps)
                .range(SCARP_STEP_COUNT)
                .step(1.0)
                .decimals(0)
                .show(ui);
            ui.checkbox(&mut brush.scarp_scars, SLIDE_SCARS);
        } else if crate::strip::sliders(brush.mode, true).contains(&crate::strip::Slider::Strength)
        {
            let name = strength_name(brush.mode);
            let limits = brush.strength_limits();
            number::slider(name, &mut brush.strength_m, limits)
                .log()
                .smallest(10.0)
                .factor(scale)
                .format(text)
                .show(ui);
        }
    }
    let globe = &mut state.globe;
    if globe.brush.mode == Mode::Noise {
        number::slider("Scale", &mut globe.brush.scale_km, SCALE_KM)
            .log()
            .suffix(" km")
            .show(ui);
        // The slider shows how many times longer the features are along
        // the stroke.
        let mut ratio = 1.0 + globe.brush.noise_grain;
        let range = 1.0 + NOISE_GRAIN.start()..=1.0 + NOISE_GRAIN.end();
        let grain = number::slider("Grain", &mut ratio, range)
            .decimals(1)
            .suffix("×")
            .show(ui);
        if grain.changed() {
            globe.brush.noise_grain = ratio - 1.0;
        }
        ui.checkbox(&mut globe.brush.noise_ridged, "Ridged");
        if globe.brush.noise_ridged {
            ui.checkbox(&mut globe.brush.noise_inverted, "Invert");
        }
        // The relief follows the height above sea level.
        if globe.is_height() {
            let mut relief = globe.brush.noise_relief.clamp(0.0, 1.0);
            let slider = number::slider("Relief", &mut relief, 0.0..=1.0)
                .percent()
                .step(1.0)
                .show(ui);
            if slider.changed() {
                globe.brush.noise_relief = relief;
            }
        }
        seed(ui, state);
    }
    let globe = &mut state.globe;
    if globe.brush.mode == Mode::Coastline {
        let radius_km = globe.brush.radius_km(globe_radius, world_km);
        coastline_rows(ui, &mut globe.brush, radius_km, units);
        seed(ui, state);
    }
    let globe = &mut state.globe;
    if globe.brush.mode == Mode::Range {
        let limits = range_spacing_limits(globe.map.face_size(), globe.world_km);
        let spacing = &mut globe.brush.range_spacing_km;
        number::slider("Spacing", spacing, limits)
            .log()
            .suffix(" km")
            .show(ui);
        let uniformity = &mut globe.brush.range_uniformity;
        number::slider("Uniformity", uniformity, 0.0..=1.0)
            .percent()
            .show(ui);
        seed(ui, state);
    }
    let globe = &mut state.globe;
    if globe.brush.lays_set() {
        rock_menu(ui, globe, &mut state.doc.project);
    }
    if globe.lays_rock() {
        ui.horizontal(|ui| {
            ui.label(ROCK);
            for (index, choice) in ROCK_CHOICES.into_iter().enumerate() {
                let lay = &mut globe.brush.lay_layers;
                ui.selectable_value(lay, index == 1, choice);
            }
        });
    }
    if globe.brush.mode == Mode::Mountains {
        let brush = &mut globe.brush;
        for (label, value) in [
            (PLATEAU, &mut brush.mountains_plateau),
            ("Basins", &mut brush.mountains_basins),
            ("Divide", &mut brush.mountains_divide),
            ("Valleys", &mut brush.mountains_valleys),
            ("Variance", &mut brush.mountains_variance),
            (ROCK_INFLUENCE, &mut brush.mountains_rock),
        ] {
            number::slider(label, value, 0.0..=1.0).percent().show(ui);
        }
    }
    if globe.brush.mode == Mode::Compress {
        let brush = &mut globe.brush;
        let curve = &mut brush.compress_curve;
        number::slider(COMPRESS_CURVE, curve, COMPRESS_CURVE_LIMITS)
            .percent()
            .show(ui);
        let feather = &mut brush.compress_feather_km;
        number::slider(COMPRESS_FEATHER, feather, COMPRESS_FEATHER_LIMITS)
            .suffix(" km")
            .show(ui);
    }
    if globe.brush.mode == Mode::Tilt {
        let brush = &mut globe.brush;
        number::slider("Angle", &mut brush.tilt_angle, TILT_ANGLES)
            .log()
            .decimals(2)
            .suffix("°")
            .show(ui);
        compass_slider(ui, TILT_DIRECTION, &mut brush.tilt_direction);
        number::slider("Erosion", &mut brush.tilt_erosion, 0.0..=1.0)
            .percent()
            .show(ui);
    }
    if globe.brush.mode == Mode::Land {
        let roughness = &mut globe.brush.land_roughness;
        number::slider(ROUGHNESS, roughness, LAND_ROUGHNESS_LIMITS)
            .percent()
            .show(ui);
        let noise = &mut globe.brush.land_shelf_noise;
        number::slider(SHELF_NOISE, noise, LAND_SHELF_NOISE_LIMITS)
            .percent()
            .show(ui);
    }
    if globe.brush.mode == Mode::Island {
        number::slider(ISLAND_FIDELITY, &mut globe.brush.island_follow, 0.0..=1.0)
            .percent()
            .show(ui);
    }
    if matches!(
        state.globe.brush.mode,
        Mode::Seamounts
            | Mode::Plateau
            | Mode::Scarp
            | Mode::Mountains
            | Mode::Island
            | Mode::Tilt
            | Mode::Land
    ) {
        seed(ui, state);
    }
    let globe = &mut state.globe;
    if globe.brush.mode == Mode::Basin {
        let density = &mut globe.brush.basin_density_km;
        number::slider("Density", density, BASIN_DENSITY)
            .log()
            .suffix(" km")
            .show(ui);
        number::slider("Age", &mut globe.brush.basin_age, BASIN_AGE).show(ui);
        number::slider("Lakes", &mut globe.brush.basin_lakes, BASIN_LAKES).show(ui);
        let cut = &mut globe.brush.basin_river_cut;
        number::slider("River cut", cut, BASIN_RIVER_CUT).show(ui);
        if !globe.brush.basin_particles {
            let deposition = &mut globe.brush.basin_deposition;
            number::slider("Deposition", deposition, BASIN_DEPOSITION).show(ui);
        }
        ui.checkbox(&mut globe.brush.basin_uplift, "Uplift");
        seed(ui, state);
    }
    let globe = &mut state.globe;
    if globe.brush.mode == Mode::Uplift {
        let irregularity = &mut globe.brush.uplift_irregularity;
        number::slider("Irregularity", irregularity, IRREGULARITY)
            .percent()
            .show(ui);
    }
    let particles = globe.brush.has_particles();
    if let Some(on) = globe.brush.particles_mut() {
        ui.checkbox(on, "Particles");
    }
    if particles {
        number::stepper("River size", &mut globe.brush.river_size)
            .range(RIVER_SIZE)
            .factor(100.0)
            .step(20.0)
            .suffix(" %")
            .decimals(0)
            .show(ui);
        number::slider("Bends", &mut globe.brush.river_bends, RIVER_BENDS)
            .percent()
            .show(ui);
    }
    if matches!(globe.brush.mode, Mode::Carve | Mode::Erode) && !particles {
        number::stepper("Channel width", &mut globe.brush.channel_km)
            .range(CHANNEL_KM)
            .suffix(" km")
            .show(ui)
            .on_hover_text(CHANNEL_HELP);
    }
    if globe.brush.mode == Mode::Carve {
        number::stepper("Floodplain", &mut globe.brush.floodplain_km)
            .range(FLOODPLAIN_WIDTH_KM)
            .step(1.0)
            .decimals(0)
            .suffix(" km")
            .show(ui);
    }
    if matches!(
        globe.brush.mode,
        Mode::Uplift
            | Mode::Range
            | Mode::Basin
            | Mode::Margin
            | Mode::Hotspot
            | Mode::IslandChain
            | Mode::Island
    ) && !(globe.brush.mode == Mode::Basin && particles)
    {
        number::slider("Erosion", &mut globe.brush.erosion, EROSION).show(ui);
    }
    if matches!(
        globe.brush.mode,
        Mode::Erode
            | Mode::Uplift
            | Mode::Basin
            | Mode::Margin
            | Mode::Hotspot
            | Mode::IslandChain
            | Mode::Island
    ) && !(globe.brush.mode == Mode::Basin && particles)
    {
        let brush = &mut globe.brush;
        let branching = if brush.mode == Mode::Basin {
            &mut brush.basin_branching
        } else {
            &mut brush.branching
        };
        number::slider("Branching", branching, BRANCHING)
            .percent()
            .show(ui);
    }
    if globe.brush.mode == Mode::Erode && !particles {
        let deposition = &mut globe.brush.deposition;
        number::slider("Deposition", deposition, DEPOSITION).show(ui);
    }
    if matches!(
        globe.brush.mode,
        Mode::Erode | Mode::Uplift | Mode::Range | Mode::Folds | Mode::Basin
    ) && !particles
    {
        // The wind and the rain shadow are properties of the world, so each
        // brush gets the same rain.
        let world = &mut state.doc.project.world;
        compass_slider(ui, "Wind", &mut world.wind_deg);
        let mut shadow = world.rain_shadow.clamp(0.0, 1.0);
        let slider = number::slider("Rain shadow", &mut shadow, 0.0..=1.0)
            .percent()
            .step(1.0)
            .show(ui);
        if slider.changed() {
            world.rain_shadow = shadow;
        }
    }
    if matches!(globe.brush.mode, Mode::Weather | Mode::Uplift) {
        number::stepper("Angle", &mut globe.brush.talus_deg)
            .range(TALUS_DEG)
            .suffix("°")
            .show(ui);
    }
}

/// A slider of a compass direction, in degrees clockwise from north.
fn compass_slider(ui: &mut egui::Ui, label: &str, degrees: &mut f64) {
    let slider = egui::Slider::new(degrees, 0.0..=360.0)
        .step_by(1.0)
        .custom_formatter(|deg, _| {
            let point = super::pad::widgets::compass_point(deg as f32);
            format!("{deg:.0}\u{b0} {point}")
        })
        .custom_parser(|text| {
            let number: String = text
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            number.parse().ok()
        })
        .text(label);
    ui.add(slider);
}

/// The seed of the warp mode, the noise mode, the range mode, and the basin
/// mode. The seed is a property of the world, so each brush gets the same
/// pattern.
fn seed(ui: &mut egui::Ui, state: &mut AppState) {
    number::stepper("Seed", &mut state.doc.project.world.seed)
        .range(SEED)
        .step(1.0)
        .decimals(0)
        .show(ui);
}

/// The step of a value of the layer that the brush paints. `range` has the
/// values of the lowest and of the highest level.
fn value_step((min, max): (f64, f64)) -> f64 {
    let span = (max - min).abs();
    if span > 0.0 && span.is_finite() {
        10f64.powf((span / 100.0).log10().floor())
    } else {
        1.0
    }
}

/// The floor and the ceiling of the brush. Each one has a checkbox and a
/// value.
fn brush_limits(ui: &mut egui::Ui, state: &mut AppState) {
    let unit = state.shown_unit().to_string();
    let brush = &mut state.globe.brush;
    let range = brush.value_range;
    let decimals = world::value_decimals(range.1 - range.0);
    for (name, on, value) in [
        ("Floor", &mut brush.floor_on, &mut brush.floor_m),
        ("Ceiling", &mut brush.ceiling_on, &mut brush.ceiling_m),
    ] {
        ui.horizontal(|ui| {
            ui.checkbox(on, name);
            number::stepper(name, value)
                .range(range.0..=range.1)
                .step(value_step(range))
                .decimals(decimals)
                .suffix(format!(" {unit}"))
                .enabled(*on)
                .show(ui);
        });
    }
}

/// The lock of the size and the flatten level.
pub(super) fn brush_settings(ui: &mut egui::Ui, state: &mut AppState) {
    let unit = state.shown_unit().to_string();
    let globe = &mut state.globe;
    let globe_radius = globe.radius();
    if !globe.brush.size_is_fixed() {
        let mut lock = globe.brush.lock.is_some();
        let lock_box = ui.checkbox(&mut lock, "Lock size");
        lock_box.on_hover_text("Keep the brush size on the ground while zooming");
        globe.brush.set_lock(lock, globe_radius);
    }
    let mut finger = state.finger_paints();
    if ui
        .checkbox(&mut finger, crate::ui::pad::FINGER_PAINT)
        .changed()
    {
        state.tools.finger_paints = Some(finger);
    }
    let globe = &mut state.globe;

    if globe.brush.mode != Mode::Flatten {
        globe.pick_level = false;
        return;
    }
    ui.add_space(6.0);
    ui.strong("Flatten level");
    match globe.brush.flatten_level {
        Some(level) => {
            // The button has its own row, so the panel keeps its width.
            let mut value = globe.brush.value(level);
            let range = globe.brush.value_range;
            let decimals = world::value_decimals(range.1 - range.0);
            let stepper = number::stepper("Level", &mut value)
                .range(range.0..=range.1)
                .step(value_step(range))
                .decimals(decimals)
                .suffix(format!(" {unit}"))
                .show(ui);
            if stepper.changed() {
                globe.brush.flatten_level = Some(globe.brush.level(value));
            }
            if ui.button("Use stroke start").clicked() {
                globe.brush.flatten_level = None;
            }
        }
        None => {
            ui.label("Level at stroke start");
        }
    }
    let pick = egui::Button::new("Pick from globe").selected(globe.pick_level);
    let pick = ui.add(pick);
    if pick.clicked() {
        globe.pick_level = !globe.pick_level;
    }
    pick.on_hover_text("Set level from the next press on the globe");
}

pub fn left(ui: &mut egui::Ui, state: &mut AppState) {
    egui::Panel::left("left")
        .default_size(260.0)
        .show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                world_section(ui, state);
                layers_section(ui, state);
                toolbox_section(ui, state);
                map_section(ui, state);
            });
        });
}

fn toolbox_section(ui: &mut egui::Ui, state: &mut AppState) {
    use pad::toolbox::{self, GROUPS};
    ui.heading(pad::TOOLBOX);
    for (group, ops) in GROUPS {
        ui.weak(group);
        for &(name, _) in ops {
            let ready = toolbox::exists(name);
            ui.add_enabled(ready, egui::Label::new(name));
            match name {
                orient::ORIENT_DOWNHILL => orient_form(ui, state),
                polygonize::POLYGONIZE => polygonize_form(ui, state),
                _ => {}
            }
        }
    }
    ui.add_space(6.0);
}

/// The inputs of "Orient lines downhill", its Run button, and its hint or
/// its result.
fn orient_form(ui: &mut egui::Ui, state: &mut AppState) {
    use pad::toolbox::{FEATURES, LINES, NONE, RUN};
    ui.indent("orient", |ui| {
        let lines = state.orient_lines();
        let mut chosen = lines;
        let layers = state.line_layers();
        let name = |id: Option<LayerId>| {
            let found = layers.iter().find(|(l, _)| Some(*l) == id);
            found.map_or(NONE, |(_, name)| name.as_str()).to_owned()
        };
        egui::ComboBox::from_label(LINES)
            .selected_text(name(lines))
            .show_ui(ui, |ui| {
                for (id, layer) in &layers {
                    ui.selectable_value(&mut chosen, Some(*id), layer);
                }
            });
        if chosen != lines {
            state.orient.lines = chosen;
            state.toolbox_note = None;
        }
        let height = state.orient_height();
        let mut chosen = height;
        let heights = state.held_heights();
        let found = heights.iter().find(|(h, _)| Some(*h) == height);
        let text = found.map_or(NONE, |(_, name)| name.as_str()).to_owned();
        egui::ComboBox::from_label(pad::rules::HEIGHT_LAYER)
            .selected_text(text)
            .show_ui(ui, |ui| {
                for (id, layer) in &heights {
                    ui.selectable_value(&mut chosen, Some(*id), layer);
                }
            });
        if chosen != height {
            state.orient.height = chosen;
            state.toolbox_note = None;
        }
        let selected = lines.map_or(0, |id| state.selected_in(id));
        ui.label(format!("{FEATURES}: {}", orient::features_text(selected)));
        let run = egui::Button::new(RUN);
        if ui.add_enabled(state.can_orient_downhill(), run).clicked() {
            state.run_orient_downhill();
        }
        if let Some(hint) = state.orient_hint() {
            ui.weak(hint);
        } else if let Some(note) = &state.toolbox_note {
            ui.weak(note);
        }
    });
}

/// The input and the parameters of "Polygonize", its Run button, and its
/// result.
fn polygonize_form(ui: &mut egui::Ui, state: &mut AppState) {
    use pad::toolbox::{NONE, RUN};
    use polygonize::{
        ABOVE, BASE, BELOW, COLOR_STOPS, INPUT, INTERVAL, LEVELS, Levels, NEEDS_RASTER, SIMPLIFY,
        SIMPLIFY_RANGE, SMOOTH, SPLIT, TOO_MANY_BANDS,
    };
    ui.indent("polygonize", |ui| {
        let input = state.polygonize_input();
        let mut chosen = input;
        let layers = state.held_rasters();
        let found = layers.iter().find(|(r, _)| Some(*r) == input);
        let text = found.map_or(NONE, |(_, name)| name.as_str()).to_owned();
        egui::ComboBox::from_label(INPUT)
            .selected_text(text)
            .show_ui(ui, |ui| {
                for (id, layer) in &layers {
                    ui.selectable_value(&mut chosen, Some(*id), layer);
                }
            });
        if chosen != input {
            state.polygonize.raster = chosen;
            state.toolbox_note = None;
        }
        let stops = state.polygonize.levels == Levels::Stops;
        let mut interval = !stops;
        egui::ComboBox::from_label(LEVELS)
            .selected_text(if stops { COLOR_STOPS } else { INTERVAL })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut interval, false, COLOR_STOPS);
                ui.selectable_value(&mut interval, true, INTERVAL);
            });
        if interval != !stops {
            state.polygonize.levels = match interval {
                true => state.default_interval(),
                false => Levels::Stops,
            };
        }
        if let Levels::Interval { mut step, mut base } = state.polygonize.levels {
            let unit = state.polygonize_unit();
            ui.horizontal(|ui| {
                ui.label(INTERVAL);
                ui.add(
                    egui::DragValue::new(&mut step)
                        .range(1e-6..=f64::MAX)
                        .suffix(unit),
                );
                ui.label(BASE);
                ui.add(egui::DragValue::new(&mut base).suffix(unit));
            });
            state.polygonize.levels = Levels::Interval { step, base };
            if state.polygonize_bands().is_none() {
                ui.weak(TOO_MANY_BANDS);
            }
        }
        let mut smooth = state.polygonize.smooth * 100.0;
        let slider = egui::Slider::new(&mut smooth, 0.0..=100.0)
            .suffix("%")
            .text(SMOOTH);
        if ui.add(slider).changed() {
            state.polygonize.smooth = smooth / 100.0;
        }
        let texel = state.polygonize_texel_m().unwrap_or(1.0);
        let slider = egui::Slider::new(&mut state.polygonize.simplify, SIMPLIFY_RANGE)
            .logarithmic(true)
            .custom_formatter(|px, _| polygonize::distance_text(px * texel))
            .text(SIMPLIFY);
        ui.add(slider);
        if state.polygonize_can_split() {
            ui.checkbox(&mut state.polygonize.split, SPLIT);
            if state.polygonize.split {
                let p = &mut state.polygonize;
                ui.horizontal(|ui| {
                    ui.label(ABOVE);
                    ui.text_edit_singleline(&mut p.above);
                });
                ui.horizontal(|ui| {
                    ui.label(BELOW);
                    ui.text_edit_singleline(&mut p.below);
                });
            }
        }
        let stale = state.polygonize_stale();
        if let Some(names) = &stale {
            ui.weak(polygonize::stale_text(names));
        }
        if let Some((share, text)) = state.polygonize_progress() {
            ui.add(egui::ProgressBar::new(share).text(text));
            if ui.button(polygonize::CANCEL).clicked() {
                state.cancel_polygonize();
            }
            return;
        }
        let mut choice = state.polygonize.collection.take();
        pad::collection_choice::desktop(ui, state, "polygonize", &mut choice);
        state.polygonize.collection = choice;
        let run = egui::Button::new(RUN);
        if ui.add_enabled(state.can_polygonize(), run).clicked() {
            state.run_polygonize();
        }
        if input.is_none() {
            ui.weak(NEEDS_RASTER);
        } else if let Some(note) = state.toolbox_note.as_ref().filter(|_| stale.is_none()) {
            ui.weak(note);
        }
    });
}

fn world_section(ui: &mut egui::Ui, state: &mut AppState) {
    ui.heading("World");
    let world = &state.doc.project.world;
    let symbol = world::large_unit(world.units).1;
    let radius = world::radius_text(world.radius_km, world.units);
    ui.label(&world.name);
    ui.label(format!("Radius {radius} {symbol}"));
    ui.add_space(6.0);
}

fn layers_section(ui: &mut egui::Ui, state: &mut AppState) {
    ui.heading("Layers");
    ui.menu_button("Add layer", |ui| {
        let mut choice = state.pad.add_collection.take();
        pad::collection_choice::desktop(ui, state, "add-layer", &mut choice);
        let valid = state.collection_choice_is_valid(choice.as_ref());
        for (name, kind) in [
            ("Lines", GeometryKind::Line),
            ("Points", GeometryKind::Point),
            ("Polygons", GeometryKind::Polygon),
        ] {
            if ui.add_enabled(valid, egui::Button::new(name)).clicked() {
                state.add_vector_layer(kind, choice.as_ref());
                choice = None;
                ui.close();
            }
        }
        state.pad.add_collection = choice;
    });
    if state.doc.frame.entries.is_empty() {
        ui.label("No layers. Open a GeoJSON file.");
    }
    let ids: Vec<_> = state
        .doc
        .frame
        .entries
        .iter()
        .rev()
        .map(|e| e.layer)
        .collect();
    for id in ids {
        let Some((name, count)) = state
            .doc
            .layer(id)
            .map(|l| (l.name.clone(), l.features.len()))
        else {
            continue;
        };
        let selected = state.selected_vector() == Some(id);
        ui.horizontal(|ui| {
            let map = atlas::selected_map(state);
            let mut visible = state.doc.shown(map, id);
            let text = if selected {
                egui::RichText::new(name).strong()
            } else {
                egui::RichText::new(name)
            };
            let resp = ui.checkbox(&mut visible, text);
            ui.weak(format!("{count}"));
            if resp.changed() {
                state.set_map_shown(map, id, visible);
            }
            if resp.clicked() {
                state.select(Some(LayerRef::Vector(id)));
            }
            let pick = ui.selectable_label(selected, "Edit");
            let accessible = format!("Select {}", state.doc.layer(id).map_or("", |l| &l.name));
            pick.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::SelectableLabel,
                    true,
                    selected,
                    accessible.clone(),
                )
            });
            if pick.clicked() {
                state.select(Some(LayerRef::Vector(id)));
            }
        });
    }
    let map = atlas::selected_map(state);
    let rasters: Vec<_> = state
        .doc
        .project
        .layers()
        .iter()
        .rev()
        .filter(|l| l.raster().is_some() || l.image().is_some())
        .map(|l| (l.id, l.name.clone()))
        .collect();
    for (id, name) in rasters {
        let mut on = state.doc.shown(map, id);
        let resp = ui.checkbox(&mut on, name.as_str());
        named(
            &resp,
            egui::WidgetType::Checkbox,
            on,
            format!("Show {name} in map"),
        );
        if resp.changed() && state.doc.set_shown(map, id, on) {
            state.touch();
        }
    }
    ui.add_space(6.0);
}

fn map_section(ui: &mut egui::Ui, state: &mut AppState) {
    ui.heading("Map");
    if ui.checkbox(&mut state.doc.frame.labels, "Labels").changed() {
        state.touch();
    }
}

pub fn status(ui: &mut egui::Ui, state: &mut AppState) {
    egui::Panel::bottom("status").show(ui, |ui| {
        ui.horizontal(|ui| {
            if let Some(text) = state.measure_readout() {
                ui.label(text);
            } else {
                match state.cursor_lonlat {
                    Some([lon, lat]) => ui.label(format!("lon {lon:.2}, lat {lat:.2}")),
                    None => ui.label("lon –, lat –"),
                };
                if let Some(value) = state.readout_value() {
                    ui.label(value);
                }
            }
            ui.separator();
            if let Some(c) = &state.composed
                && state.workspace == Workspace::Atlas
            {
                let units = state.doc.project.world.units;
                ui.label(format!("1 pt = {}", world::distance(c.km_per_point, units)));
                ui.separator();
                ui.label(format!(
                    "labels: {} placed, {} unplaced",
                    c.labels.placed,
                    c.labels.unplaced.len()
                ));
            }
            let progress = state.globe.import_progress();
            let progress = progress.or_else(|| state.image_progress());
            let progress = progress.or_else(|| state.globe.export_progress());
            let text = progress.as_deref().unwrap_or(&state.status);
            if !text.is_empty() {
                ui.separator();
                ui.label(text);
            }
        });
    });
}

/// The switch and the buttons of the Vertex tool.
fn vertex_buttons(ui: &mut egui::Ui, state: &mut AppState) {
    ui.checkbox(&mut state.globe.vertex.shared, MOVE_SHARED);
    let delete = egui::Button::new(DELETE_VERTEX);
    if ui
        .add_enabled(state.can_delete_vertices(), delete)
        .on_hover_text("Delete")
        .clicked()
    {
        state.delete_vertices();
    }
    let smooth = egui::Button::new(SMOOTH_VERTICES);
    if ui
        .add_enabled(state.can_smooth_vertices(), smooth)
        .clicked()
    {
        state.smooth_vertices();
    }
}
