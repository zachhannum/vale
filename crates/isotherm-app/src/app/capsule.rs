//! The run capsule at the middle of the top row: the only run control.

use eframe::egui::{self, Align2, CornerRadius, Rect, Sense, pos2, vec2};
use vale_shell::pad::icons::{self, Icon};
use vale_shell::pad::metrics::{PAD, TOUCH};
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, Controls};

use super::IsothermApp;
use crate::run::CapsuleState;

pub const RUN_CLIMATE: &str = "Run climate";
pub const RUN: &str = "Run";
pub const PAUSE: &str = "Pause";
pub const PLAY: &str = "Play";
pub const RESTART: &str = "Restart";
/// The id of the card of the text of the capsule.
pub const CAPSULE_TEXT: &str = "capsule-text";
/// The warning sign of a failed run, which opens the card of its reason.
pub const SHOW_REASON: &str = "Show reason";
/// The title of the card of the reason of a failed run.
const RUN_FAILED: &str = "Run failed";
/// The id of the card of the reason of a failed run.
pub const FAILURE_CARD: &str = "failure-card";
/// The width of the card of the reason of a failed run.
const FAILURE_WIDTH: f32 = 340.0;

/// The id of the ring of the progress through the model year.
pub const RING: &str = "capsule-ring";
/// The id of the time left in the year, in the ring.
pub const TIME_LEFT: &str = "capsule-time";
/// The radius of the ring, and of the ends of a ring around the time left.
const RING_RADIUS: f32 = 15.0;
/// The space between the ring and the cell.
const RING_INSET: f32 = 3.0;
/// The space between the time left and the ends of its ring.
const RING_TEXT_PAD: f32 = 8.0;

/// The size of the icons of the capsule.
const ICON: f32 = 18.0;
/// The space at each side of the text.
const TEXT_PAD: f32 = 12.0;
/// The space at each side of the text on a compact screen.
const COMPACT_TEXT_PAD: f32 = 6.0;
/// The width of a divider and its space.
const DIVIDER: f32 = 9.0;

