//! The body of the Terrain section: the sea level on the histogram of the
//! heights, the share of land, the source file, the heights of black and
//! white, and "Replace heightmap…".

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, Align2, Rect, Sense, pos2, vec2};
use vale_shell::pad::metrics::PAD;
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, Controls, PANEL_ROW};

use super::new_world::{BINS, land_text, paint_histogram, sea_slider};
use super::start::{label_at, medium, one_line, secondary};
use super::{IsothermApp, Pick, REPLACE_HEIGHTMAP, SEA_LEVEL, grouped, meters_text, wrapped};

pub const SOURCE: &str = "Source";
/// The heights of black and of white in the heightmap.
pub const BLACK: &str = "Black";
pub const WHITE: &str = "White";

const HISTOGRAM: f32 = 88.0;
const AXIS: f32 = 18.0;
/// The largest face that the histogram reads.
const HISTOGRAM_FACE: usize = 64;

/// What the area at each height and the share of land were made from.
#[derive(Clone, PartialEq)]
struct Key {
    path: Option<PathBuf>,
    revision: u64,
    low: f64,
    high: f64,
}

/// The area at each height, and the share of land at a sea level.
#[derive(Clone)]
struct Cache {
    key: Key,
    area: Arc<Vec<f64>>,
    land: Option<(f64, f64)>,
}

impl IsothermApp {
    /// The rows of the Terrain section. The replace form covers them while
    /// it is open.
    pub(super) fn terrain_body(&mut self, ui: &mut egui::Ui, controls: &mut Controls) {
        if !self.replacing() {
            self.sea_histogram(ui, controls);
            let terrain = &self.doc.world.terrain;
            let (low, high) = (terrain.low_m, terrain.high_m);
            let source = self.doc.terrain_source();
            if !source.is_empty() {
                value_row(ui, SOURCE, &source);
            }
            value_row(ui, BLACK, &meters_text(low));
            value_row(ui, WHITE, &meters_text(high));
            if widgets::button_row(ui, controls, REPLACE_HEIGHTMAP, true).clicked() {
                self.pick = Some(Pick::Import);
            }
        }
        if let Some(status) = &self.status {
            ui.add_space(4.0);
            wrapped(ui, status, theme::hint(), theme::WARN);
            ui.add_space(4.0);
        }
    }

