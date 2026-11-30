//! The figure of the orbit in the Orbit card and the figure of the tilt in
//! the Rotation card.

use std::f32::consts::{FRAC_PI_2, TAU};

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Shape, Stroke, pos2, vec2};
use isotherm_fields::Period;
use isotherm_sim::summary::{au, habitable_zone_au};
use isotherm_world::Planet;
use vale_shell::pad::metrics::PAD;
use vale_shell::pad::theme;

use crate::explore::period_name;

/// The id of the data of the figure of the orbit.
pub const ORBIT_FIGURE: &str = "orbit-figure";
/// The id of the data of the figure of the tilt.
pub const TILT_FIGURE: &str = "tilt-figure";
pub const HABITABLE_ZONE: &str = "Habitable zone";

const ORBIT_HEIGHT: f32 = 200.0;
const TILT_HEIGHT: f32 = 168.0;
/// The space between the largest circle and the edge of the figure.
const MARGIN: f32 = 14.0;
/// The habitable zone fits in the figure up to this many times the
/// largest distance of the orbit. Beyond it, the figure cuts it.
const ZONE_FIT: f64 = 2.0;
const ORBIT_POINTS: usize = 128;
const PLANET_RADIUS: f32 = 6.5;
const STAR_RADIUS: f32 = 6.5;
const GLOW_RADIUS: f32 = 16.0;
const GLOBE_RADIUS: f32 = 44.0;
const ZONE: Color32 = Color32::from_rgb(205, 235, 135);
const ZONE_TEXT: Color32 = Color32::from_rgb(215, 240, 150);
const STAR: Color32 = Color32::from_rgb(255, 244, 207);
const GLOW: Color32 = Color32::from_rgb(255, 214, 107);
const PLANET: Color32 = Color32::from_rgb(95, 143, 208);

/// The shape of the figure of the orbit, in points.
#[derive(Clone, Debug, PartialEq)]
pub struct OrbitFigure {
    pub star: Pos2,
    /// The points per AU.
    pub scale: f32,
    pub orbit: Vec<Pos2>,
    /// The place of the closest approach.
    pub closest: Pos2,
    /// The radii of the inner and the outer edge of the habitable zone.
    pub zone: (f32, f32),
    /// The planet in the middle of the shown month, if a month shows.
    pub planet: Option<Pos2>,
}

impl OrbitFigure {
    /// The figure of the orbit of `planet` in `rect`, with the planet in
    /// `period`. The closest approach is at the left of the star.
    pub fn new(planet: &Planet, period: Period, rect: Rect) -> OrbitFigure {
        let a = au(planet.orbit.semi_major_m);
        let e = planet.orbit.eccentricity;
        let b = a * (1.0 - e * e).sqrt();
        let far = a * (1.0 + e);
        let (inner, outer) = habitable_zone_au(&planet.star);
        let extent = far.max(outer.min(ZONE_FIT * far));
        let star = rect.center();
        let room = (rect.width().min(rect.height()) / 2.0 - MARGIN).max(1.0);
        let scale = room / extent as f32;
        // The eccentric anomaly is 0 at the closest approach.
        let at = |ecc: f64| {
            let x = a * (ecc.cos() - e);
            let y = b * ecc.sin();
            star + scale * vec2(-x as f32, y as f32)
        };
        let orbit = (0..ORBIT_POINTS)
            .map(|i| at(i as f64 * std::f64::consts::TAU / ORBIT_POINTS as f64))
            .collect();
        let planet_at = match period {
            Period::Month(m) => {
                let t = (m as f64 + 0.5) / 12.0 * planet.orbital_period_s();
                Some(at(isotherm_sim::sun::eccentric_anomaly_at(planet, t)))
            }
            Period::Year => None,
        };
        OrbitFigure {
            star,
            scale,
            orbit,
            closest: at(0.0),
            zone: (scale * inner as f32, scale * outer as f32),
            planet: planet_at,
        }
    }
}

/// The figure of the orbit of `planet`, with the planet in `period`.
pub fn orbit_figure(ui: &mut egui::Ui, planet: &Planet, period: Period) {
    let rect = figure_rect(ui, ORBIT_HEIGHT);
    let figure = OrbitFigure::new(planet, period, rect);
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    backdrop(&painter, rect);
    let (inner, outer) = figure.zone;
    let star = figure.star;
    painter.circle_stroke(
        star,
        (inner + outer) / 2.0,
        Stroke::new(outer - inner, ZONE.gamma_multiply(0.16)),
    );
    for r in [inner, outer] {
        painter.circle_stroke(star, r, Stroke::new(1.0, ZONE.gamma_multiply(0.5)));
    }
    painter.text(
        pos2(rect.right() - 12.0, rect.top() + 16.0),
        Align2::RIGHT_CENTER,
        HABITABLE_ZONE,
        theme::small(),
        ZONE_TEXT,
    );
    painter.add(Shape::dashed_line(
        &[star, figure.closest],
        Stroke::new(1.0, theme::TEXT.gamma_multiply(0.5)),
        2.0,
        3.0,
    ));
    painter.add(Shape::closed_line(
        figure.orbit.clone(),
        Stroke::new(1.8, theme::TEXT),
    ));
    painter.circle_filled(figure.closest, 2.5, theme::TEXT);
    for (r, alpha) in [(GLOW_RADIUS, 0.12), (11.0, 0.25), (8.5, 0.5)] {
        painter.circle_filled(star, r, GLOW.gamma_multiply(alpha));
    }
    painter.circle_filled(star, STAR_RADIUS, STAR);
    if let (Some(p), Period::Month(_)) = (figure.planet, period) {
        painter.circle_filled(p, GLOW_RADIUS, Color32::from_white_alpha(20));
        painter.circle(p, PLANET_RADIUS, PLANET, Stroke::new(1.5, Color32::WHITE));
        // The name of the month is on the side away from the star.
        let (x, align) = if p.x <= star.x {
            (p.x - GLOW_RADIUS - 6.0, Align2::RIGHT_CENTER)
        } else {
            (p.x + GLOW_RADIUS + 6.0, Align2::LEFT_CENTER)
        };
        painter.text(
            pos2(x, p.y),
            align,
            period_name(period),
            theme::small(),
            theme::TEXT,
        );
    }
    ui.data_mut(|d| d.insert_temp(egui::Id::new(ORBIT_FIGURE), figure));
}

