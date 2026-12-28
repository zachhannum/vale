//! The Cross section tool of the world workspace: the line on the canvas, and
//! the card with the ground and the rock layers below the line.

use eframe::egui::{self, Color32, Key, Modifiers, Pos2, Rect, Stroke, pos2, vec2};
use vale_shell::pad::icons::Icon;
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, Controls};
use vale_sphere::measure::densify_great_circle;

use super::AppState;
use super::pad::geometry::{GAP, Rects, TOUCH, WidthClass};
use crate::furniture::nice;
use crate::globe::math::{V3, dir_to_lonlat, lonlat_to_dir};
use crate::globe::rock_tiles::{self, solid_color};
use crate::globe::section::{self, Column, Grab, Profile};
use crate::globe::vertex::VertexEvent;
use crate::globe::{Globe, Tool};
use crate::measure::DENSIFY_DEG;
use crate::world;

/// The button of the card that clears the line.
pub const CLOSE: &str = "Close cross section";
/// The names of the two ends, on the canvas and on the card.
pub const ENDS: [&str; 2] = ["A", "B"];

/// The names of the colors of the legend.
pub const SOFT: &str = "Soft";
pub const HARD: &str = "Hard";
pub const PLAIN: &str = "Plain";

/// The height of the colors of the legend.
const SWATCH: f32 = 10.0;
/// The least width of the card between the two cards of the top row.
const ROW_WIDTH: f32 = 320.0;
/// The largest width of the card.
const WIDTH: f32 = 640.0;
/// The height of the card, and its height on a compact screen.
const HEIGHTS: [f32; 2] = [200.0, 160.0];
/// The height of the card on a short screen, where the card covers more than
/// half of the canvas.
const LEAST_HEIGHT: f32 = 124.0;
/// The width of the heights at the left of the picture.
const SCALE: f32 = 52.0;
/// The smallest height that the picture shows, in meters.
const LEAST_SPAN: f64 = 200.0;
const PLAIN_ROCK: Color32 = {
    let [r, g, b] = rock_tiles::PLAIN_ROCK;
    Color32::from_rgb(r, g, b)
};
const SEA: Color32 = Color32::from_rgb(110, 160, 205);

/// The line of the section on the screen.
pub struct ScreenLine {
    ends: [Option<Pos2>; 2],
    parts: Vec<Vec<Pos2>>,
}

impl ScreenLine {
    pub fn new(globe: &Globe, pixels_per_point: f32) -> Option<ScreenLine> {
        let line = globe.section.line()?;
        Some(ScreenLine {
            ends: line.map(|end| globe.project(end)),
            parts: screen_parts(globe, line, pixels_per_point),
        })
    }

    pub fn grab(&self, pos: Pos2) -> Option<Grab> {
        section::grab(self.ends, &self.parts, pos)
    }
}

fn screen_parts(globe: &Globe, line: [V3; 2], pixels_per_point: f32) -> Vec<Vec<Pos2>> {
    let ends = line.map(|dir| {
        let (lon, lat) = dir_to_lonlat(dir);
        [lon, lat]
    });
    let path = densify_great_circle(&ends, DENSIFY_DEG, false);
    let path: Vec<V3> = path.iter().map(|p| lonlat_to_dir(p[0], p[1])).collect();
    globe.screen_lines(globe.rect, pixels_per_point, &path)
}

/// Goes back to Pan if the rock overlay does not show, because the tool has
/// its cell only while the overlay shows.
pub fn sync(state: &mut AppState) {
    let globe = &mut state.globe;
    if globe.sectioning() && !globe.rock_overlay() {
        globe.tool = Tool::Pan;
    }
}

/// Reads the taps and the drags of the tool.
pub fn poll(state: &mut AppState, pixels_per_point: f32) {
    let globe = &mut state.globe;
    let events = std::mem::take(&mut globe.section.press.events);
    if !globe.sectioning() {
        globe.section.drag_end();
        return;
    }
    for event in events {
        let place = |pos| globe.unproject(pos);
        match event {
            VertexEvent::Tap { pos, .. } => {
                if let Some(at) = place(pos) {
                    globe.section.tap(at);
                }
            }
            VertexEvent::DragStart { pos, .. } => {
                let line = ScreenLine::new(globe, pixels_per_point);
                let grab = line.and_then(|line| line.grab(pos));
                if let Some(at) = place(pos) {
                    globe.section.drag_start(grab, at);
                }
            }
            VertexEvent::Drag { pos } => {
                if let Some(at) = place(pos) {
                    globe.section.drag_to(at);
                }
            }
            VertexEvent::DragEnd { .. } => globe.section.drag_end(),
            VertexEvent::Cancel => globe.section.drag_cancel(),
        }
    }
}

