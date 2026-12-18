//! The page of the editor of a ramp: its name, the qualitative switch, the
//! sea level switch, and a row for each color with its label.

use eframe::egui::{self, Align2, Rect, pos2, vec2};

use super::geometry::TOUCH;
use super::icons::Icon;
use super::theme;
use super::widgets::{self, Controls};
use super::{Page, color_page, list, raster};
use crate::ramps::DraftFrom;
use crate::ui::AppState;

/// The title of the page.
pub const NEW_RAMP_TITLE: &str = "New ramp";
/// The title of the page for a custom ramp.
pub const EDIT_RAMP_TITLE: &str = "Edit ramp";
pub const SEA_LEVEL: &str = "Sea level";
pub const SEA_LEVEL_UP: &str = "Move sea level up";
pub const SEA_LEVEL_DOWN: &str = "Move sea level down";
pub const REVERSE_COLORS: &str = "Reverse colors";
/// The name of the field of the name of the ramp.
pub const RAMP_NAME: &str = "Ramp name";
pub const QUALITATIVE: &str = "Qualitative";
pub const FIRST_COLOR_HINT: &str = "First color is the lowest band.";
pub const ADD_COLOR: &str = "Add color";
pub const MOVE_UP: &str = "Move up";
pub const MOVE_DOWN: &str = "Move down";
pub const REMOVE_COLOR: &str = "Remove color";
pub const SAVE_RAMP: &str = "Save ramp";

/// The name of the row of the line of sea level.
pub const SEA_LINE: &str = "Sea level line";

/// A row of the list of the colors.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum RampRow {
    Color(usize),
    /// The line of sea level.
    Sea,
}

/// The width of the swatch at the left of the field of a label.
const SWATCH_AREA: f32 = 80.0;
/// The width of the buttons of the line of sea level.
const SEA_BUTTONS: f32 = 2.0 * TOUCH + 8.0;
/// The color of the line of sea level.
const SEA_COLOR: egui::Color32 = egui::Color32::from_rgb(95, 176, 220);

/// The title of the page: "Edit ramp" for a custom ramp, else "New ramp".
pub fn title(state: &AppState) -> &'static str {
    match state.ramp_draft.as_ref().and_then(|d| d.editing) {
        Some(_) => EDIT_RAMP_TITLE,
        None => NEW_RAMP_TITLE,
    }
}

/// The name of the swatch of color `index`, from 1.
pub fn color_name(index: usize) -> String {
    format!("Color {}", index + 1)
}

/// The name of the label field of color `index`, from 1.
pub fn label_name(index: usize) -> String {
    format!("Label {}", index + 1)
}

/// The page that Back goes to, and the title of its button.
pub fn back_page(state: &AppState) -> (Page, &'static str) {
    match state.ramp_draft.as_ref().map(|d| d.from) {
        Some(DraftFrom::Stops) => (Page::Stops, raster::COLOR_STOPS),
        _ => (Page::Ramps, raster::COLOR_RAMPS),
    }
}

/// Closes the editor and saves nothing.
pub fn cancel(state: &mut AppState) {
    state.pad.page = Some(back_page(state).0);
    state.ramp_draft = None;
    state.pad.ramp_rows = list::ListState::default();
}

/// A change to the rows of the colors.
enum Change {
    /// The row at one place of the list went to another.
    Move(usize, usize),
    Remove(usize),
    Add,
    SeaUp,
    SeaDown,
    Reverse,
}

