//! The sheet of a compact screen: the panels of all panes as the tabs of
//! one row, with the panel of the last focus open and a Close button. It
//! has three places, the full height, the half height, and the title row,
//! and a drag on its header moves it between them on a spring. In the row
//! layout, the rows of the app are its footer.

use eframe::egui::{self, CornerRadius, Order, Rect, pos2, vec2};
use eframe::egui_wgpu::wgpu;

use super::{BAR_CELL_INSET, BAR_PAD, Bands, Detents, Form, GRABBER_SPACE};
use crate::dock::{self, DockHost, HeaderOut, PaneMode};
use crate::pad::metrics::{PAD, ROW};
use crate::pad::widgets::{self, Controls};
use crate::pad::{motion, theme};

/// The distance that the rows of a sheet reach past its header at each
/// side, so the highlight of a row is `BAR_PAD` inside the sheet, on the
/// line of the highlights of the cells of the footer. The buttons of the
/// header, `PAD` inside it, are on the columns of the cells.
const ROW_OUT: f32 = BAR_CELL_INSET - PAD;
/// The space below the content of a sheet with no footer, which keeps the
/// last row clear of the round corners.
const FOOT: f32 = 12.0;
/// A drag that ends faster than this, in points per second, moves the
/// sheet to the next place in its direction.
const FLICK: f32 = 300.0;
/// The id of the card of the sheet and of the floating card of the rows,
/// so a sheet that opens or closes is the same card.
const CARD: &str = "pad-sheet";

/// The offset of the sheet, which the app keeps.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SheetState {
    /// The distance that the sheet is pulled down from its half height. A
    /// negative distance pulls it up.
    pub offset: f32,
}

/// An app with a dock whose panes show in the sheet.
pub trait SheetHost: DockHost {
    fn sheet_state(&mut self) -> &mut SheetState;
}

/// The places of the sheet in a frame, for its cards.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetLayout {
    pub screen: Rect,
    pub bands: Bands,
    /// `Form::Row` or `Form::Rail`.
    pub form: Form,
    /// The sheet at its place in this frame.
    pub sheet: Option<Rect>,
    /// The rows at the bottom of the sheet.
    pub footer: Option<Rect>,
    /// The floating card of the rows with no sheet.
    pub bar: Option<Rect>,
    /// The corners of the sheet and of the card of the rows.
    pub radius: CornerRadius,
    pub detents: Detents,
}

impl SheetState {
    /// Keeps a sheet at its full height or at its title row there when the
    /// places of the sheet change, such as when the rows change. `last`:
    /// the places of the last frame, if it showed a sheet. The next layout
    /// clamps the offset.
    pub fn pin(&mut self, last: Option<Detents>) {
        if let Some(d) = last {
            if self.offset <= -d.rise + 0.5 {
                self.offset = f32::NEG_INFINITY;
            } else if self.offset >= d.travel - 0.5 {
                self.offset = f32::INFINITY;
            }
        }
    }

    /// Clamps the offset to the places `d`.
    pub fn clamp(&mut self, d: Detents) {
        self.offset = self.offset.clamp(-d.rise, d.travel);
    }

    /// The offset of the sheet on the screen. It follows the offset on a
    /// spring. A sheet that the last frame did not show rises from the
    /// offset `closed`.
    pub fn shown_offset(&self, ctx: &egui::Context, closed: f32) -> f32 {
        let id = spring();
        let pass = ctx.cumulative_pass_nr();
        let seen: Option<u64> = ctx.data(|d| d.get_temp(id.with("seen")));
        ctx.data_mut(|d| d.insert_temp(id.with("seen"), pass));
        if seen.is_none_or(|p| p + 1 < pass) {
            motion::set(ctx, id, closed.max(self.offset));
        }
        motion::points(ctx, id, self.offset, motion::SNAPPY)
    }

    /// Moves the sheet with a drag on `bar`, a part of its header. At the
    /// end of the drag, the sheet goes to a place by the speed of the
    /// drag. A tap moves it to the title row, or from there to the half
    /// height.
    pub fn drag(&mut self, ui: &egui::Ui, bar: &egui::Response, d: Detents) {
        if bar.dragged() {
            self.offset = (self.offset + bar.drag_delta().y).clamp(-d.rise, d.travel);
            motion::set(ui.ctx(), spring(), self.offset);
            ui.ctx().request_repaint();
        }
        let offset = self.offset;
        if bar.drag_stopped() {
            let speed = ui.input(|i| i.pointer.velocity().y);
            motion::kick(ui.ctx(), spring(), offset, speed);
            self.offset = settle(offset, speed, d);
        } else if bar.clicked() {
            self.offset = if offset >= d.travel { 0.0 } else { d.travel };
        }
    }
}

