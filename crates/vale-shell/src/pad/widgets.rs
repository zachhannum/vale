//! The controls of the pad layout. Each one is at least
//! 44 points on each side.

use eframe::egui::{self, Align2, Color32, CornerRadius, Pos2, Rect, Response, Sense, pos2, vec2};
use eframe::egui_wgpu::wgpu;

use super::icons::{self, Icon};
use super::metrics::{self, Density, PAD, touch};
use super::{motion, theme};
use crate::backdrop::{FLAT_RIM, card_shape, clear_shape, marker, paint_rect};

/// A control that a finger can hit, as the last frame drew it.
#[derive(Clone, Debug, PartialEq)]
pub struct Control {
    pub name: String,
    pub rect: Rect,
}

/// The list of the controls of one frame.
pub type Controls = Vec<Control>;

/// The padding at each side of the text of a segment.
const SEGMENT_PAD: f32 = 14.0;

pub const ICON: f32 = 22.0;

/// The size of the icon of a tool cell at the density.
pub fn icon_size() -> f32 {
    match metrics::density() {
        Density::Pad => ICON,
        Density::Desk => 16.0,
    }
}

/// The height of a row in a panel.
pub const PANEL_ROW: f32 = 48.0;

/// The height of a row in a panel at the density.
pub fn panel_row() -> f32 {
    match metrics::density() {
        Density::Pad => PANEL_ROW,
        Density::Desk => DESK_ROW,
    }
}

/// The height of a row of a panel in the desktop layout.
pub const DESK_ROW: f32 = 34.0;

/// The height of a slider row in a panel at the density.
pub fn slider_height() -> f32 {
    match metrics::density() {
        Density::Pad => PANEL_ROW,
        Density::Desk => 36.0,
    }
}

/// The color of the label of a row with a control: muted in the desktop
/// layout, and the text color on the iPad.
pub fn row_label_color() -> Color32 {
    match metrics::density() {
        Density::Pad => theme::text_color(),
        Density::Desk => theme::mute(),
    }
}

/// The space between two groups of rows in the desktop layout.
pub const GROUP_GAP: f32 = 10.0;

/// The rows of a panel since `begin_groups`, and the layer that draws them.
#[derive(Clone, Default)]
struct Groups {
    layer: Option<egui::LayerId>,
    rows: Vec<Rect>,
}

fn groups_id() -> egui::Id {
    egui::Id::new("pad_groups")
}

/// Starts to collect the rows that the layer of `ui` draws, for the cards
/// of `end_groups`.
pub fn begin_groups(ui: &egui::Ui) {
    let groups = Groups {
        layer: Some(ui.layer_id()),
        rows: Vec::new(),
    };
    ui.ctx().data_mut(|d| d.insert_temp(groups_id(), groups));
}

/// Adds a row to the groups, if `begin_groups` collects the rows of its
/// layer and the row shows.
pub fn note_row(ui: &egui::Ui, rect: Rect) {
    if !ui.is_visible() {
        return;
    }
    ui.ctx().data_mut(|d| {
        let groups = d.get_temp_mut_or_default::<Groups>(groups_id());
        if groups.layer == Some(ui.layer_id()) {
            groups.rows.push(rect);
        }
    });
}

/// True if `begin_groups` collects the rows of the layer of `ui`: the rows
/// are on the cards of a desktop panel.
pub fn in_groups(ui: &egui::Ui) -> bool {
    let layer = ui
        .ctx()
        .data(|d| d.get_temp::<Groups>(groups_id()))
        .and_then(|g| g.layer);
    layer == Some(ui.layer_id())
}

/// Stops to collect the rows, and returns each group: the rows that touch,
/// one below the other.
pub fn end_groups(ctx: &egui::Context) -> Vec<Vec<Rect>> {
    let groups = ctx.data_mut(|d| d.remove_temp::<Groups>(groups_id()));
    let mut out: Vec<Vec<Rect>> = Vec::new();
    for row in groups.map(|g| g.rows).unwrap_or_default() {
        match out.last_mut() {
            Some(last)
                if last
                    .last()
                    .is_some_and(|r| (row.top() - r.bottom()).abs() < 1.0) =>
            {
                last.push(row);
            }
            _ => out.push(vec![row]),
        }
    }
    out
}

/// Ends a group of rows: a gap in the desktop layout, and nothing on the
/// iPad.
pub fn group_break(ui: &mut egui::Ui) {
    if metrics::density() == Density::Desk {
        ui.add_space(GROUP_GAP);
    }
}

/// The height of the heading of a section.
pub const HEADING: f32 = 40.0;

/// The width that a section card adds at each side of the rows, into the
/// margin of the panel.
pub const SECTION_OUT: f32 = 10.0;

/// The inset of the rows from the side of the rows of a panel, in a
/// section card.
pub const SECTION_IN: f32 = 2.0;

/// The inset of the rows from the top and the bottom of a section card.
const SECTION_PAD: f32 = 4.0;

/// The space above a section with no heading.
const SECTION_GAP: f32 = 12.0;

/// The heading of a section of a panel. On the iPad, it is short muted
/// capitals, in line with the labels of the rows of the card below it.
pub fn heading(ui: &mut egui::Ui, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEADING), Sense::hover());
    let (at, text, font, color) = match metrics::density() {
        Density::Pad => (
            pos2(rect.left() + SECTION_IN, rect.bottom() - 8.0),
            text.to_uppercase(),
            theme::semibold(ui.ctx(), 13.0),
            theme::mute(),
        ),
        Density::Desk => (
            pos2(rect.left(), rect.bottom() - 8.0),
            text.to_owned(),
            theme::title(),
            theme::text_color(),
        ),
    };
    ui.painter()
        .text(at, Align2::LEFT_BOTTOM, text, font, color);
}

/// The fill of a section card.
pub fn section_fill() -> Color32 {
    match theme::palette().is_dark() {
        true => Color32::from_white_alpha(9),
        false => Color32::from_black_alpha(9),
    }
}

/// A section of a panel: a heading, if it has a `title`, and the rows that
/// `add` draws. On the iPad, the rows are on a card that extends into the
/// margin of the panel. The desktop layout groups the rows in its own cards.
pub fn section<R>(
    ui: &mut egui::Ui,
    title: Option<&str>,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    if metrics::density() == Density::Desk {
        group_break(ui);
        if let Some(title) = title {
            heading(ui, title);
        }
        return add(ui);
    }
    match title {
        Some(title) => heading(ui, title),
        None => ui.add_space(SECTION_GAP),
    }
    let card_slot = ui.painter().add(egui::Shape::Noop);
    let top = ui.cursor().min;
    let width = ui.available_width();
    let size = vec2(width - 2.0 * SECTION_IN, f32::INFINITY);
    let max = Rect::from_min_size(top + vec2(SECTION_IN, SECTION_PAD), size);
    let inner = ui.scope_builder(egui::UiBuilder::new().max_rect(max), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui)
    });
    let bottom = inner.response.rect.bottom() + SECTION_PAD;
    let card = Rect::from_min_max(
        pos2(top.x - SECTION_OUT, top.y),
        pos2(top.x + width + SECTION_OUT, bottom),
    );
    let fill = egui::Shape::rect_filled(card, CornerRadius::same(14), section_fill());
    ui.painter().set(card_slot, fill);
    ui.advance_cursor_after_rect(Rect::from_min_max(top, pos2(top.x + width, bottom)));
    inner.inner
}

/// Allocates a row of a panel the width of `ui`, and adds it to the groups.
pub fn row_rect(ui: &mut egui::Ui) -> (Rect, Response) {
    row_rect_of(ui, panel_row())
}

/// Allocates a row `height` high, and adds it to the groups.
pub fn row_rect_of(ui: &mut egui::Ui, height: f32) -> (Rect, Response) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    note_row(ui, rect);
    (rect, resp)
}

/// The least space between the label of a row and its control.
pub const LABEL_GAP: f32 = 12.0;