/// The body of the page. A tap on a swatch selects its row and opens the
/// picker page of its color. A swipe to the left shows Delete, and a hold
/// lifts a row to a new place. With a sea level, a row between two colors
/// is the line of sea level, with the buttons that move it. "Save ramp"
/// adds the ramp, or replaces the ramp that the draft edits, and opens the
/// page of the color ramps.
pub fn body(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    state.open_ramps();
    let Some(mut draft) = state.ramp_draft.take() else {
        return;
    };
    let layer = draft.layer;
    ui.spacing_mut().item_spacing.y = 0.0;
    if state.ramp_note.as_ref().is_some_and(|n| n.warning) {
        super::note_text(ui, None, &mut state.ramp_note, layer);
    }
    let can_save = draft.can_save(&state.ramps);
    widgets::text_field(
        ui,
        controls,
        RAMP_NAME,
        "Name",
        None,
        &mut draft.name,
        can_save,
    );
    let mut qualitative = draft.qualitative;
    widgets::switch_row(ui, controls, QUALITATIVE, QUALITATIVE, &mut qualitative);
    draft.qualitative = qualitative;
    // The colors of a qualitative ramp do not split at sea level.
    if !draft.qualitative {
        let mut sea = draft.sea.is_some();
        if widgets::switch_row(ui, controls, SEA_LEVEL, SEA_LEVEL, &mut sea) {
            draft.set_sea(sea);
        }
    }
    raster::note(ui, FIRST_COLOR_HINT);

    let count = draft.colors.len();
    draft.selected = draft.selected.filter(|i| *i < count);
    let sea = draft.sea.filter(|_| !draft.qualitative);
    let mut keys: Vec<RampRow> = (0..count).map(RampRow::Color).collect();
    if let Some(sea) = sea {
        keys.insert(sea.min(count), RampRow::Sea);
    }
    let can_remove = draft.can_remove();
    let rows: Vec<list::Row<RampRow>> = (keys.iter())
        .map(|&key| match key {
            RampRow::Color(i) => list::Row {
                on: draft.selected == Some(i),
                delete: can_remove,
                ..list::Row::new(key, color_name(i))
            },
            RampRow::Sea => list::Row {
                trailing: SEA_BUTTONS,
                ..list::Row::new(key, SEA_LINE)
            },
        })
        .collect();
    let spec = list::Spec {
        reorder: true,
        ..list::Spec::default()
    };
    let mut rects = vec![Rect::NOTHING; count];
    let mut sea_taps = (false, false);
    let (colors, labels, selected) = (&draft.colors, &mut draft.labels, draft.selected);
    let events = list::show(
        ui,
        controls,
        &mut state.pad.ramp_rows,
        spec,
        &rows,
        |ui, controls, cell, k| {
            match keys[k] {
                RampRow::Color(i) => {
                    rects[i] = cell.rect;
                    let on = selected == Some(i);
                    color_cell(ui, controls, cell, i, (colors[i], on), &mut labels[i]);
                }
                RampRow::Sea => {
                    let sea = sea.unwrap_or_default();
                    sea_taps = sea_line(ui, controls, cell, sea > 1, sea + 1 < count);
                }
            }
            None
        },
    );
    let mut change = match sea_taps {
        (true, _) => Some(Change::SeaUp),
        (_, true) => Some(Change::SeaDown),
        _ => None,
    };
    let mut tapped = None;
    for event in events {
        match event {
            list::Event::Tap(RampRow::Color(i)) => {
                draft.selected = Some(i);
                tapped = Some(i);
            }
            list::Event::Lift(_) => state.pad.color_page.close(),
            list::Event::Delete(RampRow::Color(i)) => change = Some(Change::Remove(i)),
            list::Event::Move { from, to, .. } => change = Some(Change::Move(from, to)),
            _ => {}
        }
    }
    for (i, rect) in rects.into_iter().enumerate() {
        let key = egui::Id::new(("ramp color", i));
        let name = color_name(i);
        let color = widgets::opaque(draft.colors[i]);
        let pages = &mut state.pad.color_page;
        let tap = (rect, tapped == Some(i));
        let picked = color_page::field_at(ui, controls, pages, (key, &name), (color, false), tap);
        if let Some([r, g, b, _]) = picked {
            draft.colors[i] = [r, g, b];
        }
    }
    if widgets::text_row(ui, controls, ADD_COLOR, 0.0, false, draft.can_add()).clicked() {
        change = Some(Change::Add);
    }
    if widgets::text_row(ui, controls, REVERSE_COLORS, 0.0, false, true).clicked() {
        change = Some(Change::Reverse);
    }
    if matches!(change, Some(Change::Remove(_) | Change::Move(..))) {
        widgets::close_keypad(ui.ctx());
        state.pad.color_page.close();
    }
    match change {
        Some(Change::Move(from, to)) => draft.move_row(from, to, sea.is_some()),
        Some(Change::Remove(i)) => draft.remove(i),
        Some(Change::Add) => draft.add_color(),
        Some(Change::SeaUp) => draft.sea_up(),
        Some(Change::SeaDown) => draft.sea_down(),
        Some(Change::Reverse) => {
            draft.reverse();
            true
        }
        None => false,
    };
    ui.add_space(12.0);
    let save = widgets::accent_row(ui, controls, SAVE_RAMP, can_save).clicked();
    state.ramp_draft = Some(draft);
    if save && state.save_ramp_draft().is_ok() {
        state.pad.page = Some(Page::Ramps);
        state.pad.ramp_rows = list::ListState::default();
    }
}