/// The place of a sheet at `offset` after a drag that ends at `speed`, in
/// points per second down: the next place in the direction of a fast
/// drag, or else the nearest of the full height, the half height, and the
/// title row.
pub fn settle(offset: f32, speed: f32, d: Detents) -> f32 {
    let places = [-d.rise, 0.0, d.travel];
    if speed > FLICK {
        places.into_iter().find(|p| *p > offset).unwrap_or(d.travel)
    } else if speed < -FLICK {
        places
            .into_iter()
            .rev()
            .find(|p| *p < offset)
            .unwrap_or(-d.rise)
    } else {
        let near = |p: &f32| (p - offset).abs();
        places
            .into_iter()
            .min_by(|a, b| near(a).total_cmp(&near(b)))
            .unwrap_or(0.0)
    }
}

/// The offset of a sheet that closes. It follows the spring of the sheet
/// down to `closed`. `can_close`: no panel is open, and the layout has
/// the floating card of the rows or the rail. None if no sheet closes.
pub fn closing_offset(ctx: &egui::Context, can_close: bool, closed: f32) -> Option<f32> {
    if !can_close {
        return None;
    }
    let id = spring();
    let pass = ctx.cumulative_pass_nr();
    let seen: Option<u64> = ctx.data(|d| d.get_temp(id.with("seen")));
    if seen.is_none_or(|p| p + 1 < pass) {
        return None;
    }
    let offset = motion::points(ctx, id, closed, motion::SNAPPY);
    if offset >= closed - 0.5 {
        return None;
    }
    ctx.data_mut(|d| d.insert_temp(id.with("seen"), pass));
    Some(offset)
}

/// Raises the sheet to its full height in the next frame, for a field that
/// is under the keyboard. Returns true if the sheet was below its full
/// height.
pub fn raise(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.insert_temp(raise_id(), true));
    ctx.request_repaint();
    ctx.data(|d| d.get_temp(low_id())).unwrap_or(false)
}

fn take_raise(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(raise_id()))
        .unwrap_or(false)
}

fn raise_id() -> egui::Id {
    egui::Id::new("pad-raise-sheet")
}

/// The panel is a sheet below its full height.
fn low_id() -> egui::Id {
    egui::Id::new("pad-sheet-low")
}

/// The spring of the offset of the sheet.
fn spring() -> egui::Id {
    egui::Id::new("pad-sheet-offset")
}

fn bar_pass() -> egui::Id {
    egui::Id::new("pad-bar-pass")
}

/// True if `bar` showed the floating card of the rows in this pass.
pub fn bar_shown(ctx: &egui::Context) -> bool {
    let pass: Option<u64> = ctx.data(|d| d.get_temp(bar_pass()));
    pass == Some(ctx.cumulative_pass_nr())
}

/// The floating card of the rows with no sheet, with the rows that `rows`
/// draws at the place of the footer of the sheet, so a sheet grows up from
/// the card and no cell moves. `closing` is the place of a sheet that
/// closes: the card is there, with no panel, until it reaches the place of
/// the rows.
pub fn bar(
    ctx: &egui::Context,
    backdrop: Option<wgpu::TextureFormat>,
    layout: &SheetLayout,
    closing: Option<Rect>,
    rows: impl FnOnce(&mut egui::Ui),
) {
    let Some(bar) = layout.bar.filter(|_| layout.sheet.is_none()) else {
        return;
    };
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(bar_pass(), pass));
    widgets::card(
        ctx,
        backdrop,
        CARD,
        closing.unwrap_or(bar),
        Order::Middle,
        layout.radius,
        |ui| {
            if let Some(sheet) = closing {
                chrome(ui, sheet, Some(bar));
            }
            rows(ui);
        },
    );
}

/// The sheet beside the rail as it closes, with no panel, down to its
/// title row at `closing`.
pub fn rail_closing(
    ctx: &egui::Context,
    backdrop: Option<wgpu::TextureFormat>,
    layout: &SheetLayout,
    closing: Option<Rect>,
) {
    let Some(sheet) = closing else {
        return;
    };
    widgets::card(
        ctx,
        backdrop,
        CARD,
        sheet,
        Order::Middle,
        layout.radius,
        |ui| chrome(ui, sheet, None),
    );
}

