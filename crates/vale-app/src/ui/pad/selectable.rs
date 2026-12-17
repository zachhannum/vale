//! The Selectable cell of the Select tool, and its list of the layers that
//! the tool selects in. The list stays open while you check layers, and a
//! touch outside the list closes it.

use eframe::egui::{self, Align2, Order, Rect, pos2, vec2};

use vale_store::LayerId;

use super::flyout::Room;
use super::icons::{self, Icon};
use super::list;
use super::widgets::{self, Controls};
use super::{PAD, theme};
use crate::ui::AppState;

pub const SELECTABLE: &str = "Selectable";
pub const ACTIVE_LAYER: &str = "Active layer";
pub const SELECT_ALL: &str = "Select all";
pub const DESELECT_ALL: &str = "Deselect all";
/// The value of the Active layer row with no active vector layer.
pub const NO_LAYER: &str = "None";

/// The name of the row of a layer in the list.
pub fn layer_row_name(name: &str) -> String {
    format!("{SELECTABLE} {name}")
}

/// The Selectable cell. A tap opens the list or closes it. Returns the
/// place of the cell.
pub(crate) fn cell(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) -> Rect {
    let open = state.pad.selectable;
    let cell = widgets::tool_cell(
        ui,
        controls,
        SELECTABLE,
        SELECTABLE,
        Icon::Layers,
        open,
        true,
    );
    if cell.clicked() {
        state.pad.selectable = !open;
    }
    cell.rect
}

/// The name of the active vector layer, or `NO_LAYER`.
fn active_name(state: &AppState) -> String {
    (state.selected_vector())
        .and_then(|id| state.doc.layer(id))
        .map_or_else(|| NO_LAYER.to_owned(), |l| l.name.clone())
}

/// The list at the right of its cell, or above it in the row layout:
/// Active layer, Select all, Deselect all, and a row for each vector layer,
/// top first. A tick marks the Active layer row while the tool selects in
/// the active layer, and the row of each checked layer.
pub(crate) fn menu<'a>(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    room: impl Into<super::flyout::Room<'a>>,
    cell: Rect,
) {
    let layers: Vec<_> = (state.doc.project.layers().iter().rev())
        .filter(|l| l.geometry().is_some())
        .map(|l| (l.id, l.name.clone()))
        .collect();
    let active = active_name(state);
    let font = theme::body();
    let text_width = |t: &str| {
        ctx.fonts_mut(|f| f.layout_no_wrap(t.to_owned(), font.clone(), theme::text_color()))
            .size()
            .x
    };
    let widest = (layers.iter().map(|l| text_width(&l.1)))
        .chain([SELECT_ALL, DESELECT_ALL].map(text_width))
        .chain([text_width(ACTIVE_LAYER) + 16.0 + text_width(&active)])
        .fold(0.0, f32::max);
    let width = (widest + 2.0 * widgets::BODY_PAD + 40.0).clamp(220.0, 360.0);
    let rows = 3 + layers.len();
    let room = room.into();
    let full = 2.0 * room.inset().y + rows as f32 * room.row();
    let rects = match room {
        Room::Pad(rects) => rects,
        Room::Desk(desk) => {
            let rect = desk.beside(cell, vec2(width, full));
            return show_list(ctx, state, controls, room, rect, cell, layers, &active);
        }
    };
    let top = rects.column_top;
    let bottom = rects.panel_bottom;
    let left_edge = rects.screen.left() + rects.bands.left + PAD;
    let right_edge = rects.screen.right() - rects.bands.right - PAD;
    let width = width.min(right_edge - left_edge);
    // In the row layout, the list is above its cell.
    let rect = if rects.row {
        let height = full.min(cell.top() - 8.0 - top);
        let left = (cell.right() - width)
            .min(right_edge - width)
            .max(left_edge);
        Rect::from_min_size(pos2(left, cell.top() - 8.0 - height), vec2(width, height))
    } else {
        // The list is at the right of its cell, or else at the left.
        let height = full.min(bottom - top);
        let gap = 2.0 * PAD + 8.0;
        let right = cell.right() + gap;
        let left_of = cell.left() - gap - width;
        let left = if right + width > right_edge && left_of >= left_edge {
            left_of
        } else {
            right.min(right_edge - width).max(left_edge)
        };
        let y = cell.top().min(bottom - height).max(top);
        Rect::from_min_size(pos2(left, y), vec2(width, height))
    };
    let fold_room = Rect::from_x_y_ranges(rects.screen.x_range(), top..=bottom);
    let rect = super::geometry::off_fold(rect, cell, rects.fold, fold_room);
    show_list(ctx, state, controls, room, rect, cell, layers, &active);
}