    /// The histogram of the area at each height, which is the sea level
    /// slider, with its axis, and the sea level with the share of land. A
    /// drag moves the coast on the globe, and the end of the drag is one
    /// undo step.
    fn sea_histogram(&mut self, ui: &mut egui::Ui, controls: &mut Controls) {
        let width = ui.available_width();
        let (block, _) = ui.allocate_exact_size(
            vec2(width, 8.0 + HISTOGRAM + AXIS + 2.0 + PANEL_ROW),
            Sense::hover(),
        );
        let left = block.left() + PAD;
        let right = block.right() - PAD;
        let histogram = Rect::from_min_max(
            pos2(left, block.top() + 8.0),
            pos2(right, block.top() + 8.0 + HISTOGRAM),
        );
        let axis = Rect::from_min_size(histogram.left_bottom(), vec2(histogram.width(), AXIS));
        // The text of the sea row lines up with the rows below it.
        let row = Rect::from_min_max(
            pos2(left + 4.0, axis.bottom() + 2.0),
            pos2(right - 4.0, axis.bottom() + 2.0 + PANEL_ROW),
        );

        let (area, land) = self.terrain_areas(ui);
        let terrain = &self.doc.world.terrain;
        let (low, high) = (terrain.low_m, terrain.high_m);
        let before = terrain.sea_level_m;
        let mut sea = before;
        let resp = sea_slider(ui, controls, histogram, (low, high), &mut sea);
        if sea != before {
            if self.sea_start.is_none() {
                self.edited();
                self.sea_start = Some(before);
            }
            let terrain = &mut self.doc.world.terrain;
            terrain.sea_level_m = terrain.clamp_sea(sea);
        }
        let held = resp.dragged() || resp.is_pointer_button_down_on();
        if !held && let Some(old) = self.sea_start.take() {
            let result = self.doc.save_sea_level(old);
            self.saved(result);
            self.save_thumbnail();
        }
        let sea = self.doc.world.terrain.sea_level_m;
        let sea_x = paint_histogram(ui, histogram, &area, (low, high), sea);

        let axis_font = theme::font(11.0);
        let painter = ui.painter();
        let y = axis.center().y + 2.0;
        let low_rect = painter.text(
            pos2(axis.left(), y),
            Align2::LEFT_CENTER,
            grouped(low),
            axis_font.clone(),
            secondary(),
        );
        let high_rect = painter.text(
            pos2(axis.right(), y),
            Align2::RIGHT_CENTER,
            meters_text(high),
            axis_font.clone(),
            secondary(),
        );
        let mid = widgets::text_width(ui, &grouped(sea), axis_font.clone()) / 2.0;
        if sea_x - mid > low_rect.right() + 6.0 && sea_x + mid < high_rect.left() - 6.0 {
            painter.text(
                pos2(sea_x, y),
                Align2::CENTER_CENTER,
                grouped(sea),
                axis_font,
                secondary(),
            );
        }

        let y = row.center().y;
        let label = painter.text(
            pos2(row.left(), y),
            Align2::LEFT_CENTER,
            SEA_LEVEL,
            theme::body(),
            theme::TEXT,
        );
        let value = painter.text(
            pos2(row.right(), y),
            Align2::RIGHT_CENTER,
            meters_text(sea),
            medium(ui.ctx(), 15.0),
            theme::TEXT,
        );
        let share = land_text(land);
        let room = value.left() - 12.0 - label.right() - 8.0;
        if widgets::text_width(ui, &share, theme::body()) <= room {
            let rect = painter.text(
                pos2(value.left() - 12.0, y),
                Align2::RIGHT_CENTER,
                &share,
                theme::body(),
                secondary(),
            );
            label_at(ui, rect, &share);
        }
    }

    /// The share of the area at each height of the terrain, and the share
    /// of land at its sea level. Both are kept until the terrain or the sea
    /// level changes.
    pub(super) fn terrain_areas(&self, ui: &egui::Ui) -> (Arc<Vec<f64>>, f64) {
        let terrain = &self.doc.world.terrain;
        let key = Key {
            path: self.doc.path.clone(),
            revision: self.doc.terrain_revision(),
            low: terrain.low_m,
            high: terrain.high_m,
        };
        let id = egui::Id::new("terrain areas");
        let cached = ui.data(|data| data.get_temp::<Cache>(id));
        let mut cache = match cached {
            Some(cache) if cache.key == key => cache,
            _ => {
                let mut area = vale_terrain::level_areas(&terrain.heights, BINS, HISTOGRAM_FACE);
                let total: f64 = area.iter().sum();
                if total > 0.0 {
                    area.iter_mut().for_each(|a| *a /= total);
                }
                Cache {
                    key,
                    area: Arc::new(area),
                    land: None,
                }
            }
        };
        let sea = terrain.sea_level_m;
        let land = match cache.land {
            Some((at, land)) if at == sea => land,
            _ => {
                let land = 1.0 - terrain.sea_fraction();
                cache.land = Some((sea, land));
                ui.data_mut(|data| data.insert_temp(id, cache.clone()));
                land
            }
        };
        (cache.area, land)
    }
}

/// A row with a name at the left and a value at the right that a test can
/// find by its value.
pub(super) fn value_row(ui: &mut egui::Ui, name: &str, value: &str) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), PANEL_ROW), Sense::hover());
    let y = row.center().y;
    let painter = ui.painter();
    let label = painter.text(
        pos2(row.left() + PAD + 4.0, y),
        Align2::LEFT_CENTER,
        name,
        theme::body(),
        theme::TEXT,
    );
    let right = row.right() - PAD - 4.0;
    let width = right - label.right() - 12.0;
    let galley = one_line(ui, value, theme::body(), secondary(), width);
    let rect = Rect::from_min_size(
        pos2(right - galley.size().x, y - galley.size().y / 2.0),
        galley.size(),
    );
    ui.painter().galley(rect.min, galley, secondary());
    label_at(ui, rect, value);
}