/// While Cross section is the tool, Escape clears the line.
pub fn keys(ui: &egui::Ui, state: &mut AppState) {
    if !state.globe.sectioning() || ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        state.globe.section.clear();
    }
}

/// Draws the line and its two ends on the canvas, while the rock overlay
/// shows.
pub fn overlay(painter: &egui::Painter, globe: &Globe) {
    if !globe.rock_overlay() {
        return;
    }
    let ppp = painter.ctx().pixels_per_point();
    let shadow = Stroke::new(4.5, Color32::from_black_alpha(110));
    let accent = Stroke::new(2.5, theme::accent());
    let Some(line) = globe.section.line() else {
        let start = globe.section.start().filter(|_| globe.sectioning());
        let Some(start) = start else {
            return;
        };
        if let Some(cursor) = globe.input_pos().and_then(|pos| globe.unproject(pos)) {
            let dash = Stroke::new(1.5, Color32::from_white_alpha(200));
            for part in screen_parts(globe, [start, cursor], ppp) {
                painter.extend(egui::Shape::dashed_line(&part, dash, 6.0, 4.0));
            }
        }
        end_mark(painter, globe, start, ENDS[0]);
        return;
    };
    let parts = screen_parts(globe, line, ppp);
    for stroke in [shadow, accent] {
        for part in &parts {
            painter.line(part.clone(), stroke);
        }
    }
    for (end, name) in line.into_iter().zip(ENDS) {
        end_mark(painter, globe, end, name);
    }
}

fn end_mark(painter: &egui::Painter, globe: &Globe, end: V3, name: &str) {
    let Some(pos) = globe.project(end) else {
        return;
    };
    let edge = Stroke::new(1.5, Color32::from_black_alpha(160));
    painter.circle(pos, 9.0, Color32::WHITE, edge);
    let middle = egui::Align2::CENTER_CENTER;
    painter.text(pos, middle, name, theme::font(12.0), Color32::BLACK);
}

/// The room of the card in the iPad layout. The card is between the two cards
/// of the top row if it fits there. Else it is below the top row, and below
/// the capsules of a compact screen.
pub fn pad_room(state: &AppState, free: Rect, rects: &Rects) -> Rect {
    let mut room = free;
    if rects.class == WidthClass::Compact {
        room = room.shrink2(vec2(GAP, 0.0));
    }
    room.min.x = room.min.x.max(rects.screen.left() + rects.bands.left);
    room.max.x = room.max.x.min(rects.screen.right() - rects.bands.right);
    if let Some(card) = state.pad.map_card {
        room.min.y = room.min.y.max(card.bottom() + GAP);
        return room;
    }
    let mut row = room;
    row.min.x = row.min.x.max(rects.workspace.right() + GAP);
    row.max.x = row.max.x.min(rects.actions.left() - GAP);
    row.min.y = rects.workspace.top();
    if row.width() >= ROW_WIDTH {
        return row;
    }
    if rects.top_overlay() {
        for capsule in [state.pad.scale_rect, state.pad.place_rect] {
            let bottom = capsule.map_or(room.min.y, |c| c.bottom() + GAP);
            room.min.y = room.min.y.max(bottom);
        }
    }
    room
}

/// The colors of the rock from soft to hard, with a name at each end, from
/// `at` to the right, and the color of plain rock if `plain`. Returns the
/// right end. With `paint` false, it only measures.
pub(super) fn legend(ui: &egui::Ui, at: Pos2, bar: f32, plain: bool, paint: bool) -> f32 {
    let painter = ui.painter();
    let mut x = at.x;
    let text = |x: &mut f32, name: &str| {
        let (font, color) = (theme::small(), theme::mute());
        let galley = painter.layout_no_wrap(name.to_owned(), font, color);
        let (width, height) = (galley.size().x, galley.size().y);
        if paint {
            painter.galley(pos2(*x, at.y - height / 2.0), galley, color);
        }
        *x += width;
    };
    text(&mut x, SOFT);
    x += 6.0;
    let ramp = Rect::from_min_size(pos2(x, at.y - SWATCH / 2.0), vec2(bar, SWATCH));
    if paint {
        let mut mesh = egui::Mesh::default();
        let steps = 32;
        for i in 0..=steps {
            let part = f64::from(i) / f64::from(steps);
            let [r, g, b] = solid_color(part);
            let x = ramp.left() + ramp.width() * part as f32;
            for y in [ramp.top(), ramp.bottom()] {
                mesh.colored_vertex(pos2(x, y), Color32::from_rgb(r, g, b));
            }
            if i > 0 {
                let k = 2 * i;
                mesh.add_triangle(k - 2, k - 1, k);
                mesh.add_triangle(k, k - 1, k + 1);
            }
        }
        painter.add(mesh);
    }
    x = ramp.right() + 6.0;
    text(&mut x, HARD);
    if plain {
        x += 12.0;
        let swatch = pos2(x, at.y - SWATCH / 2.0);
        if paint {
            let swatch = Rect::from_min_size(swatch, vec2(SWATCH, SWATCH));
            painter.rect_filled(swatch, 0.0, PLAIN_ROCK);
        }
        x += SWATCH + 6.0;
        text(&mut x, PLAIN);
    }
    x
}