/// The rows of the app in the footer of the sheet.
pub type Footer<'a, H> = &'a mut dyn FnMut(&mut egui::Ui, &mut H, &mut Controls);

/// The sheet of the panel of the last focus, with the panels of all panes
/// as its tabs, and `footer` in the row layout. The tabs do not drag, and
/// the panes do not change. Nothing shows if no panel is open, or if
/// `bar` showed the floating card in this pass: a sheet that a cell of the
/// card opens shows from the next frame, so the cells show once in a frame.
pub fn show<H: SheetHost>(
    ctx: &egui::Context,
    host: &mut H,
    controls: &mut Controls,
    layout: &SheetLayout,
    footer: Footer<'_, H>,
) {
    let Some(rect) = layout.sheet.filter(|_| !bar_shown(ctx)) else {
        return;
    };
    let Some(panel) = host.dock().sheet_panel() else {
        return;
    };
    let Some((i, _)) = host.dock().find(panel) else {
        return;
    };
    let mut head = host.head(panel);
    let glass = widgets::is_glass(ctx);
    let backdrop = host.backdrop();
    let rail = layout.form == Form::Rail;
    let inner = dock::edge_content(rect, layout.screen, layout.bands.left, layout.bands.right);
    // The buttons of the header of the sheet of the rows are on the columns
    // of the cells of the footer. Beside the rail, the buttons of the
    // header are 8 points inside the sheet, and the rows reach
    // `BAR_CELL_INSET` past the header.
    let (header_in, row_out) = match rail {
        true => (theme::ROW_INSET - PAD, BAR_CELL_INSET),
        false => (ROW_OUT, ROW_OUT),
    };
    let inner = inner.shrink2(vec2(header_in, 0.0));
    // The header of a glass sheet starts below the grabber, so the highlight
    // of a tab keeps clear of it.
    let inner = match glass {
        true => Rect::from_min_max(inner.min + vec2(0.0, GRABBER_SPACE), inner.max),
        false => inner,
    };
    // The content ends at the footer, below a line. A sheet that rises from
    // the card comes out from behind the line. A sheet at the bottom of the
    // screen keeps its rows out of the bottom band, and a sheet beside the
    // rail ends `BAR_PAD` above its bottom or above the bottom band.
    let screen = layout.screen;
    let at_bottom = rect.bottom() > screen.bottom() - 0.5;
    let band = screen.bottom() - layout.bands.bottom;
    let end = match layout.footer {
        Some(f) => f.top() - 1.0,
        None if at_bottom => rect.bottom() - layout.bands.bottom.max(FOOT),
        None => rect.bottom().min(band) - BAR_PAD,
    };
    let above = Rect::from_min_max(rect.min, pos2(rect.right(), end));
    let mut out = None;
    widgets::card(
        ctx,
        backdrop,
        CARD,
        rect,
        Order::Middle,
        layout.radius,
        |ui| {
            paint_grabber(ui, rect, above);
            // The rows of the body reach `row_out` past the header.
            let body = Rect::from_min_max(
                pos2(inner.left() - row_out, inner.top()),
                pos2(inner.right() + row_out, end),
            );
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(body)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            child.set_clip_rect(above);
            let header = Rect::from_min_size(inner.min, vec2(inner.width(), ROW));
            out = Some(pane(
                &mut child, host, controls, layout, i, &mut head, header, body,
            ));
            if let Some(footer_rect) = layout.footer {
                paint_footer_line(ui, rect, footer_rect);
                footer(ui, host, controls);
            }
        },
    );
    // The place of the panel is the sheet above its footer.
    host.placed(panel, above);
    if let Some(out) = out {
        if out.close {
            host.dock_mut().close(panel);
            host.dock_ui_mut().menu = None;
        } else if let Some(tab) = out.focus {
            let dock = host.dock_mut();
            if let Some(chosen) = dock.all_tabs().get(tab).copied() {
                dock.show_in_sheet(chosen);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn pane<H: SheetHost>(
    ui: &mut egui::Ui,
    host: &mut H,
    controls: &mut Controls,
    layout: &SheetLayout,
    i: usize,
    head: &mut dock::Head<H>,
    header: Rect,
    body: Rect,
) -> HeaderOut<H::Panel> {
    let d = layout.detents;
    ui.spacing_mut().item_spacing.y = 0.0;
    let mut over = dock::Over::new(ui, head.key);
    let out = dock::pane_header(
        &mut over.ui,
        host,
        controls,
        i,
        head,
        header,
        PaneMode::Sheet,
        true,
    );
    over.ui.advance_cursor_after_rect(header);
    let low = host.sheet_state().offset > -d.rise + 0.5;
    ui.ctx().data_mut(|data| data.insert_temp(low_id(), low));
    if take_raise(ui.ctx()) {
        host.sheet_state().offset = -d.rise;
    }
    if let Some(bar) = &out.bar {
        host.sheet_state().drag(ui, bar, d);
    }
    for tab in out
        .tab_drags
        .iter()
        .filter(|t| t.dragged() || t.drag_stopped())
    {
        host.sheet_state().drag(ui, tab, d);
    }
    if host.sheet_state().offset >= d.travel {
        return out;
    }
    dock::contents(ui, &mut over, host, controls, head, body.bottom());
    out
}

/// The grabber at the top of the sheet `rect`, clipped to `clip`.
fn paint_grabber(ui: &egui::Ui, rect: Rect, clip: Rect) {
    let grabber = Rect::from_center_size(pos2(rect.center().x, rect.top() + 8.5), vec2(36.0, 5.0));
    ui.painter().with_clip_rect(clip).rect_filled(
        grabber,
        theme::capsule(grabber),
        theme::mute().gamma_multiply(0.6),
    );
}

/// The line above the footer of the sheet `rect`. It is `BAR_PAD` inside
/// the sheet, as the highlights of the rows and the cells are.
fn paint_footer_line(ui: &egui::Ui, rect: Rect, footer: Rect) {
    let line = Rect::from_min_max(
        pos2(rect.left() + BAR_PAD, footer.top() - 1.0),
        pos2(rect.right() - BAR_PAD, footer.top()),
    );
    ui.painter().rect_filled(line, 0.0, theme::divider());
}

/// The grabber and the footer line of a sheet with no panel, as it closes
/// down to the floating card `footer`, or beside the rail to its title row.
fn chrome(ui: &egui::Ui, rect: Rect, footer: Option<Rect>) {
    let end = footer.map_or(rect.bottom(), |f| f.top() - 1.0);
    paint_grabber(
        ui,
        rect,
        Rect::from_min_max(rect.min, pos2(rect.right(), end)),
    );
    if let Some(footer) = footer {
        paint_footer_line(ui, rect, footer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const D: Detents = Detents {
        rise: 273.0,
        travel: 248.0,
        closed: 300.0,
    };

    #[test]
    fn a_slow_drag_ends_at_the_nearest_place() {
        assert_eq!(settle(-200.0, 0.0, D), -273.0);
        assert_eq!(settle(-100.0, 0.0, D), 0.0);
        assert_eq!(settle(100.0, 0.0, D), 0.0);
        assert_eq!(settle(200.0, 299.0, D), 248.0);
    }

    #[test]
    fn a_fast_drag_ends_at_the_next_place_in_its_direction() {
        assert_eq!(settle(-200.0, 301.0, D), 0.0);
        assert_eq!(settle(10.0, 301.0, D), 248.0);
        assert_eq!(settle(248.0, 301.0, D), 248.0);
        assert_eq!(settle(200.0, -301.0, D), 0.0);
        assert_eq!(settle(-10.0, -301.0, D), -273.0);
        assert_eq!(settle(-273.0, -301.0, D), -273.0);
    }

    #[test]
    fn a_sheet_at_an_end_stays_at_that_end() {
        let mut s = SheetState { offset: -273.0 };
        s.pin(Some(D));
        assert_eq!(s.offset, f32::NEG_INFINITY);
        s.clamp(Detents { rise: 300.0, ..D });
        assert_eq!(s.offset, -300.0);
        let mut s = SheetState { offset: 248.0 };
        s.pin(Some(D));
        s.clamp(Detents { travel: 200.0, ..D });
        assert_eq!(s.offset, 200.0);
        let mut s = SheetState { offset: 20.0 };
        s.pin(Some(D));
        assert_eq!(s.offset, 20.0);
        s.pin(None);
        assert_eq!(s.offset, 20.0);
    }
}
