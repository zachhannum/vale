//! The Liquid Glass of the surfaces of the desktop layout: the docks, the
//! rail, the view control, and the controls of the title bar. The glass is
//! the shader of `vale-shell`. Without it, a surface has the tone of glass.

use eframe::egui::{self, Rect, Shape, Stroke, StrokeKind, layers::ShapeIdx};
use vale_shell::backdrop;
use vale_shell::pad::theme;
use vale_shell::pad::widgets;

/// The places of the shapes of a surface that the painter keeps before the
/// size of the surface is known.
pub struct Slots([ShapeIdx; 4]);

/// Keeps the places of the shapes of a surface below the shapes that come
/// after it.
pub fn reserve(painter: &egui::Painter) -> Slots {
    Slots(std::array::from_fn(|_| painter.add(Shape::Noop)))
}

/// Puts a surface of glass at `rect` into `slots`: its shadow, its glass,
/// and its rim.
pub fn set(painter: &egui::Painter, slots: Slots, rect: Rect, radius: f32) {
    let [marker, shadow, glass, rim] = slots.0;
    let radius = egui::CornerRadius::from(radius);
    let ctx = painter.ctx();
    let layer = painter.layer_id();
    let format = widgets::backdrop(ctx);
    let fill = match format {
        Some(format) => {
            painter.set(marker, backdrop::marker(layer.order, rect));
            let transform = ctx.layer_transform_to_global(layer).unwrap_or_default();
            let pixels = ctx.pixels_per_point();
            let mut callback = backdrop::card_shape(format, transform * rect, radius, pixels, None);
            callback.rect = rect;
            painter.set(glass, callback);
            theme::glass()
        }
        None => theme::glass_tone(),
    };
    painter.set(shadow, theme::shadow().as_shape(rect, radius));
    let stroke = Stroke::new(0.75, theme::rim());
    painter.set(
        rim,
        egui::epaint::RectShape::new(rect, radius, fill, stroke, StrokeKind::Inside),
    );
}

/// Paints a surface of glass at `rect`.
pub fn paint(painter: &egui::Painter, rect: Rect, radius: f32) {
    let slots = reserve(painter);
    set(painter, slots, rect, radius);
}