/// The widths and the heights of a row with a label and a control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowSpec {
    /// The width of the label, with the space after it.
    pub label: f32,
    /// The least width of the label column, so the controls of a form line
    /// up.
    pub column: f32,
    /// The least width of the control.
    pub control: f32,
    /// The height of the line of the control.
    pub line: f32,
    /// The height below the line of the control, such as the names of the
    /// ticks of a slider.
    pub below: f32,
    /// The height of the line of the label when the control is below it.
    /// Zero gives `stack_label`.
    pub label_line: f32,
}

impl RowSpec {
    /// A row `panel_row()` high with a label `label` wide, with the gap
    /// after it, and a control at least `control` wide.
    pub fn new(label: f32, control: f32) -> Self {
        RowSpec {
            label,
            column: 0.0,
            control,
            line: panel_row(),
            below: 0.0,
            label_line: 0.0,
        }
    }
}

/// The parts of a row from `row_layout`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowLayout {
    /// The whole row.
    pub rect: Rect,
    /// The label. On one line, it is the label column.
    pub label: Rect,
    /// The room of the control: the rest of the line, or the full width of
    /// the line below the label.
    pub control: Rect,
    /// True if the control is on a line below the label.
    pub stacked: bool,
}

/// True if a label `label` wide, in a column at least `column` wide, and a
/// control `control` wide fit on one line `width` wide. The desktop layout
/// always has one line.
pub fn fits_one_line(width: f32, label: f32, column: f32, control: f32) -> bool {
    metrics::density() == Density::Desk || label <= 0.0 || label.max(column) + control <= width
}

/// The height of the line of a label above its control.
pub fn stack_label(ctx: &egui::Context) -> f32 {
    let row = ctx.fonts_mut(|f| f.row_height(&theme::body()));
    (row + 8.0).max(28.0)
}

/// The height of the row `spec` in a width of `width`.
pub fn row_height(ctx: &egui::Context, width: f32, spec: &RowSpec) -> f32 {
    let lines = spec.line + spec.below;
    if fits_one_line(width, spec.label, spec.column, spec.control) {
        lines
    } else {
        label_line(ctx, spec) + lines
    }
}

fn label_line(ctx: &egui::Context, spec: &RowSpec) -> f32 {
    if spec.label_line > 0.0 {
        spec.label_line
    } else {
        stack_label(ctx)
    }
}

/// Allocates a row the width of `ui` with a label and a control, and adds it
/// to the groups. If the label and the control do not fit on one line, the
/// control goes on a line below the label, at the full width.
pub fn row_layout(ui: &mut egui::Ui, spec: RowSpec) -> RowLayout {
    let width = ui.available_width();
    let height = row_height(ui.ctx(), width, &spec);
    let (rect, _) = row_rect_of(ui, height);
    if fits_one_line(width, spec.label, spec.column, spec.control) {
        let split = rect.left() + spec.label.max(spec.column);
        let line = rect.top()..=rect.top() + spec.line;
        RowLayout {
            rect,
            label: Rect::from_x_y_ranges(rect.left()..=split, line.clone()),
            control: Rect::from_x_y_ranges(split..=rect.right(), line),
            stacked: false,
        }
    } else {
        let label = Rect::from_min_size(rect.min, vec2(width, label_line(ui.ctx(), &spec)));
        let control = Rect::from_min_size(label.left_bottom(), vec2(width, spec.line));
        RowLayout {
            rect,
            label,
            control,
            stacked: true,
        }
    }
}

/// The height of a row of a list, such as the layers, at the density.
pub fn list_row() -> f32 {
    match metrics::density() {
        Density::Pad => PANEL_ROW,
        Density::Desk => metrics::row(),
    }
}

/// The size of the thumb of a switch and of a slider.
pub const THUMB: f32 = 26.0;

/// The padding at the left and the right of the body of a panel.
pub const BODY_PAD: f32 = 16.0;

pub fn text_width(ui: &egui::Ui, text: &str, font: egui::FontId) -> f32 {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, theme::text_color());
    galley.size().x.ceil()
}

/// A color of a control, faded while the control is off.
pub fn fade(color: Color32, enabled: bool) -> Color32 {
    if enabled {
        color
    } else {
        color.gamma_multiply(theme::OFF)
    }
}

/// Makes a rectangle a control. `selected` is the state of a control that
/// stays on. A control that is not enabled takes no touch. A control is not
/// in the list while a scroll area cuts it to less than the touch size.
pub fn hit(
    ui: &egui::Ui,
    controls: &mut Controls,
    rect: Rect,
    name: &str,
    sense: Sense,
    enabled: bool,
    selected: Option<bool>,
) -> Response {
    let sense = if enabled { sense } else { Sense::hover() };
    let resp = ui.interact(rect, ui.id().with(name), sense);
    resp.widget_info(|| match selected {
        Some(on) => egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, on, name),
        None => egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, name),
    });
    if enabled {
        push(ui, controls, rect, name);
    }
    resp
}

/// Adds a control to the list, unless a scroll area cuts it to less than
/// the touch size.
pub fn push(ui: &egui::Ui, controls: &mut Controls, rect: Rect, name: &str) {
    if let Some(rect) = touch_part(rect, touch_clip(ui)) {
        controls.push(Control {
            name: name.to_owned(),
            rect,
        });
    }
}

/// The part of the control `whole` inside `clip`, unless `clip` cuts it to
/// less than the touch size.
fn touch_part(whole: Rect, clip: Rect) -> Option<Rect> {
    let rect = whole.intersect(clip);
    let cut = |whole: f32, part: f32| part < touch().min(whole);
    let cut = cut(whole.width(), rect.width()) || cut(whole.height(), rect.height());
    (rect.is_positive() && !cut).then_some(rect)
}

/// Sets the rows `cover` over a body in the layer `layer` that scrolls under
/// them. The rows take each touch there, so a control of the body below
/// them is only its part below the rows. None: no rows cover a body.
pub fn set_cover(ctx: &egui::Context, cover: Option<(egui::LayerId, Rect)>) {
    ctx.data_mut(|d| d.insert_temp(cover_id(), cover));
}

fn cover_id() -> egui::Id {
    egui::Id::new("pad-cover")
}

/// The part of `ui` where a control can take a touch.
fn touch_clip(ui: &egui::Ui) -> Rect {
    let clip = ui.clip_rect();
    let cover = ui.data(|d| d.get_temp::<Option<(egui::LayerId, Rect)>>(cover_id()));
    match cover.flatten() {
        Some((layer, cover)) if layer == ui.layer_id() && clip.intersects(cover) => {
            let top = clip.top().max(cover.bottom());
            Rect::from_x_y_ranges(clip.x_range(), top..=clip.bottom().max(top))
        }
        _ => clip,
    }
}

/// The space between the highlight of a control and the edge of its touch
/// area. The highlights of two controls that touch have a margin of two times
/// this space.
pub const HIGHLIGHT_INSET: f32 = 2.0;

/// True if `resp` shows its highlight for the pointer: while a press is on
/// it, and in the desktop layout while the pointer is over it.
pub fn hot(resp: &Response) -> bool {
    let hover = metrics::density() == Density::Desk && resp.sense.senses_click() && resp.hovered();
    hover || resp.is_pointer_button_down_on()
}

pub fn fill(ui: &egui::Ui, rect: Rect, resp: &Response, active: bool) {
    if active || hot(resp) {
        let rect = rect.shrink(HIGHLIGHT_INSET);
        ui.painter()
            .rect_filled(rect, control_radius(rect), theme::raise());
    }
}

/// The space between the edge of a menu card and the rect of its rows. A
/// row highlight reaches 8 points past the sides of the rect and sits
/// `HIGHLIGHT_INSET` inside its top and bottom, so each highlight is
/// `theme::ROW_INSET` from the edge of the card.
pub fn menu_inset() -> egui::Vec2 {
    vec2(BODY_PAD, theme::ROW_INSET - HIGHLIGHT_INSET)
}

/// The corner radii of the track of a segmented control at `track`, and of
/// its thumb `inset` points inside it. Both are capsules.
pub fn menu_track_radius(track: Rect, inset: f32) -> (f32, f32) {
    let outer = theme::capsule(track);
    (outer, theme::inner_radius(outer, inset))
}

/// The corner radius of the highlight of a tab at `rect`: a capsule.
pub fn tab_radius(rect: Rect) -> f32 {
    theme::capsule(rect)
}

