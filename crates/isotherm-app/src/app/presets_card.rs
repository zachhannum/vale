//! The body of the Presets section: a tile for each climate preset, with a
//! picture and the name.

use eframe::egui::{self, Align2, Rect, Sense, pos2, vec2};
use isotherm_world::presets::{ClimatePreset, highlight};
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, Controls};

use super::IsothermApp;
use crate::thumbnail;

/// The id of the card of the tile with the highlight, for the tests.
pub const PRESET_HIGHLIGHT: &str = "preset-highlight";
/// The height of a tile and the size of its picture.
const TILE: f32 = 116.0;
const PICTURE: f32 = 64.0;
const GAP: f32 = 8.0;
/// The pixels on the edge of the picture.
const PICTURE_PIXELS: u32 = 128;

/// The picture of a tile and the terrain revision and sea level that it
/// shows.
pub struct PresetPicture {
    key: (u64, u64),
    texture: egui::TextureHandle,
}

impl IsothermApp {
    /// The tiles of the presets in two columns. A tap applies a preset as
    /// one undo step. The tile of the preset that matches the planet has a
    /// highlight, and only one tile has it.
    pub(super) fn presets_body(&mut self, ui: &mut egui::Ui, controls: &mut Controls) {
        let texture = self.preset_texture(ui.ctx());
        let lit = highlight(
            &ClimatePreset::ALL,
            &self.doc.world.planet,
            self.preset_pick,
        );
        let width = ui.available_width();
        let column = (width - GAP) / 2.0;
        let rows = ClimatePreset::ALL.len().div_ceil(2);
        let (area, _) =
            ui.allocate_exact_size(vec2(width, rows as f32 * (TILE + GAP)), Sense::hover());
        let mut tapped = None;
        let mut lit_rect = None;
        for (i, preset) in ClimatePreset::ALL.into_iter().enumerate() {
            let min = pos2(
                area.left() + (i % 2) as f32 * (column + GAP),
                area.top() + (i / 2) as f32 * (TILE + GAP),
            );
            let tile = Rect::from_min_size(min, vec2(column, TILE));
            let on = lit == Some(preset) && lit_rect.is_none();
            let name = preset.name();
            let resp = widgets::hit(ui, controls, tile, name, Sense::click(), true, Some(on));
            let fill = if on || resp.is_pointer_button_down_on() {
                theme::raise()
            } else {
                theme::track()
            };
            ui.painter().rect_filled(tile, theme::TILE_RADIUS, fill);
            if on {
                ui.painter().rect_stroke(
                    tile.shrink(0.75),
                    theme::TILE_RADIUS,
                    egui::Stroke::new(1.5, theme::ACCENT),
                    egui::StrokeKind::Inside,
                );
                lit_rect = Some(tile);
            }
            let picture = Rect::from_center_size(
                pos2(tile.center().x, tile.top() + 14.0 + PICTURE / 2.0),
                vec2(PICTURE, PICTURE),
            );
            if let Some(texture) = &texture {
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                ui.painter()
                    .image(texture.id(), picture, uv, egui::Color32::WHITE);
            }
            ui.painter().text(
                pos2(tile.center().x, tile.bottom() - 18.0),
                Align2::CENTER_CENTER,
                name,
                theme::body(),
                theme::TEXT,
            );
            if resp.clicked() {
                tapped = Some(preset);
            }
        }
        if let Some(rect) = lit_rect {
            self.cards.push((PRESET_HIGHLIGHT, rect));
        }
        if let Some(preset) = tapped {
            self.apply_preset(preset);
        }
    }

    /// Applies a climate preset as one undo step.
    pub fn apply_preset(&mut self, preset: ClimatePreset) {
        self.preset_pick = Some(preset);
        self.edit(|p| preset.apply(p));
    }

    /// The picture of the tiles: the picture of the world, made again when
    /// the terrain or the sea level changes.
    fn preset_texture(&mut self, ctx: &egui::Context) -> Option<egui::TextureHandle> {
        let key = (
            self.doc.terrain_revision(),
            self.doc.world.terrain.sea_level_m.to_bits(),
        );
        if let Some(picture) = &self.preset_picture
            && picture.key == key
        {
            return Some(picture.texture.clone());
        }
        let thumb = thumbnail::render(
            &self.doc.world.terrain,
            &self.globe.view,
            PICTURE_PIXELS,
            None,
        );
        let size = [thumb.width as usize, thumb.height as usize];
        let image = egui::ColorImage::from_rgba_unmultiplied(size, &thumb.rgba);
        let texture = ctx.load_texture("preset picture", image, egui::TextureOptions::LINEAR);
        self.preset_picture = Some(PresetPicture {
            key,
            texture: texture.clone(),
        });
        Some(texture)
    }
}