/// The figure of the planet with its axis at the tilt of `planet`, in
/// degrees from the normal of the orbit.
pub fn tilt_figure(ui: &mut egui::Ui, planet: &Planet) {
    let rect = figure_rect(ui, TILT_HEIGHT);
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    backdrop(&painter, rect);
    let tilt = planet.rotation.tilt_deg as f32;
    let center = rect.center();
    let r = GLOBE_RADIUS;
    let faint = Stroke::new(1.0, theme::TEXT.gamma_multiply(0.4));
    // The plane of the orbit and its normal.
    painter.add(Shape::dashed_line(
        &[
            pos2(rect.left() + 16.0, center.y),
            pos2(rect.right() - 16.0, center.y),
        ],
        faint,
        2.0,
        4.0,
    ));
    painter.add(Shape::dashed_line(
        &[
            pos2(center.x, rect.top() + 10.0),
            pos2(center.x, rect.bottom() - 10.0),
        ],
        faint,
        2.0,
        4.0,
    ));
    painter.circle_filled(center, r, PLANET.gamma_multiply(0.85));
    painter.circle_stroke(center, r, Stroke::new(1.0, Color32::from_white_alpha(90)));
    // Up the screen is the normal, and the axis turns clockwise from it.
    let angle = tilt.to_radians();
    let axis = vec2(angle.sin(), -angle.cos());
    let across = vec2(-axis.y, axis.x);
    // The equator, seen a little from above.
    let equator: Vec<Pos2> = (0..64)
        .map(|i| {
            let t = i as f32 / 64.0 * TAU;
            center + across * r * t.cos() + axis * 0.25 * r * t.sin()
        })
        .collect();
    painter.add(Shape::closed_line(
        equator,
        Stroke::new(1.0, Color32::from_white_alpha(120)),
    ));
    let reach = r + 22.0;
    painter.line_segment(
        [center - axis * reach, center + axis * reach],
        Stroke::new(1.8, theme::TEXT),
    );
    // The arc from the normal to the axis, with the tilt.
    let arc_r = r + 12.0;
    let steps = (tilt / 3.0).ceil().max(1.0) as usize;
    let arc: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let a = -FRAC_PI_2 + angle * i as f32 / steps as f32;
            center + arc_r * vec2(a.cos(), a.sin())
        })
        .collect();
    painter.add(Shape::line(arc, Stroke::new(1.2, theme::ACCENT)));
    painter.text(
        pos2(rect.right() - 12.0, rect.top() + 16.0),
        Align2::RIGHT_CENTER,
        format!("{tilt:.1}°"),
        theme::small(),
        theme::ACCENT,
    );
    ui.data_mut(|d| d.insert_temp(egui::Id::new(TILT_FIGURE), tilt));
}

/// The rect of a figure of height `height` at the width of the rows.
fn figure_rect(ui: &mut egui::Ui, height: f32) -> Rect {
    let width = ui.available_width();
    let (block, _) = ui.allocate_exact_size(vec2(width, height + 8.0), Sense::hover());
    Rect::from_min_max(
        pos2(block.left() + PAD, block.top() + 4.0),
        pos2(block.right() - PAD, block.bottom() - 4.0),
    )
}

fn backdrop(painter: &egui::Painter, rect: Rect) {
    painter.rect_filled(rect, theme::TILE_RADIUS, Color32::from_black_alpha(77));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect() -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(288.0, 200.0))
    }

    #[test]
    fn the_orbit_is_to_scale_around_the_star() {
        let mut planet = Planet::earth();
        planet.orbit.eccentricity = 0.5;
        let f = OrbitFigure::new(&planet, Period::Month(0), rect());
        let a = 1.0;
        // The closest approach is a (1 − e) to the left of the star.
        let near = f.star.x - f.closest.x;
        assert!((near - f.scale * a * 0.5).abs() < 0.01, "{near}");
        let far = f.orbit.iter().map(|p| p.x - f.star.x).fold(0.0, f32::max);
        assert!((far - f.scale * a * 1.5).abs() < 0.5, "{far}");
        assert!(far <= 100.0 - MARGIN + 0.01);
    }

    #[test]
    fn the_habitable_zone_follows_the_luminosity() {
        let mut planet = Planet::earth();
        let f = OrbitFigure::new(&planet, Period::Year, rect());
        planet.star.luminosity_w *= 0.25;
        let g = OrbitFigure::new(&planet, Period::Year, rect());
        assert!((g.zone.0 / g.scale - f.zone.0 / f.scale / 2.0).abs() < 1e-3);
        assert!(g.planet.is_none());
    }

    #[test]
    fn the_planet_is_near_the_closest_approach_in_its_month() {
        let planet = Planet::earth();
        let month = isotherm_sim::sun::closest_approach_month(&planet);
        let f = OrbitFigure::new(&planet, Period::Month(month), rect());
        let p = f.planet.unwrap();
        assert!(
            p.distance(f.closest) < 0.3 * f.scale,
            "{p:?} {:?}",
            f.closest
        );
    }
}