/// The corner radius of the highlight of a control at `rect`. A square
/// control has a circle, as the controls of Liquid Glass. With the padding
/// of the cards, the circle of a cell at the end of a bar has the center of
/// the round end of the bar. Other controls have the radius of a row.
pub fn control_radius(rect: Rect) -> f32 {
    let square = (rect.width() - rect.height()).abs() < 1.0;
    match square {
        true => theme::capsule(rect),
        false => theme::row_radius(rect),
    }
}

/// Marks the start of the paint of a control that shrinks under a finger.
/// `press_end` shrinks what the control paints after this mark.
pub fn press_start(ui: &egui::Ui) -> egui::layers::ShapeIdx {
    ui.painter().add(egui::Shape::Noop)
}

/// Shrinks the paint of the control `resp` since `start` while a finger is
/// on it, and springs it back after. A wide control shrinks by the same
/// distance as a control of 160 points, not by the same ratio.
pub fn press_end(ui: &egui::Ui, resp: &Response, start: egui::layers::ShapeIdx) {
    let down = resp.is_pointer_button_down_on();
    let scale = motion::press(ui.ctx(), resp.id, down);
    if scale == 1.0 {
        return;
    }
    let side = resp.rect.width().max(resp.rect.height()).max(1.0);
    let scale = 1.0 - (1.0 - scale) * (160.0 / side).min(1.0);
    let end = ui.painter().add(egui::Shape::Noop);
    let transform = motion::about(scale, resp.rect.center());
    ui.ctx().graphics_mut(|g| {
        g.entry(ui.layer_id())
            .transform_range(start, end, transform)
    });
}

/// The thumb of the segmented control `id` at `rect`. The thumb slides
/// on a spring from the item before. `span` is the horizontal extent of
/// the items, and the spring runs in fractions of it, so the thumb moves
/// with the control in a scroll and stays on its item when the control
/// changes width.
pub fn slide_thumb(ui: &egui::Ui, id: egui::Id, span: egui::Rangef, rect: Rect) -> Rect {
    let ctx = ui.ctx();
    let width = span.span().max(1.0);
    let at = |x: f32| (x - span.min) / width;
    let left = motion::value(ctx, id.with("left"), at(rect.left()), motion::BOUNCY);
    let right = motion::value(ctx, id.with("right"), at(rect.right()), motion::BOUNCY);
    let x = |f: f32| span.min + f * width;
    Rect::from_x_y_ranges(x(left)..=x(right), rect.y_range())
}

/// Puts the thumb of `slide_thumb` at `rect`, as when it follows a finger.
/// After that, it slides from `rect`.
pub fn follow_thumb(ui: &egui::Ui, id: egui::Id, span: egui::Rangef, rect: Rect) -> Rect {
    let ctx = ui.ctx();
    let width = span.span().max(1.0);
    let at = |x: f32| (x - span.min) / width;
    motion::set(ctx, id.with("left"), at(rect.left()));
    motion::set(ctx, id.with("right"), at(rect.right()));
    rect
}

/// The padding at the left and the right of the rows of a popover.
pub const POPOVER_PAD: f32 = 16.0;

/// A divider across a popover at the top of the next row.
pub fn popover_divider(ui: &egui::Ui) {
    let y = ui.cursor().top();
    let rect = ui.max_rect().expand2(egui::vec2(POPOVER_PAD, 0.0));
    let line = [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)];
    ui.painter()
        .line_segment(line, egui::Stroke::new(1.0, theme::divider()));
}

/// The move of a press, in points, at which a widget in a list takes the
/// drag or leaves it to the list. It is less than the move at which egui
/// starts a drag, so with small moves the list has not started to scroll.
const DECIDE: f32 = 4.0;

/// Lets a widget in a scrolling list take a drag in some directions only.
/// The widget senses clicks, so egui gives a drag on it to the list, which
/// scrolls with its own motion and momentum, as a drag between the widgets
/// does. When a press that egui gave to the widget moves `DECIDE` points,
/// `takes` tells, from the move, if the drag belongs to the widget. If it
/// does, the widget takes the drag from the list, and `resp.dragged()` and
/// `resp.drag_stopped()` work as for a widget that senses drags, from the
/// next frame on. Each press decides one time. Returns true in the frame
/// that the widget takes the drag.
pub fn take_drag(ui: &egui::Ui, resp: &Response, takes: impl FnOnce(egui::Vec2) -> bool) -> bool {
    if !resp.enabled() || resp.dragged() {
        return false;
    }
    let (down, start, origin, pos) = ui.input(|i| {
        let p = &i.pointer;
        (
            p.primary_down(),
            p.press_start_time(),
            p.press_origin(),
            p.latest_pos(),
        )
    });
    let (Some(start), Some(origin), Some(pos)) = (start, origin, pos) else {
        return false;
    };
    // egui forgets the widget of a press when the press moves far, so the
    // widget notes the press in its first frame, before it moves.
    let (pressed, decided) = (resp.id.with("pressed"), resp.id.with("decided"));
    if resp.is_pointer_button_down_on() && pos.distance(origin) < DECIDE {
        ui.data_mut(|d| d.insert_temp(pressed, start));
    }
    let moved = pos - origin;
    let ours = ui.data(|d| d.get_temp::<f64>(pressed)) == Some(start);
    if !down || !ours || moved.length() < DECIDE {
        return false;
    }
    if ui.data(|d| d.get_temp::<f64>(decided)) == Some(start) {
        return false;
    }
    ui.data_mut(|d| d.insert_temp(decided, start));
    let take = takes(moved);
    if take {
        ui.ctx().set_dragged_id(resp.id);
    }
    take
}

/// True if the move of a press is more to the side than up or down.
pub fn sideways(moved: egui::Vec2) -> bool {
    moved.x.abs() > moved.y.abs()
}

/// A rectangle that takes a tap and a drag.
pub fn drag_area(ui: &egui::Ui, controls: &mut Controls, rect: Rect, name: &str) -> Response {
    hit(
        ui,
        controls,
        rect,
        name,
        Sense::click_and_drag(),
        true,
        None,
    )
}

/// A button with an icon, at a given place.
pub fn icon_button_at(
    ui: &egui::Ui,
    controls: &mut Controls,
    rect: Rect,
    name: &str,
    icon: Icon,
    active: bool,
    enabled: bool,
) -> Response {
    let resp = hit(
        ui,
        controls,
        rect,
        name,
        Sense::click(),
        enabled,
        Some(active),
    );
    let start = press_start(ui);
    fill(ui, rect, &resp, active);
    let color = if active {
        theme::text_color()
    } else {
        theme::mute()
    };
    icons::paint(ui.painter(), rect, icon, icon_size(), fade(color, enabled));
    press_end(ui, &resp, start);
    resp
}

/// The least width of a segment with this label: the label with its padding
/// at each side, and at least a touch target.
pub fn label_segment_width(ui: &egui::Ui, label: &str) -> f32 {
    (text_width(ui, label, theme::body()) + 2.0 * SEGMENT_PAD).max(touch())
}

/// The width of a segmented list with these labels.
pub fn segments_width(ui: &egui::Ui, labels: &[&str]) -> f32 {
    let widths = labels.iter().map(|label| label_segment_width(ui, label));
    widths.sum::<f32>() + 2.0 * PAD
}

/// A segmented list that fills a card. Each item is a label and its enabled
/// state. Returns the item that the user chose.
pub fn segments(
    ui: &egui::Ui,
    controls: &mut Controls,
    items: &[(&str, bool)],
    active: usize,
) -> Option<usize> {
    let card = ui.max_rect();
    let mut left = card.left() + PAD;
    let rects: Vec<Rect> = items
        .iter()
        .map(|&(label, _)| {
            let width = (text_width(ui, label, theme::body()) + 2.0 * SEGMENT_PAD).max(touch());
            let rect = Rect::from_min_size(pos2(left, card.top() + PAD), vec2(width, touch()));
            left += width;
            rect
        })
        .collect();
    let segments: Vec<Segment> = items
        .iter()
        .zip(&rects)
        .map(|(&(label, enabled), &rect)| Segment {
            label,
            name: label,
            touch: rect,
            thumb: rect.shrink(HIGHLIGHT_INSET),
            enabled,
        })
        .collect();
    let id = ui.id().with(("segments", items));
    segment_control(
        ui,
        controls,
        id,
        None,
        &segments,
        theme::body(),
        Some(active),
    )
}