/// Draws the card of the section at the top of `room`, while the rock
/// overlay shows and there is a line.
pub fn card(ctx: &egui::Context, state: &mut AppState, controls: &mut Controls, room: Rect) {
    state.section_card = None;
    let globe = &mut state.globe;
    if !globe.rock_overlay() || globe.section.line().is_none() {
        globe.section.hide();
        return;
    }
    let height = HEIGHTS[usize::from(room.width() < 450.0)];
    let height = height.min((room.height() / 2.0).max(LEAST_HEIGHT));
    let width = room.width().min(WIDTH);
    if width < 2.0 * SCALE || room.height() < height {
        return;
    }
    let left = room.center().x - width / 2.0;
    let rect = Rect::from_min_size(pos2(left, room.top()), vec2(width, height));
    let picture = Rect::from_min_max(
        rect.min + vec2(SCALE, TOUCH),
        rect.max - vec2(GAP + 6.0, GAP + 6.0),
    );
    let pixels = (picture.width() * ctx.pixels_per_point()) as usize;
    let Some(profile) = globe.section.profile(&globe.map, pixels) else {
        return;
    };
    let colors = colors(globe);
    let (radius_km, units) = {
        let world = &state.doc.project.world;
        (world.radius_km, world.units)
    };
    state.section_card = Some(rect);
    let length_km = profile.angle * radius_km;
    let span = Span::of(&profile);
    let mut close = false;
    widgets::card(
        ctx,
        state.globe.backdrop(),
        "rock-section",
        rect,
        egui::Order::Middle,
        theme::CARD_RADIUS.into(),
        |ui| {
            let middle = rect.top() + TOUCH / 2.0;
            let title = world::length(length_km, units);
            let title = ui.painter().text(
                pos2(picture.left(), middle),
                egui::Align2::LEFT_CENTER,
                title,
                theme::body(),
                theme::text_color(),
            );
            let button = Rect::from_center_size(
                pos2(rect.right() - TOUCH / 2.0, middle),
                vec2(TOUCH, TOUCH),
            );
            let button =
                widgets::icon_button_at(ui, controls, button, CLOSE, Icon::Close, false, true);
            close = button.clicked();
            let right = rect.right() - TOUCH - GAP;
            let names = legend(ui, Pos2::ZERO, 0.0, true, false);
            let bar = (right - title.right() - 16.0 - names).clamp(24.0, 120.0);
            legend(ui, pos2(right - names - bar, middle), bar, true, true);
            draw_profile(ui.painter(), picture, &profile, span, &colors);
        },
    );
    if close {
        state.globe.section.clear();
    }
}

/// The color of each type of the rock.
fn colors(globe: &Globe) -> [Color32; 256] {
    let mut out = [PLAIN_ROCK; 256];
    for (&kind, &hardness) in globe.map.rock().into_iter().flat_map(|rock| rock.types()) {
        let [r, g, b] = solid_color(hardness);
        out[usize::from(kind)] = Color32::from_rgb(r, g, b);
    }
    out
}

/// The heights at the top and at the bottom of the picture, in meters.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Span {
    top: f64,
    bottom: f64,
}

impl Span {
    /// The heights of the ground and sea level, with some space.
    fn of(profile: &Profile) -> Span {
        let grounds = || profile.columns.iter().map(|c| c.ground);
        let high = grounds().fold(0.0, f64::max);
        let low = grounds().fold(0.0, f64::min);
        let span = (high - low).max(LEAST_SPAN);
        Span {
            top: low + 1.08 * span,
            bottom: low - 0.06 * span,
        }
    }

    /// The heights with a number: round numbers, with sea level.
    fn marks(self) -> Vec<f64> {
        let step = nice((self.top - self.bottom) / 3.0);
        let first = (self.bottom / step).ceil() as i64;
        let last = (self.top / step).floor() as i64;
        (first..=last).map(|k| k as f64 * step).collect()
    }
}