/// The list of Selectable at `rect`. A press outside the list and its cell
/// closes it.
#[allow(clippy::too_many_arguments)]
fn show_list(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    room: Room,
    rect: Rect,
    cell: Rect,
    layers: Vec<(LayerId, String)>,
    active: &str,
) {
    let pressed = ctx.input(|i| {
        i.pointer
            .any_pressed()
            .then(|| i.pointer.interact_pos())
            .flatten()
    });
    if pressed.is_some_and(|p| !rect.contains(p) && !cell.contains(p)) {
        state.pad.selectable = false;
        return;
    }
    let mut action = None;
    let checked: Vec<_> = (layers.iter())
        .map(|(id, _)| state.selectable_checked(*id))
        .collect();
    let in_active = matches!(state.selectable, crate::ui::select::Selectable::Active);
    let radius = room.radius();
    let backdrop = state.globe.backdrop();
    widgets::card_from(
        ctx,
        backdrop,
        "pad-selectable",
        rect,
        Order::Foreground,
        radius,
        cell.center().clamp(rect.min, rect.max),
        |ui| {
            let inner = rect.shrink2(room.inset());
            let layout = egui::Layout::top_down(egui::Align::Min);
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
            ui.set_clip_rect(inner);
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            egui::ScrollArea::vertical()
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(&mut ui, |ui| {
                    room.rows(ui, |ui| {
                        let lead = widgets::row_lead(ui.ctx());
                        let row = widgets::text_row(ui, controls, ACTIVE_LAYER, 0.0, false, true);
                        let at = pos2(row.rect.right() - lead - 32.0, row.rect.center().y);
                        ui.painter().text(
                            at,
                            Align2::RIGHT_CENTER,
                            active,
                            theme::body(),
                            theme::mute(),
                        );
                        if in_active {
                            tick(ui.painter(), row.rect, lead);
                        }
                        if row.clicked() {
                            action = Some(Action::Active);
                        }
                        if widgets::text_row(ui, controls, SELECT_ALL, 0.0, false, true).clicked() {
                            action = Some(Action::All);
                        }
                        if widgets::text_row(ui, controls, DESELECT_ALL, 0.0, false, true).clicked()
                        {
                            action = Some(Action::None);
                        }
                        if room.desk() {
                            for (i, (id, name)) in layers.iter().enumerate() {
                                let label = layer_row_name(name);
                                let row = widgets::text_row_as(
                                    ui, controls, &label, name, 0.0, false, true,
                                );
                                if checked[i] {
                                    tick(ui.painter(), row.rect, lead);
                                }
                                if row.clicked() {
                                    action = Some(Action::Toggle(*id));
                                }
                            }
                            return;
                        }
                        let rows: Vec<list::Row<LayerId>> = (layers.iter())
                            .map(|(id, name)| list::Row {
                                label: layer_row_name(name),
                                ..list::Row::new(*id, name.clone())
                            })
                            .collect();
                        let mut state = list::ListState::default();
                        let spec = list::Spec::default();
                        let taps =
                            list::show(ui, controls, &mut state, spec, &rows, |ui, c, cell, i| {
                                if checked[i] {
                                    tick(&cell.painter, cell.rect, 0.0);
                                }
                                let look = list::Look {
                                    text: &rows[i].name,
                                    ..list::Look::default()
                                };
                                list::draw(ui, c, cell, &look)
                            });
                        for event in taps {
                            if let list::Event::Tap(id) = event {
                                action = Some(Action::Toggle(id));
                            }
                        }
                    })
                });
        },
    );
    match action {
        Some(Action::Active) => state.set_selectable_active(),
        Some(Action::All) => state.select_all_layers(),
        Some(Action::None) => state.deselect_all_layers(),
        Some(Action::Toggle(id)) => state.toggle_selectable(id),
        None => {}
    }
}

enum Action {
    Active,
    All,
    None,
    Toggle(vale_store::LayerId),
}

/// The tick at the right end of a row that is on, `lead` in from the end.
fn tick(painter: &egui::Painter, row: Rect, lead: f32) {
    let at = pos2(row.right() - lead - 14.0, row.center().y);
    let rect = Rect::from_center_size(at, vec2(18.0, 18.0));
    icons::paint(painter, rect, Icon::Tick, 18.0, theme::accent());
}