/// A part of the capsule, from left to right.
#[derive(Clone, Copy)]
enum Part {
    /// A mark with no tap: the spinner, the check mark, or the warning.
    Mark(Mark),
    /// The amber dot of a result that is out of date.
    Amber,
    Text,
    /// The time left in the year, in the ring.
    Time,
    /// An icon button.
    Button(&'static str, Icon),
    /// A button on the accent color with an icon and a text.
    Accent(&'static str, Option<Icon>),
    Divider,
}

#[derive(Clone, Copy)]
enum Mark {
    Spinner,
    Tick,
    Warning,
}

/// The parts of the capsule. On a compact screen, the capsule fits in the
/// top row: a run has no spinner, and the buttons have no divider.
fn parts(look: &Look) -> Vec<Part> {
    let (state, compact) = (look.state, look.compact);
    use Part::*;
    if compact {
        match state {
            CapsuleState::Preparing | CapsuleState::Running(_) => {
                return vec![
                    Button(PAUSE, Icon::Pause),
                    Text,
                    Button(RESTART, Icon::Restart),
                ];
            }
            CapsuleState::Paused(_) => {
                return vec![
                    Button(PLAY, Icon::Play),
                    Text,
                    Button(RESTART, Icon::Restart),
                ];
            }
            CapsuleState::Failed => {
                return vec![
                    Mark(self::Mark::Warning),
                    Text,
                    Button(RESTART, Icon::Restart),
                ];
            }
            CapsuleState::Computing => return vec![Text],
            _ => {}
        }
    }
    match state {
        CapsuleState::NoRun => vec![Accent(RUN_CLIMATE, Some(Icon::Play))],
        CapsuleState::Running(_) if look.time.is_some() => vec![
            Time,
            Text,
            Button(PAUSE, Icon::Pause),
            Divider,
            Button(RESTART, Icon::Restart),
        ],
        CapsuleState::Preparing | CapsuleState::Running(_) => vec![
            Mark(self::Mark::Spinner),
            Text,
            Button(PAUSE, Icon::Pause),
            Divider,
            Button(RESTART, Icon::Restart),
        ],
        CapsuleState::Paused(_) => vec![
            Button(PLAY, Icon::Play),
            Text,
            Divider,
            Button(RESTART, Icon::Restart),
        ],
        CapsuleState::Stable(_) => vec![Mark(self::Mark::Tick), Text],
        CapsuleState::OutOfDate => vec![Amber, Accent(RUN, Some(Icon::Play))],
        CapsuleState::Failed => vec![
            Mark(self::Mark::Warning),
            Text,
            Divider,
            Accent(RESTART, None),
        ],
        CapsuleState::Computing => vec![Mark(self::Mark::Spinner), Text],
        CapsuleState::Ready => Vec::new(),
    }
}

fn accent_width(ui: &egui::Ui, name: &str, icon: Option<Icon>) -> f32 {
    let icon = if icon.is_some() { ICON + 6.0 } else { 0.0 };
    widgets::text_width(ui, name, theme::body()) + icon + 36.0
}

/// The width of the text of the capsule. A run with a month has the width of
/// its longest month, so the capsule keeps its size through the year.
fn text_width(ui: &egui::Ui, state: CapsuleState, compact: bool) -> f32 {
    if compact && let Some(p) = state.progress() {
        // Two lines: the year, and the month below it.
        let year = widgets::text_width(ui, &format!("Year {}", p.year), theme::body());
        let month = (crate::explore::MONTHS.iter())
            .map(|m| widgets::text_width(ui, m, theme::hint()))
            .fold(0.0, f32::max);
        return year.max(month);
    }
    let label = |state: CapsuleState| match compact {
        true => state.short_text(),
        false => state.text(),
    };
    let width = |state: CapsuleState| widgets::text_width(ui, &label(state), theme::body());
    match state {
        CapsuleState::Running(p) | CapsuleState::Paused(p) => (0..12)
            .map(|month| {
                let day = month * isotherm_sim::STEPS_PER_MONTH;
                let p = crate::run::Progress { day, ..p };
                match state {
                    CapsuleState::Running(_) => CapsuleState::Running(p),
                    _ => CapsuleState::Paused(p),
                }
            })
            .map(width)
            .fold(0.0, f32::max),
        _ => width(state),
    }
}

/// The width of the ring of the time left: the width of "00 min", or of a
/// longer time.
fn time_width(ui: &egui::Ui, time: Option<&str>) -> f32 {
    let w = |t: &str| widgets::text_width(ui, t, theme::hint());
    let text = w("00 min").max(time.map_or(0.0, w));
    (text + 2.0 * RING_TEXT_PAD + 2.0 * RING_INSET).max(TOUCH)
}

/// What the capsule shows: its state, its text, whether it is compact, and
/// the time left in the year while the run goes on.
struct Look {
    state: CapsuleState,
    text: String,
    compact: bool,
    time: Option<String>,
}

impl Look {
    fn part_width(&self, ui: &egui::Ui, part: Part) -> f32 {
        let pad = if self.compact {
            COMPACT_TEXT_PAD
        } else {
            TEXT_PAD
        };
        match part {
            Part::Mark(_) | Part::Button(..) => TOUCH,
            Part::Amber => 28.0,
            Part::Text => text_width(ui, self.state, self.compact) + 2.0 * pad,
            Part::Time => time_width(ui, self.time.as_deref()),
            Part::Accent(name, icon) => accent_width(ui, name, icon),
            Part::Divider => DIVIDER,
        }
    }
}

impl IsothermApp {
    /// What the capsule shows. The compact capsule has no room for the
    /// time left.
    fn capsule_look(&self, ctx: &egui::Context) -> Look {
        let state = self.capsule();
        let compact = self.is_compact(ctx);
        let text = match compact {
            true => state.short_text(),
            false => state.text(),
        };
        let time = match (compact, state) {
            (false, CapsuleState::Running(_)) => {
                self.year_times().1.map(super::panels::duration_text)
            }
            _ => None,
        };
        Look {
            state,
            text,
            compact,
            time,
        }
    }

    /// The width of the run capsule in its state, or 0 while it does not
    /// show.
    pub(super) fn capsule_width(&self, ui: &egui::Ui) -> f32 {
        let look = self.capsule_look(ui.ctx());
        let parts = parts(&look);
        if parts.is_empty() {
            return 0.0;
        }
        let width = |&p: &Part| look.part_width(ui, p);
        parts.iter().map(width).sum::<f32>() + 2.0 * PAD
    }

    /// The run capsule with its middle at `center_x` and its top at `top`.
    /// A tap on its text opens the Model panel. Returns its rect, which is
    /// empty while the capsule does not show.
    pub(super) fn capsule_card(
        &mut self,
        ui: &egui::Ui,
        controls: &mut Controls,
        center_x: f32,
        top: f32,
    ) -> Rect {
        let ctx = ui.ctx().clone();
        let look = self.capsule_look(&ctx);
        if parts(&look).is_empty() {
            self.failure_anchor = None;
            return Rect::from_min_size(pos2(center_x, top), egui::Vec2::ZERO);
        }
        let (state, text, compact) = (look.state, look.text.clone(), look.compact);
        let width = self.capsule_width(ui);
        let rect = Rect::from_min_size(
            pos2(center_x - width / 2.0, top),
            vec2(width, TOUCH + 2.0 * PAD),
        );
        self.cards.push(("capsule", rect));
        let backdrop = self.globe.backdrop();
        let mut action = None;
        // A measure of the Time model button holds the CPU, the GPU, and memory.
        let measuring = crate::bench::busy();
        let mut text_rect = None;
        let mut warning_rect = None;
        let has_reason = self.run_failure().is_some();
        let ring = state.progress().map(|p| p.fraction());
        let mut ring_rect = None;
        widgets::card(
            &ctx,
            backdrop,
            "capsule",
            rect,
            egui::Order::Middle,
            CornerRadius::same(255),
            |ui| {
                let mut x = rect.left() + PAD;
                let y = rect.center().y;
                for (i, part) in parts(&look).into_iter().enumerate() {
                    let w = look.part_width(ui, part);
                    let cell = Rect::from_min_size(pos2(x, y - TOUCH / 2.0), vec2(w, TOUCH));
                    x += w;
                    // The ring of the progress through the year goes around
                    // the first part: the time left, the spinner, Pause, or
                    // Play.
                    if i == 0
                        && let Some(fraction) = ring
                    {
                        paint_ring(ui, cell, fraction);
                        ring_rect = Some(cell);
                    }
                    match part {
                        Part::Time => {
                            let time = look.time.as_deref().unwrap_or_default();
                            let id = ui.id().with(TIME_LEFT);
                            let resp = ui.interact(cell, id, Sense::hover());
                            resp.widget_info(|| {
                                egui::WidgetInfo::labeled(egui::WidgetType::Label, true, time)
                            });
                            ui.painter().text(
                                cell.center(),
                                Align2::CENTER_CENTER,
                                time,
                                theme::hint(),
                                theme::TEXT,
                            );
                        }
                        Part::Mark(Mark::Warning) if has_reason => {
                            let resp = widgets::hit(
                                ui,
                                controls,
                                cell,
                                SHOW_REASON,
                                Sense::click(),
                                true,
                                None,
                            );
                            widgets::fill(ui, cell, &resp, self.failure_card);
                            paint_mark(ui, cell, Mark::Warning);
                            warning_rect = Some(cell);
                            if resp.clicked() {
                                action = Some(Action::ToggleReason);
                            }
                        }
                        Part::Mark(mark) => paint_mark(ui, cell, mark),
                        Part::Amber => {
                            let dot = cell.center();
                            let p = ui.painter();
                            p.circle_filled(dot, 9.0, theme::WARN.gamma_multiply(0.18));
                            p.circle_filled(dot, 5.0, theme::WARN);
                        }
                        Part::Text => {
                            // The id stays while the month in the text
                            // changes.
                            let id = ui.id().with(CAPSULE_TEXT);
                            let resp = ui.interact(cell, id, Sense::click());
                            resp.widget_info(|| {
                                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &text)
                            });
                            widgets::push(ui, controls, cell, &text);
                            widgets::fill(ui, cell, &resp, false);
                            match (compact, state.progress()) {
                                (true, Some(p)) => {
                                    let c = cell.center();
                                    let painter = ui.painter();
                                    painter.text(
                                        c - vec2(0.0, 8.0),
                                        Align2::CENTER_CENTER,
                                        format!("Year {}", p.year),
                                        theme::body(),
                                        theme::TEXT,
                                    );
                                    painter.text(
                                        c + vec2(0.0, 10.0),
                                        Align2::CENTER_CENTER,
                                        crate::explore::MONTHS[p.month()],
                                        theme::hint(),
                                        theme::MUTE,
                                    );
                                }
                                _ => {
                                    ui.painter().text(
                                        cell.center(),
                                        Align2::CENTER_CENTER,
                                        &text,
                                        theme::body(),
                                        theme::TEXT,
                                    );
                                }
                            }
                            text_rect = Some(cell);
                            if resp.clicked() {
                                action = Some(Action::OpenPanel);
                            }
                        }
                        Part::Button(name, icon) => {
                            let enabled = name == PAUSE || !measuring;
                            let resp = widgets::icon_button_at(
                                ui, controls, cell, name, icon, false, enabled,
                            );
                            if resp.clicked() {
                                action = Some(Action::Press(name));
                            }
                        }
                        Part::Accent(name, icon) => {
                            let enabled = name == PAUSE || !measuring;
                            if accent(ui, controls, cell, name, icon, enabled).clicked() {
                                action = Some(Action::Press(name));
                            }
                        }
                        Part::Divider => {
                            let line = Rect::from_center_size(cell.center(), vec2(1.0, 24.0));
                            ui.painter().rect_filled(line, 0.0, theme::divider());
                        }
                    }
                }
            },
        );
        if let Some(cell) = text_rect {
            self.cards.push((CAPSULE_TEXT, cell));
        }
        if let Some(cell) = ring_rect {
            self.cards.push((RING, cell));
        }
        self.failure_anchor = warning_rect;
        match action {
            Some(Action::ToggleReason) => self.failure_card = !self.failure_card,
            Some(Action::OpenPanel) => self.open_model_panel(),
            Some(Action::Press(RUN_CLIMATE | RUN)) => self.start_run(),
            Some(Action::Press(PAUSE)) => self.pause(),
            Some(Action::Press(PLAY)) => self.play(),
            Some(Action::Press(RESTART)) => self.restart(),
            _ => {}
        }
        if self.running() || state == CapsuleState::Computing {
            ctx.request_repaint();
        }
        rect
    }

    /// Opens the Model panel.
    pub fn open_model_panel(&mut self) {
        self.open_panel(super::Panel::Model);
    }

    /// The card of the reason of a failed run below the warning sign of the
    /// capsule, while it is open. A tap outside it closes it.
    pub(super) fn failure_popover(&mut self, ctx: &egui::Context, safe: Rect) {
        let reason = self.run_failure();
        let (Some(anchor), Some(reason)) =
            (self.failure_anchor.filter(|_| self.failure_card), reason)
        else {
            self.failure_card = false;
            return;
        };
        let inset = widgets::menu_inset();
        let width = FAILURE_WIDTH.min(safe.width() - 16.0);
        let text_width = width - 2.0 * inset.x - 2.0 * TEXT_PAD;
        let galley =
            ctx.fonts_mut(|f| f.layout(reason.clone(), theme::body(), theme::MUTE, text_width));
        let title = TOUCH;
        let height = 2.0 * inset.y + title + galley.size().y + TEXT_PAD;
        let left =
            (anchor.center().x - width / 2.0).clamp(safe.left() + 8.0, safe.right() - 8.0 - width);
        let rect = Rect::from_min_size(pos2(left, anchor.bottom() + 16.0), vec2(width, height));
        let pressed = ctx.input(|i| {
            i.pointer
                .any_pressed()
                .then(|| i.pointer.interact_pos())
                .flatten()
        });
        if pressed.is_some_and(|p| !rect.contains(p) && !anchor.contains(p)) {
            self.failure_card = false;
            return;
        }
        self.cards.push((FAILURE_CARD, rect));
        let origin = anchor.center().clamp(rect.min, rect.max);
        let backdrop = widgets::backdrop(ctx);
        widgets::menu_card(ctx, backdrop, FAILURE_CARD, rect, origin, |ui| {
            let inner = rect.shrink2(inset).shrink2(vec2(TEXT_PAD, 0.0));
            let p = ui.painter();
            let mark = Rect::from_min_size(inner.min, vec2(ICON + 4.0, title));
            icons::paint(p, mark, Icon::Warning, ICON + 4.0, theme::WARN);
            p.text(
                pos2(mark.right() + 8.0, mark.center().y),
                Align2::LEFT_CENTER,
                RUN_FAILED,
                theme::body(),
                theme::TEXT,
            );
            p.galley(pos2(inner.left(), inner.top() + title), galley, theme::MUTE);
        });
    }
}

enum Action {
    ToggleReason,
    OpenPanel,
    Press(&'static str),
}

/// A button on the accent color with an icon and a text, in `rect`.
fn accent(
    ui: &egui::Ui,
    controls: &mut Controls,
    rect: Rect,
    name: &str,
    icon: Option<Icon>,
    enabled: bool,
) -> egui::Response {
    let resp = widgets::hit(ui, controls, rect, name, Sense::click(), enabled, None);
    let color = if !enabled {
        theme::ACCENT.gamma_multiply(0.4)
    } else if resp.is_pointer_button_down_on() {
        theme::ACCENT
    } else {
        theme::ACCENT.gamma_multiply(0.8)
    };
    let back = rect.shrink(widgets::HIGHLIGHT_INSET);
    ui.painter().rect_filled(back, theme::capsule(back), color);
    let text_width = widgets::text_width(ui, name, theme::body());
    let icon_width = if icon.is_some() { ICON + 6.0 } else { 0.0 };
    let left = rect.center().x - (text_width + icon_width) / 2.0;
    if let Some(icon) = icon {
        let at = Rect::from_min_size(pos2(left, rect.center().y - ICON / 2.0), vec2(ICON, ICON));
        icons::paint(ui.painter(), at, icon, ICON, theme::CANVAS);
    }
    ui.painter().text(
        pos2(left + icon_width, rect.center().y),
        Align2::LEFT_CENTER,
        name,
        theme::body(),
        theme::CANVAS,
    );
    resp
}

/// The spinner, the check mark, or the warning sign in `rect`.
fn paint_mark(ui: &egui::Ui, rect: Rect, mark: Mark) {
    match mark {
        Mark::Tick => icons::paint(ui.painter(), rect, Icon::Tick, 22.0, theme::ACCENT),
        Mark::Warning => icons::paint(ui.painter(), rect, Icon::Warning, 22.0, theme::WARN),
        Mark::Spinner => {
            // Eight spokes that turn. The ring around them shows the
            // progress through the year.
            let time = ui.input(|i| i.time);
            let turn = (time * 8.0).floor() as usize % 8;
            let c = rect.center();
            for i in 0..8 {
                let angle = (i as f32) * std::f32::consts::TAU / 8.0;
                let dir = vec2(angle.sin(), -angle.cos());
                let alpha = 0.22 + ((i + 8 - turn) % 8) as f32 * 0.11;
                let stroke = egui::Stroke::new(2.2, theme::TEXT.gamma_multiply(alpha));
                ui.painter()
                    .line_segment([c + dir * 4.5, c + dir * 9.5], stroke);
            }
        }
    }
}

/// The ring around `rect`: a faint track, and an arc from the top, clockwise,
/// over `fraction` of the way round. A cell wider than the touch size has a
/// ring in the shape of a pill.
fn paint_ring(ui: &egui::Ui, rect: Rect, fraction: f32) {
    let p = ui.painter();
    let half = (rect.width() / 2.0 - RING_INSET - RING_RADIUS).max(0.0);
    let path = pill_path(rect.center(), half, RING_RADIUS);
    let track = egui::Stroke::new(2.0, theme::TEXT.gamma_multiply(0.15));
    p.add(egui::Shape::closed_line(path.clone(), track));
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction <= 0.0 {
        return;
    }
    let lengths: Vec<f32> = path.windows(2).map(|w| w[0].distance(w[1])).collect();
    let mut left = fraction * lengths.iter().sum::<f32>();
    let mut points = vec![path[0]];
    for (w, len) in path.windows(2).zip(lengths) {
        if left >= len {
            points.push(w[1]);
            left -= len;
        } else {
            points.push(w[0] + (w[1] - w[0]) * (left / len.max(f32::EPSILON)));
            break;
        }
    }
    p.add(egui::Shape::line(
        points,
        egui::Stroke::new(2.5, theme::ACCENT),
    ));
}

/// The outline of a pill with its middle at `c`: two half circles of radius
/// `r` whose centers are `half` to the left and to the right of `c`. It
/// starts at the top middle, goes clockwise, and ends at its start.
fn pill_path(c: egui::Pos2, half: f32, r: f32) -> Vec<egui::Pos2> {
    use std::f32::consts::PI;
    const ARC: usize = 32;
    let mut path = vec![pos2(c.x, c.y - r)];
    for (center, start) in [(c.x + half, -PI / 2.0), (c.x - half, PI / 2.0)] {
        for i in 0..=ARC {
            let a = start + PI * i as f32 / ARC as f32;
            path.push(pos2(center + r * a.cos(), c.y + r * a.sin()));
        }
    }
    path.push(path[0]);
    path
}
