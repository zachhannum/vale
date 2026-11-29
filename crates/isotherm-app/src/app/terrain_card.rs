//! The body of the Terrain section: the sea level, "Replace heightmap…",
//! and the steps of an import that wait for the user.

use std::path::PathBuf;

use eframe::egui::{self, Sense, pos2, vec2};
use isotherm_import::vale_project::HeightLayer;
use isotherm_import::{Samples, Scale};
use vale_shell::pad::number::{slider_row, stepper_row};
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, Controls, PANEL_ROW};

use super::{
    HIGHEST, IsothermApp, LAYERS_HINT, LOWEST, Pending, Pick, REPLACE_HEIGHTMAP, SCALE_HINT,
    SCALE_RANGE, SCALE_STEP, SEA_LEVEL, meters_text, plain_button, wrapped,
};
use crate::document;

impl IsothermApp {
    /// The rows of the Terrain section: "Replace heightmap…" and the sea
    /// level, or the step of an import that waits for the user.
    pub(super) fn terrain_body(&mut self, ui: &mut egui::Ui, controls: &mut Controls) {
        match self.pending.take() {
            Some(Pending::Scale {
                name,
                samples,
                black_m,
                white_m,
            }) => self.scale_rows(ui, controls, name, samples, black_m, white_m),
            Some(Pending::Layers { path, name, layers }) => {
                self.layer_rows(ui, controls, path, name, layers)
            }
            None => {
                self.sea_row(ui, controls);
                if widgets::button_row(ui, controls, REPLACE_HEIGHTMAP, true).clicked() {
                    self.pick = Some(Pick::Import);
                }
            }
        }
        if let Some(status) = &self.status {
            ui.add_space(4.0);
            wrapped(ui, status, theme::hint(), theme::WARN);
            ui.add_space(4.0);
        }
    }

    /// The sea level slider. A drag moves the coast on the globe, and the
    /// end of the drag is one undo step.
    pub(super) fn sea_row(&mut self, ui: &mut egui::Ui, controls: &mut Controls) {
        let terrain = &self.doc.world.terrain;
        let before = terrain.sea_level_m;
        let range = terrain.low_m..=terrain.high_m;
        let mut value = before;
        let text = meters_text(before);
        let resp = slider_row(ui, controls, SEA_LEVEL, &mut value, range, &text);
        if resp.started {
            self.edited();
            self.sea_start = Some(before);
        }
        if resp.changed && self.sea_start.is_some() {
            let terrain = &mut self.doc.world.terrain;
            terrain.sea_level_m = terrain.clamp_sea(value);
        }
        if resp.released
            && let Some(old) = self.sea_start.take()
        {
            let result = self.doc.save_sea_level(old);
            self.saved(result);
            self.save_thumbnail();
        }
    }

    /// The heights of black and white of an image with no units.
    fn scale_rows(
        &mut self,
        ui: &mut egui::Ui,
        controls: &mut Controls,
        name: String,
        samples: Samples,
        mut black_m: f64,
        mut white_m: f64,
    ) {
        wrapped(ui, SCALE_HINT, theme::hint(), theme::MUTE);
        ui.add_space(4.0);
        let text = meters_text(black_m);
        let range = -SCALE_RANGE..=white_m - SCALE_STEP;
        stepper_row(ui, controls, LOWEST, &mut black_m, SCALE_STEP, range, &text);
        let text = meters_text(white_m);
        let range = black_m + SCALE_STEP..=SCALE_RANGE;
        stepper_row(
            ui,
            controls,
            HIGHEST,
            &mut white_m,
            SCALE_STEP,
            range,
            &text,
        );
        let (row, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), PANEL_ROW), Sense::hover());
        let right = pos2(row.right(), row.center().y);
        let import = widgets::accent_button(ui, controls, right, "Import");
        let right = pos2(import.rect.left() - 8.0, row.center().y);
        if plain_button(ui, controls, right, "Cancel").clicked() {
            return;
        }
        if import.clicked() {
            let scale = Scale { black_m, white_m };
            match document::scale_terrain(&samples, scale) {
                Ok(terrain) => self.finish_import(&name, terrain),
                Err(e) => self.status = Some(e),
            }
            return;
        }
        self.pending = Some(Pending::Scale {
            name,
            samples,
            black_m,
            white_m,
        });
    }

    /// The height layers of a Vale project. A tap on a layer imports it.
    fn layer_rows(
        &mut self,
        ui: &mut egui::Ui,
        controls: &mut Controls,
        path: PathBuf,
        name: String,
        layers: Vec<HeightLayer>,
    ) {
        wrapped(ui, LAYERS_HINT, theme::hint(), theme::MUTE);
        ui.add_space(4.0);
        let mut chosen = None;
        for layer in &layers {
            let id = format!("Layer {}", layer.name);
            if widgets::text_row_as(ui, controls, &id, &layer.name, 0.0, false, true).clicked() {
                chosen = Some(layer.id);
            }
        }
        if widgets::text_row(ui, controls, "Cancel", 0.0, false, true).clicked() {
            return;
        }
        if let Some(id) = chosen {
            match document::layer_terrain(&path, id) {
                Ok(terrain) => self.finish_import(&name, terrain),
                Err(e) => self.status = Some(e),
            }
            return;
        }
        self.pending = Some(Pending::Layers { path, name, layers });
    }
}