fn draw_profile(
    painter: &egui::Painter,
    rect: Rect,
    profile: &Profile,
    span: Span,
    colors: &[Color32; 256],
) {
    let y = |meters: f64| {
        let part = (span.top - meters) / (span.top - span.bottom);
        rect.top() + rect.height() * part.clamp(0.0, 1.0) as f32
    };
    let last = (profile.columns.len() - 1) as f32;
    let x = |i: f32| rect.left() + rect.width() * i / last;
    for mark in span.marks() {
        let line = Stroke::new(1.0, theme::divider());
        painter.hline(rect.x_range(), y(mark), line);
        painter.text(
            pos2(rect.left() - 6.0, y(mark)),
            egui::Align2::RIGHT_CENTER,
            format!("{mark:.0} m"),
            theme::small(),
            theme::mute(),
        );
    }
    let mut mesh = egui::Mesh::default();
    for (i, pair) in profile.columns.windows(2).enumerate() {
        let (a, b) = (&pair[0], &pair[1]);
        let i = i as f32;
        // The part between `from` and `to`, each as the top and the bottom at
        // the two sides.
        let mut part = |from: f32, to: f32, top: [f64; 2], bottom: [f64; 2], color| {
            if top[0] <= bottom[0] && top[1] <= bottom[1] {
                return;
            }
            let start = mesh.vertices.len() as u32;
            for (at, k) in [(from, 0), (to, 1)] {
                mesh.colored_vertex(pos2(x(at), y(top[k])), color);
                mesh.colored_vertex(pos2(x(at), y(bottom[k].min(top[k]))), color);
            }
            mesh.add_triangle(start, start + 1, start + 2);
            mesh.add_triangle(start + 2, start + 1, start + 3);
        };
        let ground = [a.ground, b.ground];
        part(i, i + 1.0, ground.map(|g| g.max(0.0)), ground, SEA);
        part(i, i + 1.0, ground, [span.bottom; 2], PLAIN_ROCK);
        let color = |kind: u8| colors[usize::from(kind)];
        if same_layers(a, b) {
            for (k, (left, right)) in a.layers.iter().zip(&b.layers).enumerate() {
                let tops = [left.top, right.top];
                let top = limit(tops, ground, k == 0);
                let bottom = limit([left.bottom, right.bottom], ground, false);
                part(i, i + 1.0, top, bottom, color(left.kind));
            }
            continue;
        }
        // The layers change between the two places, so each has its half.
        let middle = (a.ground + b.ground) / 2.0;
        let halves = [
            (a, i, i + 0.5, [a.ground, middle]),
            (b, i + 0.5, i + 1.0, [middle, b.ground]),
        ];
        for (column, from, to, ground) in halves {
            for (k, layer) in column.layers.iter().enumerate() {
                let top = limit([layer.top; 2], ground, k == 0);
                let bottom = limit([layer.bottom; 2], ground, false);
                part(from, to, top, bottom, color(layer.kind));
            }
        }
    }
    painter.add(mesh);
    let ground = profile.columns.iter().enumerate();
    let ground: Vec<Pos2> = ground
        .map(|(i, c)| pos2(x(i as f32), y(c.ground)))
        .collect();
    painter.line(ground, Stroke::new(1.5, Color32::from_black_alpha(200)));
    for (name, at, align) in [
        (ENDS[0], rect.left_top(), egui::Align2::LEFT_BOTTOM),
        (ENDS[1], rect.right_top(), egui::Align2::RIGHT_BOTTOM),
    ] {
        painter.text(at, align, name, theme::small(), theme::text_color());
    }
}

/// True if the two places have the same layers in the same order.
fn same_layers(a: &Column, b: &Column) -> bool {
    let kinds = |c: &Column| c.layers.iter().map(|l| l.kind).collect::<Vec<_>>();
    kinds(a) == kinds(b)
}

/// The heights of a layer, not above the ground. The top layer ends at the
/// ground.
fn limit(heights: [f64; 2], ground: [f64; 2], first: bool) -> [f64; 2] {
    if first {
        return ground;
    }
    [0, 1].map(|k| heights[k].min(ground[k]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_has_the_ground_and_round_heights() {
        let column = |ground| Column {
            ground,
            layers: Vec::new(),
        };
        let profile = Profile {
            angle: 0.1,
            columns: vec![column(-500.0), column(2600.0)],
        };
        let span = Span::of(&profile);
        assert!(span.top > 2600.0 && span.bottom < -500.0);
        let marks = span.marks();
        assert!(marks.contains(&0.0) && (2..=6).contains(&marks.len()));
    }
}
