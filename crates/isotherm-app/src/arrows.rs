//! The arrows of the overlays Wind and Currents over the globe.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke};
use vale_terrain::math::V3;

use crate::explore::{Flow, cell_of};

/// An arrow on the screen, from its tail to its tip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arrow {
    pub tail: Pos2,
    pub tip: Pos2,
}

/// The look of the arrows of a flow.
struct Style {
    /// The space between two arrows on the screen, in points.
    spacing: f32,
    /// The speed of the longest arrow, in m/s.
    full: f32,
    /// The lowest speed with an arrow, in m/s.
    least: f32,
    color: Color32,
    width: f32,
}

fn style(flow: Flow) -> Style {
    match flow {
        Flow::Wind => Style {
            spacing: 40.0,
            full: 12.0,
            least: 0.5,
            color: Color32::WHITE,
            width: 1.6,
        },
        Flow::Currents => Style {
            spacing: 30.0,
            full: 0.3,
            least: 0.01,
            color: Color32::from_rgb(120, 230, 255),
            width: 1.6,
        },
    }
}

/// The color of the outline under each arrow.
const OUTLINE: Color32 = Color32::from_black_alpha(170);
/// The shortest arrow, in points.
const SHORTEST: f32 = 7.0;
/// The places on the sphere are a power of the square root of two in this
/// range.
const MIN_PLACES: usize = 512;
const MAX_PLACES: usize = 1 << 16;
/// The angle of each side of the head from the shaft.
const HEAD_ANGLE: f32 = 0.5;

/// The place `i` of `count` places that cover the sphere evenly: a
/// Fibonacci lattice.
pub fn place(i: usize, count: usize) -> V3 {
    let golden = std::f64::consts::PI * (3.0 - 5f64.sqrt());
    let z = 1.0 - (2.0 * i as f64 + 1.0) / count as f64;
    let r = (1.0 - z * z).max(0.0).sqrt();
    let phi = golden * i as f64;
    [r * phi.cos(), r * phi.sin(), z]
}

/// The count of places for arrows `spacing` points apart on a view of
/// `scale` points for each radian.
pub fn place_count(scale: f64, spacing: f32) -> usize {
    let angle = f64::from(spacing) / scale.max(1.0);
    let count = (4.0 * std::f64::consts::PI / (angle * angle)).ceil() as usize;
    let half_steps = (2.0 * (count.max(1) as f64).log2()).round();
    (2f64.powf(half_steps / 2.0).round() as usize).clamp(MIN_PLACES, MAX_PLACES)
}