/// The time of the change of a knob or a thumb to glass and back, in
/// seconds.
pub const GLASS_TIME: f32 = 0.16;

/// A held knob or thumb at `rect` as clear Liquid Glass, over the panel of
/// `ui`, with the fill `rest` of the control at rest faded in by `1 - t` on
/// top. `rim` is the rim of the glass, as for `clear_shape`.
pub fn glass_knob(
    ui: &egui::Ui,
    id: egui::Id,
    format: wgpu::TextureFormat,
    rect: Rect,
    rest: Color32,
    t: f32,
    rim: f32,
) {
    let ctx = ui.ctx();
    let to_screen = ctx
        .layer_transform_to_global(ui.layer_id())
        .unwrap_or_default();
    let rect = to_screen * rect;
    let layer = egui::LayerId::new(egui::Order::Tooltip, id.with("glass knob"));
    let painter = ctx.layer_painter(layer);
    let radius = CornerRadius::same(theme::capsule(rect).round() as u8);
    painter.add(marker(egui::Order::Tooltip, rect));
    painter.add(theme::shadow().as_shape(rect, radius));
    let pixels = ctx.pixels_per_point();
    painter.add(clear_shape(format, rect, radius, pixels, rim));
    if t < 1.0 {
        painter.rect_filled(rect, radius, rest.gamma_multiply(1.0 - t));
    }
}

/// One choice of a segmented control.
pub struct Segment<'a> {
    pub label: &'a str,
    /// The control name.
    pub name: &'a str,
    /// The touch area.
    pub touch: Rect,
    /// The place of the thumb when the choice is active.
    pub thumb: Rect,
    pub enabled: bool,
}

/// The track of a control at `rect`, on the layer of `ui`: a capsule of
/// glass with a light fill, or the fill of a track if the cards are not
/// glass.
pub fn paint_glass_track(ui: &egui::Ui, rect: Rect) {
    let radius = theme::capsule(rect);
    let glass = backdrop(ui.ctx());
    if let Some(format) = glass {
        let transform = ui
            .ctx()
            .layer_transform_to_global(ui.layer_id())
            .unwrap_or_default();
        let corners = CornerRadius::same(radius.round() as u8);
        let pixels = ui.ctx().pixels_per_point();
        let mut callback = card_shape(format, transform * rect, corners, pixels, None);
        callback.rect = rect;
        ui.painter().add(callback);
    }
    let fill = match glass {
        Some(_) => theme::glass_track(),
        None => theme::track(),
    };
    ui.painter().rect_filled(rect, radius, fill);
}

/// How much the thumb of a segmented control grows while it is held, as a
/// part of its height: along the track, and across it.
const THUMB_GROW: egui::Vec2 = vec2(0.25, 0.6);

/// A segmented control: the track at `track`, if any, the choices, and a
/// thumb under the active choice. A tap on a choice slides the thumb to it.
/// While a finger holds the thumb, it grows into a pill of clear glass. A
/// drag to the side that starts on the thumb moves the thumb, and at the end
/// of the drag, the choice below the thumb becomes the choice. Returns the
/// choice that the user made.
pub fn segment_control(
    ui: &egui::Ui,
    controls: &mut Controls,
    id: egui::Id,
    track: Option<Rect>,
    items: &[Segment],
    font: egui::FontId,
    active: Option<usize>,
) -> Option<usize> {
    if let Some(track) = track {
        paint_glass_track(ui, track);
    }
    let active = active.filter(|&i| i < items.len());
    let resps: Vec<Response> = items
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let on = active == Some(i);
            hit(
                ui,
                controls,
                s.touch,
                s.name,
                Sense::click(),
                s.enabled,
                Some(on),
            )
        })
        .collect();

    let mut chosen = None;
    let mut target = active;
    if let Some(a) = active {
        let resp = &resps[a];
        take_drag(ui, resp, sideways);
        let first = items[0].thumb.center().x;
        let last = items[items.len() - 1].thumb.center().x;
        let ends = egui::Rangef::new(first.min(last), first.max(last));
        // The choice nearest to the place `x` of the finger.
        let near = |x: f32| {
            (0..items.len())
                .filter(|&i| items[i].enabled || i == a)
                .min_by(|&i, &j| {
                    let d = |k: usize| (items[k].thumb.center().x - x).abs();
                    d(i).total_cmp(&d(j))
                })
                .unwrap_or(a)
        };
        // The place of the finger along the track in the last frame of the
        // drag. The frame where the drag ends can have no place.
        let drag_id = id.with("drag");
        let span = track
            .unwrap_or_else(|| items.iter().fold(Rect::NOTHING, |r, s| r.union(s.thumb)))
            .x_range();
        let dragged = resp.dragged();
        let held = dragged || resp.is_pointer_button_down_on();
        let thumb = match resp.interact_pointer_pos().filter(|_| dragged) {
            Some(p) => {
                let x = ends.clamp(p.x);
                ui.data_mut(|d| d.insert_temp(drag_id, x));
                let n = near(x);
                target = Some(n);
                let size = items[n].thumb.size();
                let rect = Rect::from_center_size(pos2(x, items[n].thumb.center().y), size);
                follow_thumb(ui, id, span, rect)
            }
            None => {
                if resp.drag_stopped() {
                    let x = ui.data_mut(|d| d.remove_temp::<f32>(drag_id));
                    if let Some(n) = x.map(near).filter(|&n| n != a) {
                        chosen = Some(n);
                        target = Some(n);
                    }
                }
                let goal = target.map_or(items[a].thumb, |n| items[n].thumb);
                slide_thumb(ui, id, span, goal)
            }
        };
        let t = ui
            .ctx()
            .animate_bool_with_time(id.with("glass"), held, GLASS_TIME);
        let rect = thumb.expand2(THUMB_GROW * thumb.height() * t / 2.0);
        match backdrop(ui.ctx()).filter(|_| t > 0.0) {
            Some(format) => glass_knob(ui, id, format, rect, theme::raise(), t, FLAT_RIM),
            None => {
                ui.painter()
                    .rect_filled(rect, theme::capsule(rect), theme::raise());
            }
        }
    }

    for (i, (s, resp)) in items.iter().zip(&resps).enumerate() {
        if resp.clicked() && active != Some(i) {
            chosen = Some(i);
        }
        // The label below the thumb is bright, also during a drag.
        let on = target == Some(i);
        let mut color = fade(
            if on {
                theme::text_color()
            } else {
                theme::mute()
            },
            s.enabled,
        );
        if !on && resp.is_pointer_button_down_on() {
            color = color.gamma_multiply(0.5);
        }
        ui.painter().text(
            s.thumb.center(),
            Align2::CENTER_CENTER,
            s.label,
            font.clone(),
            color,
        );
    }
    chosen
}

/// The font of a small segmented control.
fn small_segment_font() -> egui::FontId {
    match metrics::density() {
        Density::Pad => theme::font(13.0),
        Density::Desk => theme::font(12.0),
    }
}

/// The padding of the track of a small segmented control.
const SMALL_TRACK_PAD: f32 = 3.0;

/// The width of a small segmented control with these labels.
pub fn small_segments_width(ui: &egui::Ui, labels: &[&str]) -> f32 {
    let widths = labels
        .iter()
        .map(|label| text_width(ui, label, small_segment_font()) + 24.0);
    widths.sum::<f32>() + 2.0 * SMALL_TRACK_PAD
}

/// A small segmented control on a dark track, for a choice in a row or a
/// title. The track is `rect`, and each item takes a touch of at least the
/// touch size. Returns the item that the user chose.
pub fn small_segments(
    ui: &egui::Ui,
    controls: &mut Controls,
    rect: Rect,
    labels: &[&str],
    active: usize,
) -> Option<usize> {
    small_segments_named(ui, controls, rect, (labels, labels), active)
}