/// A row of a color: its swatch, which opens the picker of the color,
/// and the field of its label. The space at the right of the field takes
/// the swipe of the row.
fn color_cell(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    cell: &list::Cell,
    i: usize,
    ([r, g, b], selected): ([u8; 3], bool),
    label: &mut String,
) {
    let rect = cell.rect;
    let y = rect.center().y;
    let swatch = Rect::from_center_size(pos2(rect.left() + 28.0, y), vec2(40.0, 28.0));
    let painter = &cell.painter;
    let fill = egui::Color32::from_rgb(r, g, b);
    painter.rect_filled(swatch, theme::SMALL_RADIUS, fill);
    let (width, stroke) = if selected {
        (2.0, theme::accent())
    } else {
        (1.0, theme::mute().gamma_multiply(0.5))
    };
    let outline = egui::Stroke::new(width, stroke);
    painter.rect_stroke(
        swatch,
        theme::SMALL_RADIUS,
        outline,
        egui::StrokeKind::Outside,
    );
    let field = Rect::from_x_y_ranges(
        rect.left() + SWATCH_AREA..=rect.right() + 8.0 - TOUCH,
        y - TOUCH / 2.0..=y + TOUCH / 2.0,
    );
    if cell.live {
        let name = label_name(i);
        widgets::field_at(ui, controls, field, &name, None, label, true, theme::body());
    } else {
        // The field takes no touch while a swipe or a hold moves the row.
        let back = field.shrink(widgets::HIGHLIGHT_INSET);
        painter.rect_filled(back, theme::capsule(back), theme::raise());
        let at = pos2(field.left() + 12.0, y);
        let color = theme::text_color();
        painter.text(at, Align2::LEFT_CENTER, label, theme::body(), color);
    }
}

/// The row of the line of sea level, with the buttons that move it up and
/// down. Returns the taps on the two buttons.
fn sea_line(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    cell: &list::Cell,
    up: bool,
    down: bool,
) -> (bool, bool) {
    let row = cell.rect;
    let y = row.center().y;
    let gap = 8.0;
    let down_rect = Rect::from_min_size(
        pos2(cell.trailing.right() - TOUCH, y - TOUCH / 2.0),
        vec2(TOUCH, TOUCH),
    );
    let up_rect = down_rect.translate(vec2(-TOUCH - gap, 0.0));
    let line_end = up_rect.left() - gap;
    let painter = &cell.painter;
    let text = painter.layout_no_wrap(SEA_LEVEL.to_owned(), theme::body(), SEA_COLOR);
    let middle = (row.left() + line_end) / 2.0;
    let half = text.size().x / 2.0 + gap;
    let stroke = egui::Stroke::new(2.0, SEA_COLOR);
    painter.line_segment([pos2(row.left(), y), pos2(middle - half, y)], stroke);
    painter.line_segment([pos2(middle + half, y), pos2(line_end, y)], stroke);
    painter.galley(
        pos2(middle - half + gap, y - text.size().y / 2.0),
        text,
        SEA_COLOR,
    );
    if !cell.live {
        return (false, false);
    }
    let up = widgets::icon_button_at(ui, controls, up_rect, SEA_LEVEL_UP, Icon::Up, false, up);
    let down = widgets::icon_button_at(
        ui,
        controls,
        down_rect,
        SEA_LEVEL_DOWN,
        Icon::Down,
        false,
        down,
    );
    (up.clicked(), down.clicked())
}