/// The arrows of `flow` in `rect`, from the eastward and the northward
/// speed of each cell of a cube map of `face_size`. A cell of `land` has
/// no arrow. `scale` is the points of one radian at the center of the
/// view, and `project` puts a direction on the screen. The length of an
/// arrow grows with the square root of the speed, up to the speed of the
/// longest arrow.
#[allow(clippy::too_many_arguments)]
pub fn arrows(
    flow: Flow,
    east: &[f32],
    north: &[f32],
    face_size: usize,
    land: Option<&[bool]>,
    scale: f64,
    rect: Rect,
    project: impl Fn(V3) -> Option<Pos2>,
) -> Vec<Arrow> {
    let style = style(flow);
    let count = place_count(scale, style.spacing);
    let spacing = (4.0 * std::f64::consts::PI / count as f64).sqrt();
    let step = 0.25 * spacing;
    let longest = 0.75 * style.spacing;
    let mut out = Vec::new();
    for i in 0..count {
        let d = place(i, count);
        let r = d[0].hypot(d[1]);
        if r < 0.05 {
            continue;
        }
        let cell = cell_of(face_size, d);
        if land.is_some_and(|land| land.get(cell).copied().unwrap_or(true)) {
            continue;
        }
        let (Some(&e), Some(&n)) = (east.get(cell), north.get(cell)) else {
            continue;
        };
        let speed = e.hypot(n);
        if !speed.is_finite() || speed < style.least {
            continue;
        }
        let Some(at) = project(d) else {
            continue;
        };
        if !rect.contains(at) {
            continue;
        }
        let east_dir = [-d[1] / r, d[0] / r, 0.0];
        let north_dir = [-d[0] * d[2] / r, -d[1] * d[2] / r, r];
        let offset = |sign: f64, e: f64, n: f64| {
            let k = sign * step;
            let p = [0, 1, 2].map(|j| d[j] + k * (e * east_dir[j] + n * north_dir[j]));
            let len = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
            project(p.map(|c| c / len)).map(|q| sign as f32 * (q - at))
        };
        // The places keep an even spacing on the screen: a place where the
        // view squeezes the sphere, as near the rim of the globe, shows
        // with the chance of the squeeze.
        let unit = (step * scale) as f32;
        let squeeze = match (offset(1.0, 1.0, 0.0), offset(1.0, 0.0, 1.0)) {
            (Some(a), Some(b)) => ((a.x * b.y - a.y * b.x).abs() / (unit * unit)).min(1.0),
            _ => 1.0,
        };
        if chance(i) >= squeeze {
            continue;
        }
        let (e, n) = (f64::from(e / speed), f64::from(n / speed));
        let along = |sign: f64| offset(sign, e, n);
        // A step that crosses the edge of a flat map goes back instead.
        let reach = style.spacing.max(4.0 * step as f32 * scale as f32);
        let Some(delta) = along(1.0)
            .filter(|v| v.length() < reach)
            .or_else(|| along(-1.0).filter(|v| v.length() < reach))
        else {
            continue;
        };
        // An arrow near the rim of the globe is shorter.
        let foreshortening = (delta.length() / (step * scale) as f32).min(1.0);
        if foreshortening < 0.2 {
            continue;
        }
        let dir = delta.normalized();
        let t = (speed / style.full).min(1.0).sqrt();
        let length = (longest * t).max(SHORTEST) * foreshortening;
        out.push(Arrow {
            tail: at - dir * length / 2.0,
            tip: at + dir * length / 2.0,
        });
    }
    out
}

/// A number from 0 to 1 for each place, with no pattern over the sphere.
fn chance(i: usize) -> f32 {
    let mut x = (i as u64).wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^= x >> 31;
    (x >> 40) as f32 / (1u64 << 24) as f32
}

/// The shaft and the head of an arrow.
fn strokes(arrow: &Arrow) -> ([Pos2; 2], [Pos2; 3]) {
    let shaft = arrow.tip - arrow.tail;
    let length = shaft.length();
    let back = -shaft.normalized() * (0.35 * length).clamp(3.0, 6.0);
    let rot = egui::emath::Rot2::from_angle(HEAD_ANGLE);
    let left = arrow.tip + rot * back;
    let right = arrow.tip + rot.inverse() * back;
    ([arrow.tail, arrow.tip], [left, arrow.tip, right])
}

/// Paints the arrows of `flow`: a light stroke over a dark outline.
pub fn paint(painter: &egui::Painter, flow: Flow, arrows: &[Arrow]) {
    let style = style(flow);
    for (width, color) in [(style.width + 2.0, OUTLINE), (style.width, style.color)] {
        let stroke = Stroke::new(width, color);
        for arrow in arrows {
            let (shaft, head) = strokes(arrow);
            painter.line_segment(shaft, stroke);
            painter.add(egui::Shape::line(head.to_vec(), stroke));
        }
    }
}

/// The color of the arrows of `flow`.
pub fn color(flow: Flow) -> Color32 {
    style(flow).color
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_places_cover_the_sphere_evenly() {
        let count = 1024;
        let mut north = 0;
        for i in 0..count {
            let d = place(i, count);
            let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            assert!((len - 1.0).abs() < 1e-9);
            north += usize::from(d[2] > 0.0);
        }
        assert_eq!(north, count / 2);
    }

    #[test]
    fn a_closer_view_has_more_places() {
        let far = place_count(200.0, 44.0);
        let near = place_count(800.0, 44.0);
        assert!(near > far, "{far} {near}");
        assert!(far.is_power_of_two() && near.is_power_of_two());
        assert_eq!(place_count(1e9, 44.0), MAX_PLACES);
    }
}