/// A row of a panel with a name at the left and a small segmented control
/// at the right. `row` holds the name, the labels of the choices, and the
/// control names of the choices. Returns the choice that the user tapped.
pub fn segment_row(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    (label, labels, names): (&str, &[&str], &[&str]),
    active: usize,
) -> Option<usize> {
    let w = small_segments_width(ui, labels);
    let gap = text_width(ui, label, theme::body()) + LABEL_GAP;
    let row = row_layout(ui, RowSpec::new(gap, w));
    ui.painter().text(
        row.label.left_center(),
        Align2::LEFT_CENTER,
        label,
        theme::body(),
        theme::text_color(),
    );
    let room = match row.stacked {
        true => row.control,
        false => row.control.with_min_x(row.control.right() - w),
    };
    let seg = Rect::from_center_size(room.center(), vec2(room.width(), 36.0));
    small_segments_named(ui, controls, seg, (labels, names), active)
}

/// A small segmented control whose items have the control names `names`.
pub fn small_segments_named(
    ui: &egui::Ui,
    controls: &mut Controls,
    rect: Rect,
    (labels, names): (&[&str], &[&str]),
    active: usize,
) -> Option<usize> {
    let inner = rect.shrink(SMALL_TRACK_PAD);
    let total: f32 = labels
        .iter()
        .map(|l| text_width(ui, l, small_segment_font()) + 24.0)
        .sum();
    let scale = inner.width() / total.max(1.0);
    let mut left = inner.left();
    let items: Vec<Rect> = labels
        .iter()
        .map(|label| {
            let w = (text_width(ui, label, small_segment_font()) + 24.0) * scale;
            let item = Rect::from_min_size(pos2(left, inner.top()), vec2(w, inner.height()));
            left += w;
            item
        })
        .collect();
    let segments: Vec<Segment> = labels
        .iter()
        .zip(&items)
        .enumerate()
        .map(|(i, (label, &item))| Segment {
            label,
            name: names.get(i).unwrap_or(label),
            touch: Rect::from_center_size(
                item.center(),
                vec2(item.width(), item.height().max(touch())),
            ),
            thumb: item,
            enabled: true,
        })
        .collect();
    let id = ui.id().with(("small-segments", names));
    segment_control(
        ui,
        controls,
        id,
        Some(rect),
        &segments,
        small_segment_font(),
        Some(active),
    )
}

/// The width of a menu button with this text.
pub fn menu_button_width(ui: &egui::Ui, text: &str) -> f32 {
    18.0 + text_width(ui, text, theme::body()) + 6.0 + 18.0 + 12.0
}

/// A button that fills a card and shows a text and a chevron.
pub fn menu_button(
    ui: &egui::Ui,
    controls: &mut Controls,
    name: &str,
    text: &str,
    open: bool,
) -> Response {
    let rect = ui.max_rect();
    let resp = hit(ui, controls, rect, name, Sense::click(), true, Some(open));
    if open || hot(&resp) {
        ui.painter()
            .rect_filled(rect, theme::capsule(rect), theme::raise());
    }
    let at = pos2(rect.left() + 18.0, rect.center().y);
    ui.painter().text(
        at,
        Align2::LEFT_CENTER,
        text,
        theme::body(),
        theme::text_color(),
    );
    let chevron =
        Rect::from_center_size(pos2(rect.right() - 21.0, rect.center().y), vec2(18.0, 18.0));
    icons::paint(ui.painter(), chevron, Icon::Down, 18.0, theme::mute());
    resp
}

/// The space between the edge of a menu of the desktop layout and its items.
pub const MENU_PAD: f32 = 6.0;
/// The height of an item of a menu of the desktop layout.
pub const MENU_ITEM: f32 = 28.0;
/// The space between the edge of the highlight of an item and its text.
pub const MENU_ITEM_PAD: f32 = 10.0;

fn menu_rows_id() -> egui::Id {
    egui::Id::new("menu_rows")
}

/// Draws `add` with the rows of a menu of the desktop layout: each
/// `text_row` is an item `MENU_ITEM` high, its capsule highlight fills the
/// row, and its text is `MENU_ITEM_PAD` in.
pub fn menu_rows<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let ctx = ui.ctx().clone();
    let was = in_menu(&ctx);
    ctx.data_mut(|d| d.insert_temp(menu_rows_id(), true));
    let r = add(ui);
    ctx.data_mut(|d| d.insert_temp(menu_rows_id(), was));
    r
}

/// True inside `menu_rows`.
pub fn in_menu(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp(menu_rows_id())).unwrap_or(false)
}

/// The space between the edge of a row and its content: `MENU_ITEM_PAD`
/// inside `menu_rows`, and else none.
pub fn row_lead(ctx: &egui::Context) -> f32 {
    if in_menu(ctx) { MENU_ITEM_PAD } else { 0.0 }
}

/// A row of a panel or of a menu, with a text. Returns the response of the
/// whole row and its rectangle.
pub fn text_row(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    indent: f32,
    selected: bool,
    enabled: bool,
) -> Response {
    text_row_as(ui, controls, name, name, indent, selected, enabled)
}

/// A `text_row` that shows `text`. `name` is the name of the control.
pub fn text_row_as(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    text: &str,
    indent: f32,
    selected: bool,
    enabled: bool,
) -> Response {
    let menu = in_menu(ui.ctx());
    let (rect, _) = match menu {
        true => row_rect_of(ui, MENU_ITEM),
        false => row_rect(ui),
    };
    let resp = hit(
        ui,
        controls,
        rect,
        name,
        Sense::click(),
        enabled,
        Some(selected),
    );
    if (selected || hot(&resp)) && menu {
        ui.painter()
            .rect_filled(rect, theme::capsule(rect), theme::raise());
    } else if selected || hot(&resp) {
        ui.painter().rect_filled(
            rect.expand2(vec2(8.0, -HIGHLIGHT_INSET)),
            theme::row_radius(rect.shrink2(vec2(0.0, HIGHLIGHT_INSET))),
            theme::raise(),
        );
    }
    let lead = if menu { MENU_ITEM_PAD } else { 0.0 };
    let at = pos2(rect.left() + lead + indent, rect.center().y);
    let color = fade(theme::text_color(), enabled);
    ui.painter()
        .text(at, Align2::LEFT_CENTER, text, theme::body(), color);
    resp
}

/// The corners of a card in `rect`. Each round corner of `radius` gets the
/// largest corner of `radius`, up to half the short side, as the corners of
/// Liquid Glass. On the iPad, it gets at least `theme::CARD_RADIUS`.
pub fn card_radius(rect: Rect, radius: CornerRadius) -> CornerRadius {
    let most = f32::from(radius.nw.max(radius.ne).max(radius.sw).max(radius.se));
    let least = match metrics::density() {
        Density::Pad => theme::CARD_RADIUS,
        Density::Desk => 0.0,
    };
    let round = least.max(most).min(rect.width().min(rect.height()) / 2.0) as u8;
    // A corner that is smaller than the largest corner keeps its radius.
    let pick = |corner: u8| match corner {
        0 => 0,
        c if f32::from(c) < most => c,
        _ => round,
    };
    CornerRadius {
        nw: pick(radius.nw),
        ne: pick(radius.ne),
        sw: pick(radius.sw),
        se: pick(radius.se),
    }
}

/// A button with a text on the accent color. Its right edge and its middle
/// are at `right`.
pub fn accent_button(
    ui: &egui::Ui,
    controls: &mut Controls,
    right: egui::Pos2,
    name: &str,
) -> Response {
    accent_button_in(ui, controls, right, name, true)
}

