//! The offer to import a greyscale image as a heightmap. A greyscale image
//! from "Reference image…" is often a heightmap, and only a height layer takes
//! the terrain brushes.

use std::path::PathBuf;

use eframe::egui::{self, Rect, pos2, vec2};
use vale_store::ImageId;

use super::collection_choice::CollectionChoice;
use super::pad::geometry::{GAP, MARGIN, ROW, Rects};
use super::pad::theme;
use super::pad::widgets::{self, BODY_PAD, Controls, panel_row};
use super::{AppState, Note, RasterSpec, Source, file_name};
use crate::image_layer::ImageInfo;

pub const TITLE: &str = "Greyscale image";
/// The button that imports the image into a new height layer.
pub const AS_HEIGHTMAP: &str = "Import as heightmap";
/// The button that adds the image layer.
pub const AS_IMAGE: &str = "Import as reference image";
const WIDTH: f32 = 400.0;
const TEXT_GAP: f32 = 12.0;
const BOTTOM: f32 = 16.0;
const CARD: &str = "height-offer";

/// An image import that waits for the answer to the offer. Its tiles are
/// in the store, with no image record.
#[derive(Debug)]
pub struct HeightOffer {
    pub id: ImageId,
    pub info: ImageInfo,
    pub path: PathBuf,
    pub collection: Option<CollectionChoice>,
}

impl HeightOffer {
    /// The text of the offer.
    pub fn text(&self) -> String {
        format!(
            "{} is greyscale. Terrain brushes paint only a height layer.",
            self.info.name
        )
    }
}

impl AppState {
    /// Answers the offer. `heightmap`: imports the file into a new height
    /// layer. Else, adds the image layer.
    pub fn answer_height_offer(&mut self, heightmap: bool) {
        let Some(offer) = self.height_offer.take() else {
            return;
        };
        if !heightmap {
            self.image_collection = offer.collection;
            self.add_image_layer(offer.id, &offer.info);
            return;
        }
        let psd = (offer.path.extension()).is_some_and(|e| e.eq_ignore_ascii_case("psd"));
        let source = if psd {
            // The heightmap import does not read a PSD file, so the levels
            // come from the tiles of the image.
            let size = (offer.info.width, offer.info.height);
            match self.image_tiles_of(offer.id, size) {
                Ok(tiles) => Source::Tiles {
                    name: offer.info.name.clone(),
                    width: size.0,
                    height: size.1,
                    tiles,
                },
                Err(e) => {
                    let text = format!("Cannot import {}: {e}", offer.info.name);
                    self.import_note = Some(Note::new(text, true, None));
                    return;
                }
            }
        } else {
            Source::Path(offer.path.clone())
        };
        // The tiles have no record. The store removes them, and the main
        // memory drops them here.
        self.image_tiles.retain(|key, _| key.0 != offer.id);
        let name = self.raster_name(super::HEIGHT_NAME);
        let spec = RasterSpec::height(&name, self.globe.new_face_size());
        if self
            .add_raster_from_in(spec, source, offer.collection.as_ref())
            .is_none()
        {
            let text = format!("Cannot import {}: an import runs", file_name(&offer.path));
            self.import_note = Some(Note::new(text, true, None));
        }
    }
}

/// The offer in the iPad layout, in the place of the world form.
pub fn pad(ctx: &egui::Context, state: &mut AppState, controls: &mut Controls, rects: &Rects) {
    sheet(ctx, state, controls, rects.screen, |width, height| {
        let part = super::pad::geometry::canvas_part(rects.screen, rects.fold);
        let bottom = rects.panel_bottom.min(part.bottom());
        let width = width.min(part.width() - 2.0 * MARGIN);
        let height = height.min(bottom - rects.bands.top - GAP);
        let top = (rects.workspace.bottom() + GAP).min(bottom - height);
        Rect::from_min_size(
            pos2(part.center().x - width / 2.0, top),
            vec2(width, height),
        )
    });
}

/// The offer as a sheet in the middle of the window, with its top at `top`,
/// for the plain layout.
pub fn window(ctx: &egui::Context, state: &mut AppState, top: f32) {
    let screen = ctx.content_rect();
    let mut controls = Controls::default();
    sheet(ctx, state, &mut controls, screen, |width, height| {
        let width = width.min(screen.width() - 2.0 * MARGIN);
        let height = height.min(screen.bottom() - MARGIN - top);
        Rect::from_min_size(
            pos2(screen.center().x - width / 2.0, top),
            vec2(width, height),
        )
    });
}

/// The offer as a card over a clear layer that takes each touch on
/// `screen`. `place` gives the place of the card from the width and the
/// height that the card wants.
pub fn sheet(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    screen: Rect,
    place: impl FnOnce(f32, f32) -> Rect,
) {
    let Some(offer) = &state.height_offer else {
        return;
    };
    let text = offer.text();
    let height = ROW + 3.0 * panel_row() + 2.0 * TEXT_GAP + BOTTOM;
    let height_id = egui::Id::new(CARD).with("height");
    let height = ctx.data(|d| d.get_temp::<f32>(height_id)).unwrap_or(height);
    let rect = place(WIDTH, height);
    // The offer covers each other control.
    controls.clear();
    let mut answer = None;
    let radius = theme::CARD_RADIUS.into();
    widgets::form_card(ctx, CARD, screen, rect, radius, false, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if widgets::title_row(ui, controls, TITLE, None, false).close {
            answer = Some(false);
        }
        let inner = ui.available_rect_before_wrap().shrink2(vec2(BODY_PAD, 0.0));
        let layout = egui::Layout::top_down(egui::Align::Min);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
        let ui = &mut ui;
        ui.spacing_mut().item_spacing.y = 0.0;
        let body = egui::RichText::new(text)
            .font(theme::body())
            .color(theme::text_color());
        ui.add(egui::Label::new(body).wrap().selectable(false));
        ui.add_space(TEXT_GAP);
        if widgets::accent_row(ui, controls, AS_HEIGHTMAP, true).clicked() {
            answer = Some(true);
        }
        ui.add_space(TEXT_GAP);
        if widgets::button_row(ui, controls, AS_IMAGE, true).clicked() {
            answer = Some(false);
        }
        let bottom = (controls.iter()).fold(ui.min_rect().bottom(), |b, c| b.max(c.rect.bottom()));
        let used = bottom - rect.top() + BOTTOM;
        ctx.data_mut(|d| d.insert_temp(height_id, used));
    });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        answer = Some(false);
    }
    if let Some(heightmap) = answer {
        state.answer_height_offer(heightmap);
    }
}