/// An `accent_button` that is gray and takes no tap while `enabled` is
/// false.
pub fn accent_button_in(
    ui: &egui::Ui,
    controls: &mut Controls,
    right: egui::Pos2,
    name: &str,
    enabled: bool,
) -> Response {
    let width = text_width(ui, name, theme::body()) + 2.0 * 18.0;
    let rect = Rect::from_min_max(
        pos2(right.x - width, right.y - touch() / 2.0),
        pos2(right.x, right.y + touch() / 2.0),
    );
    let resp = hit(ui, controls, rect, name, Sense::click(), enabled, None);
    let start = press_start(ui);
    let (color, text) = match (enabled, hot(&resp)) {
        (false, _) => (theme::raise(), fade(theme::mute(), false)),
        (true, true) => (theme::accent(), theme::on_accent()),
        (true, false) => (theme::accent().gamma_multiply(0.8), theme::on_accent()),
    };
    let back = rect.shrink(HIGHLIGHT_INSET);
    ui.painter().rect_filled(back, theme::capsule(back), color);
    let at = rect.center();
    ui.painter()
        .text(at, Align2::CENTER_CENTER, name, theme::body(), text);
    press_end(ui, &resp, start);
    resp
}

/// A row of a panel that is one button with its text in the middle, in the
/// raised fill of a control.
pub fn button_row(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    enabled: bool,
) -> Response {
    button_row_in(ui, controls, name, enabled, theme::raise())
}

/// A `button_row` in the accent color, for the main action of a panel.
pub fn accent_row(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    enabled: bool,
) -> Response {
    button_row_in(ui, controls, name, enabled, theme::accent())
}

/// The color of a text on `fill`.
pub fn on_fill(fill: Color32) -> Color32 {
    if fill == theme::accent() {
        theme::on_accent()
    } else if fill == theme::raise() {
        theme::text_color()
    } else {
        theme::canvas()
    }
}

/// A button row with this fill color.
pub fn button_row_in(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    enabled: bool,
    fill: Color32,
) -> Response {
    // On the card of a desktop panel, a plain button is a row with the name
    // in the accent color.
    if fill == theme::raise() && metrics::density() == Density::Desk && in_groups(ui) {
        return action_row(ui, controls, name, enabled);
    }
    let (rect, _) = row_rect(ui);
    let resp = hit(ui, controls, rect, name, Sense::click(), enabled, None);
    let start = press_start(ui);
    let back = rect.shrink(HIGHLIGHT_INSET);
    let color = if hot(&resp) {
        fill
    } else {
        fill.gamma_multiply(0.8)
    };
    ui.painter()
        .rect_filled(back, theme::capsule(back), fade(color, enabled));
    let at = rect.center();
    ui.painter().text(
        at,
        Align2::CENTER_CENTER,
        name,
        theme::body(),
        on_fill(fill),
    );
    press_end(ui, &resp, start);
    resp
}
/// A row of a desktop panel that does an action: the name in the accent
/// color at the left, and the highlight of a row under the pointer.
fn action_row(ui: &mut egui::Ui, controls: &mut Controls, name: &str, enabled: bool) -> Response {
    let (rect, _) = row_rect(ui);
    let resp = hit(ui, controls, rect, name, Sense::click(), enabled, None);
    if hot(&resp) {
        ui.painter().rect_filled(
            rect.expand2(vec2(8.0, -HIGHLIGHT_INSET)),
            theme::row_radius(rect.shrink2(vec2(0.0, HIGHLIGHT_INSET))),
            theme::raise(),
        );
    }
    let at = pos2(rect.left(), rect.center().y);
    let color = fade(theme::accent(), enabled);
    ui.painter()
        .text(at, Align2::LEFT_CENTER, name, theme::body(), color);
    resp
}

/// A floating card. A touch on the card does not go to the canvas below it.
/// `backdrop`: the card is glass, with a copy of the canvas in a texture of
/// this format.
pub fn card(
    ctx: &egui::Context,
    backdrop: Option<wgpu::TextureFormat>,
    id: &str,
    rect: Rect,
    order: egui::Order,
    radius: CornerRadius,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    split_card(ctx, backdrop, id, rect, None, order, radius, add_contents);
}

/// A `card` that grows from `origin` and fades in when it appears, as a
/// menu grows from its control.
#[allow(clippy::too_many_arguments)]
pub fn card_from(
    ctx: &egui::Context,
    backdrop: Option<wgpu::TextureFormat>,
    id: &str,
    rect: Rect,
    order: egui::Order,
    radius: CornerRadius,
    origin: Pos2,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let grow = grow(ctx, egui::LayerId::new(order, egui::Id::new(id)), origin);
    any_card(
        ctx,
        backdrop,
        id,
        rect,
        None,
        order,
        radius,
        Some(grow),
        None,
        add_contents,
    );
}

/// The growth of a card that appears: its opacity and its transform. The
/// transform goes on `layer`, so touches follow the card.
#[derive(Clone, Copy)]
pub struct Grow {
    pub opacity: f32,
    pub transform: egui::emath::TSTransform,
}

/// Grows the layer of a card from `origin` while the card appears.
pub fn grow(ctx: &egui::Context, layer: egui::LayerId, origin: Pos2) -> Grow {
    let t = motion::appear(ctx, layer.id.with("appear"));
    let transform = if t == 1.0 {
        egui::emath::TSTransform::IDENTITY
    } else {
        motion::about(
            motion::APPEAR_SCALE + (1.0 - motion::APPEAR_SCALE) * t,
            origin,
        )
    };
    ctx.set_transform_layer(layer, transform);
    motion::keep(ctx, layer, origin);
    Grow {
        opacity: t.clamp(0.0, 1.0),
        transform,
    }
}

/// A form card in the foreground, over a clear layer that takes each touch
/// outside the card. The card grows from its middle and fades in, and a
/// `sheet` slides up from the bottom edge of `screen`. After the form
/// closes, the card shrinks and fades out, or the sheet slides down.
#[allow(clippy::too_many_arguments)]
pub fn form_card(
    ctx: &egui::Context,
    id: &str,
    screen: Rect,
    rect: Rect,
    radius: CornerRadius,
    sheet: bool,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let order = egui::Order::Foreground;
    let scrim_id = egui::Id::new(id).with("scrim");
    let scrim = egui::LayerId::new(order, scrim_id);
    motion::under_fill(ctx);
    // The layer covers the whole screen, also the safe area.
    let whole = ctx.viewport_rect().union(screen);
    egui::Area::new(scrim_id)
        .order(order)
        .fixed_pos(whole.min)
        .constrain_to(whole)
        .constrain(false)
        .fade_in(false)
        .show(ctx, |ui| {
            ui.allocate_exact_size(whole.size(), Sense::click_and_drag());
        });
    let layer = egui::LayerId::new(order, egui::Id::new(id));
    let grow = if sheet {
        let t = motion::appear_on(ctx, layer.id.with("appear"), motion::SNAPPY);
        let distance = screen.bottom() - rect.top();
        let transform = egui::emath::TSTransform::from_translation(vec2(0.0, (1.0 - t) * distance));
        ctx.set_transform_layer(layer, transform);
        motion::keep_with(ctx, layer, rect.center(), motion::Exit::Slide(distance));
        Grow {
            opacity: 1.0,
            transform,
        }
    } else {
        grow(ctx, layer, rect.center())
    };
    any_card(
        ctx,
        backdrop(ctx),
        id,
        rect,
        None,
        order,
        radius,
        Some(grow),
        None,
        add_contents,
    );
    // The layer that takes the touches is above the chrome. The card is its
    // sublayer, so the card is just above it, also if a layer with the name
    // of the card showed before.
    ctx.move_to_top(scrim);
    ctx.set_sublayer(scrim, layer);
}

/// A `card` that a capsule joins with a smooth outline when the cards are
/// glass, such as the dock and its handle.
#[allow(clippy::too_many_arguments)]
pub fn card_with_blob(
    ctx: &egui::Context,
    backdrop: Option<wgpu::TextureFormat>,
    id: &str,
    rect: Rect,
    order: egui::Order,
    radius: CornerRadius,
    blob: Option<Rect>,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    any_card(
        ctx,
        backdrop,
        id,
        rect,
        None,
        order,
        radius,
        None,
        blob,
        add_contents,
    );
}

/// A `card` in two parts, one above `gap` and one below it. The gap is
/// not a part of the card, and it takes no touch.
#[allow(clippy::too_many_arguments)]
pub fn split_card(
    ctx: &egui::Context,
    backdrop: Option<wgpu::TextureFormat>,
    id: &str,
    rect: Rect,
    gap: Option<egui::Rangef>,
    order: egui::Order,
    radius: CornerRadius,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    any_card(
        ctx,
        backdrop,
        id,
        rect,
        gap,
        order,
        radius,
        None,
        None,
        add_contents,
    );
}

#[allow(clippy::too_many_arguments)]
fn any_card(
    ctx: &egui::Context,
    backdrop: Option<wgpu::TextureFormat>,
    id: &str,
    rect: Rect,
    gap: Option<egui::Rangef>,
    order: egui::Order,
    radius: CornerRadius,
    grow: Option<Grow>,
    blob: Option<Rect>,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let gap = gap.filter(|g| g.min > rect.top() && g.max < rect.bottom());
    let shape = |part: Rect| card_radius(part, radius);
    egui::Area::new(egui::Id::new(id))
        .order(order)
        .fixed_pos(rect.min)
        // A drag on the card goes to its controls, and the card stays in
        // its place.
        .movable(false)
        // A sheet paints past the safe area, to the bottom of the screen.
        // `constrain_to` also turns on the constraint, which moves the card
        // by the change of its size during a drag of the sheet.
        .constrain_to(ctx.viewport_rect())
        .constrain(false)
        .fade_in(false)
        .sizing_pass(false)
        .show(ctx, |ui| {
            let sense = match gap {
                Some(_) => Sense::hover(),
                None => Sense::click_and_drag(),
            };
            let (rect, _) = ui.allocate_exact_size(rect.size(), sense);
            if let Some(grow) = grow {
                ui.multiply_opacity(grow.opacity);
            }
            // The glass shows what the frame drew below this order, without
            // the shadow.
            if backdrop.is_some() {
                ui.painter().add(marker(order, rect));
            }
            let parts = match gap {
                Some(g) => vec![
                    Rect::from_x_y_ranges(rect.x_range(), rect.top()..=g.min),
                    Rect::from_x_y_ranges(rect.x_range(), g.max..=rect.bottom()),
                ],
                None => vec![rect],
            };
            let shapes: Vec<(Rect, CornerRadius)> = parts.iter().map(|&p| (p, shape(p))).collect();
            ctx.data_mut(|d| d.insert_temp(card_shapes_id(ui.layer_id()), shapes));
            for (i, &part) in parts.iter().enumerate() {
                if gap.is_some() {
                    ui.interact(part, ui.id().with(("part", i)), Sense::click_and_drag());
                }
                ui.painter()
                    .add(theme::shadow().as_shape(part, shape(part)));
            }
            for &part in &parts {
                if let Some(format) = backdrop {
                    // The glass draws at the place of the card after the
                    // transform of its layer. egui moves the rect of the
                    // callback with the layer.
                    let place = grow.map_or(part, |g| g.transform * part);
                    let pixels = ctx.pixels_per_point();
                    let mut callback = card_shape(format, place, shape(part), pixels, blob);
                    callback.rect = paint_rect(part, blob);
                    ui.painter().add(callback);
                }
                ui.painter()
                    .rect_filled(part, shape(part), card_fill(backdrop.is_some()));
            }
            let layout = egui::Layout::top_down(egui::Align::Min);
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
            ui.set_clip_rect(rect);
            theme::apply(&mut ui);
            add_contents(&mut ui);
        });
}

/// A card for a menu, with rows from the top, that grows from `origin`.
/// The rows are `menu_inset` inside the card.
pub fn menu_card(
    ctx: &egui::Context,
    backdrop: Option<wgpu::TextureFormat>,
    id: &str,
    rect: Rect,
    origin: Pos2,
    contents: impl FnOnce(&mut egui::Ui),
) {
    let radius = theme::CARD_RADIUS.into();
    let order = egui::Order::Foreground;
    card_from(ctx, backdrop, id, rect, order, radius, origin, |ui| {
        let inner = rect.shrink2(menu_inset());
        let layout = egui::Layout::top_down(egui::Align::Min);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        contents(&mut ui);
    });
}

/// True if the cards are glass.
pub fn is_glass(ctx: &egui::Context) -> bool {
    backdrop(ctx).is_some()
}

fn backdrop_id() -> egui::Id {
    egui::Id::new("pad-backdrop")
}

/// Keeps the texture format of the glass for this frame, for the
/// cards that controls open, or `None` with no glass.
pub fn set_backdrop(ctx: &egui::Context, format: Option<wgpu::TextureFormat>) {
    ctx.data_mut(|data| data.insert_temp(backdrop_id(), format));
}

/// The fill of a card. `backdrop`: the card is glass.
fn card_shapes_id(layer: egui::LayerId) -> egui::Id {
    egui::Id::new(("card-shapes", layer))
}

/// The rect and the corner radii of the part of the card of the layer
/// `layer` at `pos`, if the layer is a card.
pub fn card_at(
    ctx: &egui::Context,
    layer: egui::LayerId,
    pos: egui::Pos2,
) -> Option<(Rect, CornerRadius)> {
    let shapes = ctx.data(|d| d.get_temp::<Vec<(Rect, CornerRadius)>>(card_shapes_id(layer)))?;
    shapes.into_iter().find(|(rect, _)| rect.contains(pos))
}

pub fn card_fill(backdrop: bool) -> Color32 {
    match backdrop {
        true => theme::glass(),
        false => theme::card(),
    }
}

/// Paints a card at `rect` with `painter`, whose layer has `order`: the
/// shadow, the glass if the cards are glass, and the fill. It is for a card
/// with no area of its own, such as a bubble. `transform`: the transform of
/// the layer, which the glass follows.
pub fn paint_card(
    painter: &egui::Painter,
    order: egui::Order,
    rect: Rect,
    radius: impl Into<CornerRadius>,
    transform: egui::emath::TSTransform,
) {
    let radius = radius.into();
    let backdrop = backdrop(painter.ctx());
    if backdrop.is_some() {
        painter.add(marker(order, rect));
    }
    painter.add(theme::shadow().as_shape(rect, radius));
    if let Some(format) = backdrop {
        let pixels = painter.ctx().pixels_per_point();
        let mut callback = card_shape(format, transform * rect, radius, pixels, None);
        callback.rect = rect;
        painter.add(callback);
    }
    painter.rect_filled(rect, radius, card_fill(backdrop.is_some()));
}

/// Paints a lifted row at `rect` as a glass card on the layer of
/// `painter`. It hides the rows below it.
pub fn paint_lifted(painter: &egui::Painter, rect: Rect, radius: impl Into<CornerRadius>) {
    let layer = painter.layer_id();
    let transform = painter.ctx().layer_transform_to_global(layer);
    paint_card(
        painter,
        layer.order,
        rect,
        radius,
        transform.unwrap_or_default(),
    );
}

/// The texture format of the glass, as `set_backdrop` keeps it.
pub fn backdrop(ctx: &egui::Context) -> Option<wgpu::TextureFormat> {
    ctx.data(|data| data.get_temp(backdrop_id())).flatten()
}

/// The size of the track of a switch.
const SWITCH: egui::Vec2 = vec2(50.0, 30.0);

/// A switch in a row of a panel: the name at the left, and the track with
/// its thumb at the right. `label` is the name on screen. A tap on the row
/// changes `on`. Returns true if the user changed it.
pub fn switch_row(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    label: &str,
    on: &mut bool,
) -> bool {
    switch_row_enabled(ui, controls, name, label, on, true)
}

/// A `switch_row` that is dim and does not change while `enabled` is
/// false.
pub fn switch_row_enabled(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    label: &str,
    on: &mut bool,
    enabled: bool,
) -> bool {
    let gap = text_width(ui, label, theme::body()) + LABEL_GAP;
    let row = row_layout(ui, RowSpec::new(gap, switch_size().x));
    let rect = row.rect;
    let resp = hit(ui, controls, rect, name, Sense::click(), enabled, Some(*on));
    let changed = resp.clicked();
    if changed {
        *on = !*on;
    }
    let mut track = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    if !enabled {
        track.multiply_opacity(theme::OFF);
    }
    paint_switch(&track, resp.id, row.control.right_center(), *on);
    let at = row.label.left_center();
    let color = fade(row_label_color(), enabled);
    ui.painter()
        .text(at, Align2::LEFT_CENTER, label, theme::body(), color);
    changed
}

/// The width of the track of a switch on the iPad.
pub const SWITCH_WIDTH: f32 = SWITCH.x;

/// The size of the track of a switch in the desktop layout.
const DESK_SWITCH: egui::Vec2 = vec2(26.0, 15.0);

/// The size of the track of a switch at the density.
pub fn switch_size() -> egui::Vec2 {
    match metrics::density() {
        Density::Pad => SWITCH,
        Density::Desk => DESK_SWITCH,
    }
}

/// The track and the thumb of a switch, with the middle of its right edge
/// at `right`. The thumb of the switch `id` slides on a spring.
pub fn paint_switch(ui: &egui::Ui, id: egui::Id, right: Pos2, on: bool) {
    let y = right.y;
    let t = motion::toggle(ui.ctx(), id.with("switch"), on);
    if metrics::density() == Density::Desk {
        paint_desk_switch(ui, right, t);
        return;
    }
    let track = Rect::from_min_size(pos2(right.x - SWITCH.x, y - SWITCH.y / 2.0), SWITCH);
    let reach = (SWITCH.x - SWITCH.y) / 2.0;
    let color = theme::raise().lerp_to_gamma(theme::accent(), t.clamp(0.0, 1.0));
    let x = track.center().x - reach + 2.0 * reach * t;
    let painter = ui.painter();
    painter.rect_filled(track, SWITCH.y / 2.0, theme::track());
    painter.rect_filled(track, SWITCH.y / 2.0, color);
    painter.circle_filled(
        pos2(x, y + 1.0),
        THUMB / 2.0 + 1.0,
        Color32::from_black_alpha(70),
    );
    painter.circle_filled(pos2(x, y), THUMB / 2.0, theme::text_color());
}

/// The small switch of the desktop layout: a muted thumb on the track
/// while off, and a thumb in the color on the accent while on. `t` runs
/// from 0 (off) to 1 (on).
fn paint_desk_switch(ui: &egui::Ui, right: Pos2, t: f32) {
    let size = DESK_SWITCH;
    let track = Rect::from_min_size(pos2(right.x - size.x, right.y - size.y / 2.0), size);
    let thumb = size.y - 4.0;
    let reach = (size.x - size.y) / 2.0;
    let t = t.clamp(0.0, 1.0);
    let x = track.center().x - reach + 2.0 * reach * t;
    let painter = ui.painter();
    let radius = size.y / 2.0;
    painter.rect_filled(track, radius, theme::track());
    painter.rect_filled(track, radius, theme::accent().gamma_multiply(t));
    let knob = theme::mute().lerp_to_gamma(theme::on_accent(), t);
    painter.circle_filled(pos2(x, right.y), thumb / 2.0, knob);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_has_round_cells_and_an_even_inset() {
        let cell = Rect::from_min_size(Pos2::ZERO, vec2(40.0, 40.0));
        let tab = Rect::from_min_size(Pos2::ZERO, vec2(140.0, 40.0));
        let row = Rect::from_min_size(Pos2::ZERO, vec2(240.0, 56.0));
        assert_eq!(control_radius(cell), 20.0);
        assert_eq!(control_radius(tab), 20.0);
        assert_eq!(control_radius(row), theme::ROW_RADIUS);
        assert_eq!(tab_radius(tab), 20.0);
        // A row highlight reaches 8 points past the sides of the rows, and
        // sits `HIGHLIGHT_INSET` inside their top and bottom.
        let inset = menu_inset();
        assert_eq!(inset.x - 8.0, theme::ROW_INSET);
        assert_eq!(inset.y + HIGHLIGHT_INSET, theme::ROW_INSET);
        assert_eq!(menu_track_radius(tab, 4.0), (20.0, 16.0));
    }

    #[test]
    fn a_row_is_concentric_with_its_card() {
        assert_eq!(theme::ROW_RADIUS + theme::ROW_INSET, theme::CARD_RADIUS);
        let wide = Rect::from_min_size(Pos2::ZERO, vec2(200.0, 30.0));
        assert_eq!(theme::capsule(wide), 15.0);
        assert_eq!(theme::row_radius(wide), 15.0);
        assert_eq!(theme::inner_radius(15.0, 4.0), 11.0);
        assert_eq!(theme::inner_radius(3.0, 4.0), 0.0);
    }

    #[test]
    fn a_card_has_the_corners_of_the_rim_or_is_a_capsule() {
        let panel = Rect::from_min_size(Pos2::ZERO, vec2(320.0, 400.0));
        let card = CornerRadius::same(14);
        assert_eq!(card_radius(panel, card), CornerRadius::same(28));
        // A card 44 points high is a capsule.
        let bar = Rect::from_min_size(Pos2::ZERO, vec2(200.0, 44.0));
        assert_eq!(card_radius(bar, card), CornerRadius::same(22));
        // A larger corner stays.
        let sheet = CornerRadius::same(theme::SHEET_GLASS_RADIUS as u8);
        assert_eq!(card_radius(panel, sheet), sheet);
        // A corner at the edge of the screen stays square.
        let edge = CornerRadius {
            nw: 0,
            sw: 0,
            ..card
        };
        let round = card_radius(panel, edge);
        assert_eq!((round.nw, round.sw, round.ne, round.se), (0, 0, 28, 28));
        // A smaller corner, such as the corner at the hinge, stays.
        let hinge = CornerRadius {
            sw: theme::HINGE_RADIUS as u8,
            ..CornerRadius::same(28)
        };
        let round = card_radius(panel, hinge);
        assert_eq!((round.nw, round.sw, round.ne, round.se), (28, 6, 28, 28));
    }

    #[test]
    fn a_thumb_stays_on_its_item_when_the_control_changes_width() {
        let ctx = egui::Context::default();
        let id = egui::Id::new("thumb");
        let mut thumb = Rect::NOTHING;
        for width in [300.0, 200.0] {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let span = egui::Rangef::new(10.0, 10.0 + width);
                let item = Rect::from_x_y_ranges(10.0 + width / 2.0..=10.0 + width, 0.0..=44.0);
                thumb = slide_thumb(ui, id, span, item);
            });
            out.textures_delta.clear();
        }
        assert_eq!(thumb.x_range(), egui::Rangef::new(110.0, 210.0));
    }

    #[test]
    fn a_card_with_no_glass_takes_the_touches_on_it() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(200.0, 100.0));
        let mut inner = Rect::NOTHING;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let radius = CornerRadius::same(14);
            card(
                ui.ctx(),
                None,
                "card",
                rect,
                egui::Order::Middle,
                radius,
                |ui| {
                    inner = ui.max_rect();
                },
            );
        });
        out.textures_delta.clear();
        assert_eq!(inner, rect);
        assert!(ctx.layer_id_at(rect.center()).is_some());
    }

    /// The layout of a row with a label 100 wide and a control 150 wide in
    /// a ui `width` wide.
    fn layout(width: f32) -> RowLayout {
        let ctx = egui::Context::default();
        let mut layout = None;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.set_max_width(width);
            layout = Some(row_layout(ui, RowSpec::new(100.0, 150.0)));
        });
        out.textures_delta.clear();
        layout.unwrap()
    }

    #[test]
    fn a_row_that_fits_has_one_line() {
        let row = layout(300.0);
        assert!(!row.stacked);
        assert_eq!(row.rect.height(), PANEL_ROW);
        assert_eq!(row.label.right(), row.control.left());
        assert_eq!(row.control.right(), row.rect.right());
        assert_eq!(row.control.height(), PANEL_ROW);
    }

    #[test]
    fn a_narrow_row_puts_the_control_below_the_label() {
        let row = layout(200.0);
        assert!(row.stacked);
        assert_eq!(row.label.bottom(), row.control.top());
        assert_eq!(row.control.width(), row.rect.width());
        assert_eq!(row.control.height(), PANEL_ROW);
        assert_eq!(row.rect.height(), row.label.height() + PANEL_ROW);
    }

    #[test]
    fn the_desktop_never_stacks_a_row() {
        metrics::set_density(Density::Desk);
        let row = layout(200.0);
        metrics::set_density(Density::Pad);
        assert!(!row.stacked);
    }
}
