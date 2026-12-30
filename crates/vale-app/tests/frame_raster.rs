//! Raster layers in the map frames of the Atlas workspace.

mod images;
mod lines;
mod masked;
mod screenshot;
mod striped;

use eframe::egui::{Pos2, pos2};
use egui_kittest::Harness;
use kurbo::Point;
use vale_app::atlas::anchor;
use vale_app::document::Document;
use vale_app::globe::export::{Content, RasterExport, RasterFormat};
use vale_app::globe::export_plane::{Plane, equirectangular};
use vale_app::headless;
use vale_app::ui::raster_export_form::RasterExportSpec;
use vale_app::ui::{Action, AppState, ExportFormat, ExportSpec, Layout, Workspace};
use vale_sphere::{ProjectionKind, ProjectionSpec};
use vale_store::{BlendMode, RasterDisplay, RasterId};
use vale_terrain::LonLatBounds;

type App = Harness<'static, AppState>;

/// One GPU test runs at a time, because the software renderer is slow.
fn one_gpu_test() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// An Atlas workspace with a height layer of one level, shown in grey, and
/// a page with one frame.
fn atlas(level: u16) -> (App, RasterId) {
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.set_layout(Layout::Pad);
    state.workspace = Workspace::Atlas;
    vale_app::ui::atlas::add_frame(&mut state).expect("a page takes a frame");
    state.globe.set_face_size(128);
    let height = state.add_height();
    state.set_raster_display(height, RasterDisplay::Grey);
    state.globe.raster_map_mut(height).unwrap().fill(level);
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (1194.0, 834.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(4);
    (h, height)
}

fn open_frame(h: &App) -> vale_store::FrameRecord {
    vale_app::ui::atlas::open_page(h.state()).frames[0].clone()
}

/// The pixel of the screen at a page point in millimeters.
fn screen(h: &App, p: Point) -> Pos2 {
    h.state().atlas.place.unwrap().to_screen(p)
}

fn pixel(h: &mut App, at: Pos2) -> [u8; 3] {
    h.remove_cursor();
    h.run_steps(2);
    let image = h.render().unwrap();
    let p = image.get_pixel(at.x as u32, at.y as u32);
    [p[0], p[1], p[2]]
}

fn grey_of(level: u16) -> u8 {
    (f32::from(level) / 65535.0 * 255.0).round() as u8
}

#[test]
#[ignore = "gpu"]
fn a_frame_draws_the_raster_layers_that_its_map_shows() {
    let _gpu = one_gpu_test();
    let level = 40000;
    let (mut h, height) = atlas(level);
    assert!(h.state().globe.draws(height), "the globe draws the layer");
    let frame = open_frame(&h);
    let middle = screen(&h, anchor(&frame.shape)) + eframe::egui::vec2(23.0, 17.0);
    let [r, g, b] = pixel(&mut h, middle);
    assert!(
        r.abs_diff(grey_of(level)) <= 3 && r == g && g == b,
        "{r} {g} {b}"
    );

    // The paper outside the frame stays white.
    let page = h.state().atlas.place.unwrap().rect;
    let corner = pos2(page.min.x + 2.0, page.min.y + 2.0);
    assert_eq!(pixel(&mut h, corner), [255, 255, 255]);

    // A map that hides the layer does not draw it.
    let layer = h.state().doc.project.raster_layer(height).unwrap().id;
    assert!(h.state_mut().doc.set_shown(frame.map, layer, false));
    h.state_mut().touch();
    let [r, ..] = pixel(&mut h, middle);
    assert!(r.abs_diff(grey_of(level)) > 20, "{r}");
}

#[test]
#[ignore = "gpu"]
fn a_raster_layer_switch_changes_only_the_frames_of_its_map() {
    let _gpu = one_gpu_test();
    let level = 40000;
    let (mut h, height) = atlas(level);
    vale_app::ui::atlas::add_frame(h.state_mut()).expect("a page takes a frame");
    let frames = vale_app::ui::atlas::open_page(h.state()).frames.clone();
    assert_ne!(frames[0].map, frames[1].map);
    let middle = |h: &App, f: &vale_store::FrameRecord| {
        screen(h, anchor(&f.shape)) + eframe::egui::vec2(23.0, 17.0)
    };
    let (a, b) = (middle(&h, &frames[0]), middle(&h, &frames[1]));
    let layer = h.state().doc.project.raster_layer(height).unwrap().id;
    h.state_mut().set_map_shown(frames[0].map, layer, false);
    let [first, ..] = pixel(&mut h, a);
    let [second, ..] = pixel(&mut h, b);
    assert!(first.abs_diff(grey_of(level)) > 20, "{first}");
    assert!(second.abs_diff(grey_of(level)) <= 3, "{second}");
}

#[test]
#[ignore = "gpu"]
fn the_blend_mode_works_in_a_frame() {
    let _gpu = one_gpu_test();
    let level = 40000;
    let (mut h, _below) = atlas(level);
    // A second layer above the first. The blend mode works between the
    // raster layers of the frame.
    let (upper_level, upper) = (30000, {
        let state = h.state_mut();
        let id = state.add_height();
        state.set_raster_display(id, RasterDisplay::Grey);
        state.globe.raster_map_mut(id).unwrap().fill(30000);
        id
    });
    let frame = open_frame(&h);
    let middle = screen(&h, anchor(&frame.shape)) + eframe::egui::vec2(23.0, 17.0);
    h.state_mut().touch();
    h.run_steps(3);
    let [r, ..] = pixel(&mut h, middle);
    assert!(r.abs_diff(grey_of(upper_level)) <= 3, "normal: {r}");
    let layer = h.state().doc.project.raster_layer(upper).unwrap().id;
    let state = h.state_mut();
    let mut look = state.look(Some(frame.map), layer).unwrap();
    look.blend = BlendMode::Multiply;
    state.set_look(Some(frame.map), layer, look);
    h.state_mut().touch();
    h.run_steps(3);
    let [r, g, b] = pixel(&mut h, middle);
    let want = (f32::from(grey_of(level)) * f32::from(grey_of(upper_level)) / 255.0).round() as u8;
    assert!(
        r.abs_diff(want) <= 3 && r == g && g == b,
        "{r} {g} {b} and {want}"
    );
}

/// The atlas of `atlas` with an image layer above the height layer whose
/// west half is transparent and whose east half is red, and the screen
/// points west and east of the middle of the frame.
fn atlas_with_image(level: u16) -> (App, vale_store::ImageId, Pos2, Pos2) {
    let (mut h, _) = atlas(level);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("plates.png");
    images::write_png(&path, &images::half_red(512, 256));
    h.state_mut().run_action(Action::ImportImageLayer(path));
    let id = h.state().doc.project.images()[0].id;
    h.state_mut().workspace = Workspace::Atlas;
    h.state_mut().touch();
    h.run_steps(3);
    let frame = open_frame(&h);
    let middle = screen(&h, anchor(&frame.shape));
    let side = eframe::egui::vec2(40.0, 7.0);
    (h, id, middle - side, middle + side)
}

fn near(got: [u8; 3], want: [u8; 3], what: &str) {
    let close = got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 3);
    assert!(close, "{what}: {got:?} and {want:?}");
}

#[test]
#[ignore = "gpu"]
fn a_frame_draws_an_image_layer_with_its_colors_over_the_layers_below() {
    let _gpu = one_gpu_test();
    let level = 40000;
    let (mut h, id, west, east) = atlas_with_image(level);
    assert!(h.state().globe.image_level(id).is_some());
    near(pixel(&mut h, east), [255, 0, 0], "opaque");
    near(pixel(&mut h, west), [grey_of(level); 3], "transparent");
}

#[test]
#[ignore = "gpu"]
fn the_opacity_and_the_blend_mode_of_an_image_layer_work_in_a_frame() {
    let _gpu = one_gpu_test();
    let level = 32768;
    let (mut h, id, west, east) = atlas_with_image(level);
    let g = grey_of(level);
    let half = |a: u8, b: u8| ((u16::from(a) + u16::from(b)) / 2) as u8;
    let map = open_frame(&h).map;
    let layer = h.state().doc.project.image_layer(id).unwrap().id;
    let set = |h: &mut App, opacity: f32, blend: BlendMode| {
        let state = h.state_mut();
        let mut look = state.look(Some(map), layer).unwrap();
        (look.opacity, look.blend) = (opacity, blend);
        state.set_look(Some(map), layer, look);
    };
    set(&mut h, 0.5, BlendMode::Normal);
    near(pixel(&mut h, east), [half(255, g), g / 2, g / 2], "half");
    set(&mut h, 1.0, BlendMode::Multiply);
    near(pixel(&mut h, east), [g, 0, 0], "multiply");
    near(pixel(&mut h, west), [g; 3], "multiply, transparent");
    set(&mut h, 1.0, BlendMode::Screen);
    near(pixel(&mut h, east), [255, g, g], "screen");
}

#[test]
#[ignore = "gpu"]
fn a_pdf_export_embeds_the_raster_layers_of_a_frame() {
    let _gpu = one_gpu_test();
    let below_level = 40000;
    let (mut h, _) = atlas(below_level);
    let (upper_level, upper) = (30000, {
        let state = h.state_mut();
        let id = state.add_height();
        state.set_raster_display(id, RasterDisplay::Grey);
        state.globe.raster_map_mut(id).unwrap().fill(30000);
        id
    });
    h.state_mut().set_raster_blend(upper, BlendMode::Multiply);
    h.state_mut().touch();
    h.run_steps(3);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("atlas.pdf");
    h.state_mut().headless = false;
    h.state_mut().run_action(Action::ExportAtlas(path.clone()));
    for _ in 0..60 {
        h.run_steps(1);
        if h.state().atlas_export.is_none() {
            break;
        }
    }
    assert!(h.state().atlas_export.is_none(), "the export did not end");
    assert!(
        h.state().status.starts_with("Exported"),
        "{}",
        h.state().status
    );
    let bytes = std::fs::read(path).unwrap();
    let raw = String::from_utf8_lossy(&bytes);
    assert!(
        raw.contains("/Subtype/Image"),
        "the PDF has no raster image"
    );

    let png = dir.path().join("page.png");
    h.state_mut().run_action(Action::Export(png.clone()));
    for _ in 0..60 {
        h.run_steps(1);
        if h.state().atlas_export.is_none() {
            break;
        }
    }
    assert!(
        h.state().status.starts_with("Exported"),
        "{}",
        h.state().status
    );
    let image = image::open(png).unwrap().to_rgba8();
    let at = anchor(&open_frame(&h).shape) + kurbo::Vec2::new(23.0, 17.0);
    let pixels_per_mm = 300.0 / 25.4;
    let pixel = image.get_pixel((at.x * pixels_per_mm) as u32, (at.y * pixels_per_mm) as u32);
    let want =
        (f32::from(grey_of(below_level)) * f32::from(grey_of(upper_level)) / 255.0).round() as u8;
    assert!(
        pixel[0].abs_diff(want) <= 3 && pixel[0] == pixel[1] && pixel[1] == pixel[2],
        "{pixel:?} and {want}"
    );
}

#[test]
#[ignore = "gpu"]
fn the_picture_of_a_page_in_the_export_form_shows_the_raster_layers() {
    let _gpu = one_gpu_test();
    let level = 40000;
    let (mut h, _) = atlas(level);
    let form = vale_app::ui::export_form::ExportForm::new(h.state());
    h.state_mut().export_form = Some(form);
    let page = vale_app::ui::atlas::open_page(h.state()).id;
    for _ in 0..60 {
        h.run_steps(1);
        if h.state().export_thumbs.image(page).is_some() && !h.state().export_thumbs.busy() {
            break;
        }
    }
    let image = h.state().export_thumbs.image(page).expect("a picture");
    let grey = grey_of(level);
    let raster = (image.pixels.iter())
        .filter(|p| p.r().abs_diff(grey) <= 3 && p.r() == p.g() && p.g() == p.b())
        .count();
    assert!(
        raster > image.pixels.len() / 10,
        "{raster} of {} pixels have the grey of the raster layer",
        image.pixels.len()
    );
}

#[test]
#[ignore = "gpu"]
fn the_picture_of_a_page_shows_the_raster_layers_after_a_frame_that_egui_did_not_paint() {
    let _gpu = one_gpu_test();
    let level = 40000;
    let (mut h, _) = atlas(level);
    // The globe workspace does not show the frames of the atlas.
    h.state_mut().workspace = Workspace::Globe;
    h.run_steps(4);
    let form = vale_app::ui::export_form::ExportForm::new(h.state());
    h.state_mut().export_form = Some(form);
    let page = vale_app::ui::atlas::open_page(h.state()).clone();
    // The UI frames run, and the GPU draws none of them. egui drops the
    // captures of these frames.
    h.set_render_every_step(false);
    h.run_steps(20);
    h.set_render_every_step(true);
    for _ in 0..60 {
        h.run_steps(1);
        let thumbs = &h.state().export_thumbs;
        if thumbs.image(page.id).is_some() && !thumbs.busy() {
            break;
        }
    }
    let state = h.state();
    let generation = vale_app::ui::export_thumbs::generation(state);
    assert!(!state.export_thumbs.failed(generation, &page));
    let image = state.export_thumbs.image(page.id).expect("a picture");
    let grey = grey_of(level);
    let raster = (image.pixels.iter())
        .filter(|p| p.r().abs_diff(grey) <= 3 && p.r() == p.g() && p.g() == p.b())
        .count();
    assert!(
        raster > image.pixels.len() / 10,
        "{raster} of {} pixels have the grey of the raster layer",
        image.pixels.len()
    );
}

/// The widest raster image of a PDF file, in pixels.
fn widest_image(pdf: &[u8]) -> u32 {
    let raw = String::from_utf8_lossy(pdf);
    (raw.match_indices("/Width"))
        .filter_map(|(at, key)| {
            let rest = raw[at + key.len()..].trim_start();
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().ok()
        })
        .max()
        .unwrap_or(0)
}

#[test]
#[ignore = "gpu"]
fn a_pdf_of_a_page_at_150_dpi_has_a_raster_image_half_as_wide_as_one_at_300_dpi() {
    let _gpu = one_gpu_test();
    let (mut h, _) = atlas(40000);
    let dir = tempfile::tempdir().unwrap();
    h.state_mut().headless = false;
    let mut width = |dpi: u32| {
        let path = dir.path().join(format!("{dpi}.pdf"));
        vale_app::ui::atlas::edit_page(h.state_mut(), |p| p.dpi = dpi);
        let page = h.state().atlas.page;
        let spec = ExportSpec::new(h.state(), ExportFormat::Pdf, vec![page]);
        h.state_mut()
            .run_action(Action::ExportPages(spec, path.clone()));
        for _ in 0..60 {
            h.run_steps(1);
            if h.state().atlas_export.is_none() {
                break;
            }
        }
        let status = &h.state().status;
        assert!(status.starts_with("Exported"), "{status}");
        widest_image(&std::fs::read(path).unwrap())
    };
    let (high, low) = (width(300), width(150));
    assert!(low > 0 && high.abs_diff(2 * low) <= 2, "{high} and {low}");
}

#[test]
#[ignore = "gpu"]
fn a_raster_style_of_a_map_shows_in_the_frames_of_its_map_only() {
    let _gpu = one_gpu_test();
    let level = 40000;
    let (mut h, height) = atlas(level);
    vale_app::ui::atlas::add_frame(h.state_mut()).expect("a page takes a frame");
    let frames = vale_app::ui::atlas::open_page(h.state()).frames.clone();
    let middle = |h: &App, f: &vale_store::FrameRecord| {
        screen(h, anchor(&f.shape)) + eframe::egui::vec2(23.0, 17.0)
    };
    let (a, b) = (middle(&h, &frames[0]), middle(&h, &frames[1]));
    let layer = h.state().doc.project.raster_layer(height).unwrap().id;
    let state = h.state_mut();
    let mut look = state.look(None, layer).unwrap();
    look.opacity = 0.0;
    state.set_look(Some(frames[1].map), layer, look);
    let [first, ..] = pixel(&mut h, a);
    let [second, ..] = pixel(&mut h, b);
    assert!(first.abs_diff(grey_of(level)) <= 3, "{first}");
    assert!(second.abs_diff(grey_of(level)) > 20, "{second}");

    // A change of the globe style does not reach the frames.
    h.state_mut().set_raster_blend(height, BlendMode::Screen);
    let map_look = h.state().look(Some(frames[1].map), layer).unwrap();
    assert_eq!((map_look.opacity, map_look.blend), (0.0, BlendMode::Normal));
    let main_look = h.state().look(Some(frames[0].map), layer).unwrap();
    assert_eq!(main_look.blend, BlendMode::Normal);
    let [first, ..] = pixel(&mut h, a);
    assert!(first.abs_diff(grey_of(level)) <= 3, "{first}");
    let [second, ..] = pixel(&mut h, b);
    assert!(second.abs_diff(grey_of(level)) > 20, "{second}");
    assert_eq!(h.state().doc.project.raster(height).unwrap().opacity, 1.0);
}

#[test]
#[ignore = "gpu"]
fn an_image_style_of_a_map_shows_in_the_frame_of_its_map() {
    let _gpu = one_gpu_test();
    let level = 32768;
    let (mut h, id, _west, east) = atlas_with_image(level);
    let map = open_frame(&h).map;
    let layer = h.state().doc.project.image_layer(id).unwrap().id;
    let state = h.state_mut();
    let mut look = state.look(None, layer).unwrap();
    look.blend = BlendMode::Multiply;
    state.set_look(Some(map), layer, look);
    near(pixel(&mut h, east), [grey_of(level), 0, 0], "multiply");
    let image = h.state().doc.project.image(id).unwrap();
    assert_eq!(image.blend, BlendMode::Normal);
}

#[test]
#[ignore = "gpu"]
fn a_band_color_of_a_map_shows_in_the_frames_of_that_map_only() {
    let _gpu = one_gpu_test();
    let level = 40000;
    let (mut h, height) = atlas(level);
    vale_app::ui::atlas::add_frame(h.state_mut()).expect("a page takes a frame");
    let frames = vale_app::ui::atlas::open_page(h.state()).frames.clone();
    let middle = |h: &App, f: &vale_store::FrameRecord| {
        screen(h, anchor(&f.shape)) + eframe::egui::vec2(23.0, 17.0)
    };
    let (a, b) = (middle(&h, &frames[0]), middle(&h, &frames[1]));
    let layer = h.state().doc.project.raster_layer(height).unwrap().id;
    let state = h.state_mut();
    state.edit_map_raster(frames[1].map, layer, height, |s| {
        s.set_raster_display(height, RasterDisplay::Bands);
        let bands = s.globe.bands_mut(height).unwrap();
        for i in 0..bands.colors().len() {
            bands.set_color(i, [250, 0, 0]);
        }
    });
    near(pixel(&mut h, b), [250, 0, 0], "the map with the colors");
    near(pixel(&mut h, a), [grey_of(level); 3], "the other map");
    let record = h.state().doc.project.raster(height).unwrap();
    assert_eq!(record.display, RasterDisplay::Grey);
}

#[test]
#[ignore = "gpu"]
fn a_frame_draws_ground_at_0_m_in_a_sea_color() {
    let _gpu = one_gpu_test();
    let (mut h, height) = atlas(0);
    let frame = open_frame(&h);
    let at = screen(&h, anchor(&frame.shape)) + eframe::egui::vec2(23.0, 17.0);
    let layer = h.state().doc.project.raster_layer(height).unwrap().id;
    let state = h.state_mut();
    state.edit_map_raster(frame.map, layer, height, |s| {
        s.set_raster_display(height, RasterDisplay::Bands);
    });
    let bands = state.globe.bands_mut(height).unwrap();
    let sea = bands.sea().unwrap();
    let (below, above) = (bands.colors()[sea - 1], bands.colors()[sea]);
    let level = vale_terrain::Elevation {
        min: bands.min(),
        max: bands.max(),
    }
    .level(0.0);
    state.globe.raster_map_mut(height).unwrap().fill(level);
    let got = pixel(&mut h, at);
    near(got, below, "the sea below 0 m");
    assert_ne!(got, above);
}

/// The red values of a row of pixels of the screen.
fn row(h: &mut App, from: Pos2, count: u32) -> Vec<u8> {
    h.remove_cursor();
    h.run_steps(2);
    let image = h.render().unwrap();
    (0..count)
        .map(|i| image.get_pixel(from.x as u32 + i, from.y as u32)[0])
        .collect()
}

#[test]
#[ignore = "gpu"]
fn a_frame_zoomed_on_an_unselected_layer_draws_full_texels() {
    use vale_terrain::math::lonlat_to_dir;
    let _gpu = one_gpu_test();
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.set_layout(Layout::Pad);
    vale_app::ui::atlas::add_frame(&mut state).expect("a page takes a frame");
    state.globe.set_face_size(8192);
    let height = state.add_height();
    state.set_raster_display(height, RasterDisplay::Grey);
    state.set_raster_smoothing(height, false);
    state.set_raster_hillshade(height, false);
    // The brush paints another layer in the globe workspace, which the
    // frame does not show.
    let other = state.add_height();
    let map = vale_app::ui::atlas::open_page(&state).frames[0].map;
    let layer = state.doc.project.raster_layer(other).unwrap().id;
    assert!(state.doc.set_shown(map, layer, false));
    assert_eq!(state.globe.raster(), Some(other));

    // Stripes of two texels around the middle of the frame, which the copy
    // with a quarter of the face makes one grey.
    let center = [10.0, 20.0];
    let (face, a, b) = vale_terrain::face_of(lonlat_to_dir(center[0], center[1]));
    let texel = |s: f64| ((vale_terrain::warp(s) + 1.0) / 2.0 * 8192.0) as usize;
    let (cx, cy) = (texel(a), texel(b));
    let map = state
        .globe
        .raster_map_mut(height)
        .expect("in the main memory");
    for y in cy - 600..cy + 600 {
        for x in cx - 600..cx + 600 {
            let level = if (x / 2) % 2 == 0 { 50000 } else { 15000 };
            map.set(face, x, y, level);
        }
    }
    let id = vale_app::ui::atlas::open_page(&state).frames[0].id;
    let frame = state.doc.project.atlas.frame_mut(id).unwrap();
    frame.center = center;
    // One texel is about 3 millimeters on the page.
    frame.scale = 4.0e5;
    state.touch();
    state.workspace = Workspace::Atlas;
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (1194.0, 834.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(4);
    let frame = open_frame(&h);
    let start = screen(&h, anchor(&frame.shape)) + eframe::egui::vec2(-30.0, 17.0);
    // The pixels of the high stripes and of the low stripes. A line of the
    // graticule is neither.
    let stripes = |values: &[u8]| {
        let high = values.iter().filter(|r| **r > 150).count();
        let low = values.iter().filter(|r| **r < 100).count();
        (high, low)
    };

    // With no memory for the detail maps, the frame draws the copy.
    h.state_mut().globe.set_detail_budget(Some(0));
    h.run_steps(4);
    assert_eq!(h.state().globe.frame_detail_level(id.0, height), None);
    let flat = row(&mut h, start, 60);
    assert_eq!(stripes(&flat), (0, 0), "{flat:?}");

    h.state_mut().globe.set_detail_budget(None);
    for _ in 0..100 {
        h.run_steps(1);
        let globe = &h.state().globe;
        if globe.frame_detail_level(id.0, height).is_some() && globe.frame_details_ready(id.0) {
            break;
        }
    }
    let globe = &h.state().globe;
    assert_eq!(globe.frame_detail_level(id.0, height), Some(0));
    assert!(globe.frame_details_ready(id.0));
    let sharp = row(&mut h, start, 60);
    let (high, low) = stripes(&sharp);
    assert!(high >= 10 && low >= 10, "{sharp:?}");
}

/// Exports the open page to a PNG through the export job of the app.
fn export_png(h: &mut App, path: &std::path::Path) -> image::RgbaImage {
    h.state_mut().headless = false;
    h.state_mut().run_action(Action::Export(path.to_path_buf()));
    let start = std::time::Instant::now();
    while h.state().atlas_export.is_some() {
        assert!(start.elapsed().as_secs() < 600, "the export did not end");
        h.run_steps(1);
    }
    let status = &h.state().status;
    assert!(status.starts_with("Exported"), "{status}");
    image::open(path).unwrap().to_rgba8()
}

/// The pixels of the page per millimeter in an export.
const EXPORT_PIXELS_PER_MM: f64 = 300.0 / 25.4;

/// The red values of a row of `count` pixels of an exported page, with
/// its middle at a page point in millimeters.
fn export_row(image: &image::RgbaImage, middle: Point, count: u32) -> Vec<u8> {
    let x = (middle.x * EXPORT_PIXELS_PER_MM) as u32 - count / 2;
    let y = (middle.y * EXPORT_PIXELS_PER_MM) as u32;
    (0..count).map(|i| image.get_pixel(x + i, y)[0]).collect()
}

/// The pixels of a row that show a high stripe, and that show a low
/// stripe.
fn stripes(values: &[u8]) -> (usize, usize) {
    let high = values.iter().filter(|r| **r > 150).count();
    let low = values.iter().filter(|r| **r < 100).count();
    (high, low)
}

/// A file-backed project whose frame zooms in on a layer that is not
/// selected, in the Globe workspace, so that no frame on the screen loads
/// the tiles.
fn striped_app(dir: &std::path::Path, scale: f64) -> (App, RasterId, vale_store::FrameId) {
    let (mut state, height, id) = striped::project(&dir.join("world.gpkg"), scale);
    state.workspace = Workspace::Globe;
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (1194.0, 834.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(4);
    (h, height, id)
}

#[test]
#[ignore = "gpu"]
fn the_export_waits_for_detail_tiles() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let (mut h, height, _) = striped_app(dir.path(), 4.0e5);
    assert!(h.state().globe.raster_map(height).is_none());
    assert_eq!(h.state().globe.detail_bytes(), 0);
    let image = export_png(&mut h, &dir.path().join("page.png"));
    assert!(h.state().export_waits > 0, "the export did not wait");
    assert_eq!(h.state().export_strips, 1);
    // A stripe is about 6 millimeters, or 70 pixels, on the page.
    let middle = anchor(&open_frame(&h).shape) + kurbo::Vec2::new(3.0, 1.0);
    let values = export_row(&image, middle, 600);
    let (high, low) = stripes(&values);
    assert!(high >= 100 && low >= 100, "{values:?}");
}

#[test]
#[ignore = "gpu"]
fn an_export_over_the_detail_budget_draws_in_strips_with_no_seam() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    // A texel is about 1.6 pixels on the page. The frame needs more than
    // one texture of 64 tiles in the pool, and a strip needs one.
    let (mut h, _, _) = striped_app(dir.path(), 6.4e6);
    h.state_mut().globe.set_detail_budget(Some(10 << 20));
    let strips = export_png(&mut h, &dir.path().join("strips.png"));
    let count = h.state().export_strips;
    assert!(count >= 2, "{count} strips");
    let frame = open_frame(&h);

    h.state_mut().globe.set_detail_budget(None);
    h.state_mut().export_strips = 0;
    let whole = export_png(&mut h, &dir.path().join("whole.png"));
    assert_eq!(h.state().export_strips, 1);

    // The stripes show in the middle of the frame.
    let middle = anchor(&frame.shape);
    let values = export_row(&strips, middle, 400);
    let (high, low) = stripes(&values);
    assert!(high >= 80 && low >= 80, "{values:?}");

    // The export in strips is the export in one piece.
    let off = strips
        .pixels()
        .zip(whole.pixels())
        .filter(|(a, b)| a.0.iter().zip(b.0).any(|(a, b)| a.abs_diff(b) > 8))
        .count();
    assert!(off <= 100, "{off} pixels differ");

    // The rows on each side of each strip boundary show the stripes.
    let bbox = vale_app::atlas::shape_bbox(&frame.shape);
    let ratio = vale_app::atlas_export::pixel_ratio(vale_store::DEFAULT_DPI);
    let rows = (bbox.height() * vale_app::atlas::PT_PER_MM * ratio).ceil() as u32;
    let strip = (0..8)
        .map(|k| rows.div_ceil(1 << k))
        .find(|h| u64::from(rows.div_ceil(*h)) == count)
        .expect("the height of a strip");
    let top = bbox.y0 * EXPORT_PIXELS_PER_MM;
    let x0 = (middle.x * EXPORT_PIXELS_PER_MM) as u32 - 200;
    let center = (middle.y - bbox.y0) * EXPORT_PIXELS_PER_MM;
    let striped = |b: &u32| (f64::from(*b) - center).abs() < 800.0;
    let boundaries: Vec<u32> = (strip..rows).step_by(strip as usize).collect();
    assert!(boundaries.iter().any(striped), "{boundaries:?}");
    for boundary in boundaries.into_iter().filter(striped) {
        for y in [boundary - 1, boundary] {
            let y = (top + f64::from(y)).round() as u32;
            let a: Vec<u8> = (0..400).map(|i| strips.get_pixel(x0 + i, y)[0]).collect();
            let (high, low) = stripes(&a);
            assert!(high >= 80 && low >= 80, "row {y}: {a:?}");
        }
    }
}

/// The name of the polygon of `masked_atlas` across the coast.
const COAST: &str = "Coast";
/// The color of the label of `masked_atlas`.
fn label_blue(p: &image::Rgba<u8>) -> bool {
    let [r, g, b, _] = p.0;
    b > 150 && r < 90 && g < 90
}

/// An atlas page with a frame over the island of `lines::set_crater`, in
/// two bands with smoothing on, and its pit below the sea level. A polygon
/// layer with the mask of the land has a polygon half over the sea north of
/// the island, with a blue label, and a polygon around the pit.
fn masked_atlas() -> (App, RasterId, vale_store::LayerId) {
    use vale_terrain::math::lonlat_to_dir;
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.set_layout(Layout::Pad);
    state.workspace = Workspace::Atlas;
    vale_app::ui::atlas::add_frame(&mut state).expect("a page takes a frame");
    state.globe.set_face_size(256);
    let height = state.add_height();
    state.set_raster_display(height, RasterDisplay::Bands);
    state.set_raster_rivers(height, false);
    state.set_raster_hillshade(height, false);
    assert!(state.set_raster_smoothing(height, true));
    state.set_raster_feature_size(height, 4.0);
    let globe = &mut state.globe;
    lines::two_bands(
        globe.bands_mut(height).unwrap(),
        [40, 40, 40],
        [150, 140, 120],
    );
    let map = globe.raster_map_mut(height).unwrap();
    lines::set_crater(map, lonlat_to_dir(0.0, 0.0), 1500.0);
    masked::ripple(map);

    let text = r#"{"type":"FeatureCollection","features":[
        {"type":"Feature","properties":{"name":"Coast"},"geometry":{"type":"Polygon","coordinates":[[[-12,6],[12,6],[12,30],[-12,30],[-12,6]]]}},
        {"type":"Feature","properties":{},"geometry":{"type":"Polygon","coordinates":[[[-8,-5],[8,-5],[8,4],[-8,4],[-8,-5]]]}}]}"#;
    let doc = &mut state.doc;
    let layer = doc.add_imported(vale_import::geojson::read_str("land", text).unwrap())[0];
    let raster = doc.project.raster_layer(height).unwrap().id;
    let style = &mut doc.entry_mut(layer).unwrap().style;
    style.set_fill(Some(masked::MASK_FILL));
    style.set_stroke(None);
    style.style.mask = Some(vale_style::Mask::Raster {
        layer: raster,
        min: Some(0.0),
        max: None,
        offset: 0.0,
    });
    let page = vale_app::ui::atlas::open_page(&state).clone();
    let frame = &page.frames[0];
    let mut class =
        vale_style::LabelClass::new("Coast", vale_store::GeometryKind::Polygon, 0).unwrap();
    class.placement = vale_style::LabelPlacement::Horizontal;
    class.color = vale_style::Color::rgb(0, 0, 255);
    class.halo = false;
    class.size = 14.0;
    assert!(state.doc.set_label_classes(frame.map, layer, &[class]));
    let record = state.doc.project.atlas.frame_mut(frame.id).unwrap();
    record.center = [0.0, 8.0];
    record.scale = 4.0e7;
    record.graticule.on = false;
    state.sync_globe();
    state.touch();
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (1194.0, 834.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(4);
    (h, height, layer)
}

/// The rings of the page mask of `layer` in the open frame, once the
/// capture is done.
fn settled_mask(h: &mut App, layer: vale_store::LayerId) -> Vec<Vec<Point>> {
    let frame = open_frame(h).id;
    for _ in 0..200 {
        h.run_steps(1);
        let state = h.state();
        if state.pipeline.page_mask(frame, layer).is_some() && !state.globe.details_loading() {
            break;
        }
    }
    // A capture after the last change of the frame.
    h.run_steps(6);
    let mask = h.state().pipeline.page_mask(frame, layer);
    mask.expect("the frame has a mask").rings().to_vec()
}

/// True if a page point in millimeters is inside the rings of a mask.
fn in_mask(rings: &[Vec<Point>], p: Point) -> bool {
    let mut path = kurbo::BezPath::new();
    for r in rings {
        path.move_to(r[0]);
        r[1..].iter().for_each(|q| path.line_to(*q));
        path.close_path();
    }
    kurbo::Shape::winding(&path, p) != 0
}

/// The page point of a longitude and a latitude in the open frame.
fn page_point(h: &mut App, lon: f64, lat: f64) -> Point {
    let frame = open_frame(h);
    let state = h.state_mut();
    let projection = state.pipeline.projection(&state.doc, frame.map).unwrap();
    let vt = vale_app::atlas::frame_transform(projection, &frame, vale_app::atlas::FrameTarget::MM);
    vt.to_page(projection.forward([lon, lat]).unwrap())
}

/// Hides a layer in the map of the open frame.
fn hide_in_frame(h: &mut App, layer: vale_store::LayerId) {
    let map = open_frame(h).map;
    assert!(h.state_mut().doc.set_shown(map, layer, false));
    h.state_mut().touch();
    h.run_steps(4);
}

/// The part of the open frame away from its edges, in page millimeters.
fn frame_inside(h: &App) -> kurbo::Rect {
    vale_app::atlas::shape_bbox(&open_frame(h).shape).inset(-3.0)
}

#[test]
#[ignore = "gpu"]
fn the_mask_of_a_frame_follows_the_coast_that_the_frame_draws() {
    let _gpu = one_gpu_test();
    let (mut h, _, layer) = masked_atlas();
    let rings = settled_mask(&mut h, layer);
    let inside = frame_inside(&h);
    // The pit below the sea level is outside the mask, and the land around
    // it is inside.
    let (pit, land) = (page_point(&mut h, 0.0, 0.0), page_point(&mut h, 6.0, 0.0));
    assert!(!in_mask(&rings, pit) && in_mask(&rings, land));

    h.remove_cursor();
    let shown = h.render().unwrap();
    hide_in_frame(&mut h, layer);
    let plain = h.render().unwrap();
    assert!(!plain.pixels().any(masked::red));
    masked::save_images("mask-frame", &plain, &shown);
    let place = h.state().atlas.place.unwrap();
    let ppp = h.ctx.pixels_per_point();
    let mut checked = 0;
    for p in rings.iter().flatten().filter(|p| inside.contains(**p)) {
        let at = place.to_screen(*p) * ppp;
        // The pixels with a center at most 1.5 pixels from the point.
        let near = (-2..=2).flat_map(|dy| (-2..=2).map(move |dx| (dx, dy)));
        let kinds: Vec<masked::Ground> = near
            .map(|(dx, dy)| {
                pos2(
                    at.x.floor() + dx as f32 + 0.5,
                    at.y.floor() + dy as f32 + 0.5,
                )
            })
            .filter(|c| c.distance(at) <= 1.5)
            .map(|c| masked::ground(plain.get_pixel(c.x as u32, c.y as u32)))
            .collect();
        assert!(
            kinds.iter().any(|k| *k != kinds[0]),
            "no coast at {at:?}: {kinds:?}"
        );
        checked += 1;
    }
    assert!(checked > 100, "{checked}");
}

/// The distance from `p` to the nearest edge of the rings of a mask.
fn to_rings(rings: &[Vec<Point>], p: Point) -> f64 {
    let edges = rings
        .iter()
        .flat_map(|r| r.iter().zip(r.iter().cycle().skip(1)));
    edges
        .map(|(a, b)| kurbo::ParamCurveNearest::nearest(&kurbo::Line::new(*a, *b), p, 1e-6))
        .map(|n| n.distance_sq.sqrt())
        .fold(f64::INFINITY, f64::min)
}

#[test]
#[ignore = "gpu"]
fn a_mask_offset_moves_the_outline_of_a_frame_by_page_points() {
    let _gpu = one_gpu_test();
    let (mut h, _, layer) = masked_atlas();
    let coast = settled_mask(&mut h, layer);
    let inside = frame_inside(&h);
    let mm = |points: f32| f64::from(points) * 25.4 / 72.0;
    for offset in [-4.0, 4.0] {
        let (frame, map) = (open_frame(&h).id, open_frame(&h).map);
        let doc = &mut h.state_mut().doc;
        let mut style = doc.map_style(map, layer).unwrap();
        if let Some(vale_style::Mask::Raster { offset: o, .. }) = &mut style.style.mask {
            *o = offset;
        }
        assert!(doc.set_map_style(map, layer, &style));
        h.state_mut().touch();
        let changed = |h: &App| {
            let mask = h.state().pipeline.page_mask(frame, layer);
            mask.is_some_and(|m| m.rings() != coast.as_slice())
        };
        for _ in 0..200 {
            if changed(&h) {
                break;
            }
            h.run_steps(1);
        }
        assert!(changed(&h), "{offset}: the mask did not change");
        let rings = settled_mask(&mut h, layer);
        let mut checked = 0;
        for p in rings.iter().flatten().filter(|p| inside.contains(**p)) {
            let d = to_rings(&coast, *p);
            // A pixel of the screen is about 0.42 mm.
            assert!(
                (d - mm(offset.abs())).abs() < 0.35,
                "{offset}: {d} mm at {p:?}"
            );
            assert_eq!(in_mask(&coast, *p), offset < 0.0, "{offset}: {p:?}");
            checked += 1;
        }
        assert!(checked > 100, "{offset}: {checked}");
    }
}

/// Exports the open page to a PDF through the export job of the app.
fn export_pdf(h: &mut App, path: &std::path::Path) -> Vec<u8> {
    h.state_mut().headless = false;
    h.state_mut()
        .run_action(Action::ExportAtlas(path.to_path_buf()));
    let start = std::time::Instant::now();
    while h.state().atlas_export.is_some() {
        assert!(start.elapsed().as_secs() < 600, "the export did not end");
        h.run_steps(1);
    }
    let status = &h.state().status;
    assert!(status.starts_with("Exported"), "{status}");
    std::fs::read(path).unwrap()
}

#[test]
#[ignore = "gpu"]
fn an_export_clips_a_masked_layer_to_the_coast_of_its_raster_image() {
    let _gpu = one_gpu_test();
    let (mut h, _, layer) = masked_atlas();
    settled_mask(&mut h, layer);
    let dir = tempfile::tempdir().unwrap();
    let pdf = export_pdf(&mut h, &dir.path().join("atlas.pdf"));
    let (nonzero, _) = masked::pdf_clips(&pdf);
    assert!(nonzero >= 1, "{nonzero}");
    let raw = String::from_utf8_lossy(&pdf);
    assert_eq!(raw.matches("/Subtype/Image").count(), 1);

    // The fill of the PNG export is on the land of its raster image, and
    // the label is on the land.
    let masked_png = export_png(&mut h, &dir.path().join("masked.png"));
    hide_in_frame(&mut h, layer);
    let plain = export_png(&mut h, &dir.path().join("plain.png"));
    masked::save_images("mask-export", &plain, &masked_png);
    let inside = frame_inside(&h);
    let polygons = [
        kurbo::Rect::from_points(
            page_point(&mut h, -11.0, 7.0),
            page_point(&mut h, 11.0, 29.0),
        ),
        kurbo::Rect::from_points(page_point(&mut h, -7.0, -4.0), page_point(&mut h, 7.0, 3.0)),
    ];
    let pixel_mm = |x: u32, y: u32| {
        let e = EXPORT_PIXELS_PER_MM;
        Point::new((f64::from(x) + 0.5) / e, (f64::from(y) + 0.5) / e)
    };
    let keep = |x: u32, y: u32| {
        let p = pixel_mm(x, y);
        inside.contains(p) && polygons.iter().any(|r| r.contains(p))
    };
    let labels: Vec<(u32, u32)> = (masked_png.enumerate_pixels())
        .filter(|(_, _, p)| label_blue(p))
        .map(|(x, y, _)| (x, y))
        .collect();
    let off_label = |x: u32, y: u32| {
        keep(x, y)
            && !labels
                .iter()
                .any(|&(a, b)| a.abs_diff(x) <= 3 && b.abs_diff(y) <= 3)
    };
    let agreement = masked::agreement(&plain, &masked_png, off_label);
    assert!(
        agreement.compared > 20_000 && agreement.land > 5_000 && agreement.wrong == 0,
        "{agreement:?}"
    );
    // The label of the polygon across the coast is on its land.
    let coast = polygons[0];
    let on_coast: Vec<_> = (labels.iter())
        .filter(|&&(x, y)| coast.contains(pixel_mm(x, y)))
        .collect();
    assert!(on_coast.len() > 30, "{} pixels of {COAST}", on_coast.len());
    let sea = (on_coast.iter())
        .filter(|&&&(x, y)| masked::ground(plain.get_pixel(x, y)) == masked::Ground::Sea)
        .count();
    assert_eq!(sea, 0, "{sea} label pixels on the sea");
}

#[test]
#[ignore = "gpu"]
fn an_export_does_not_clip_a_fill_that_does_not_apply_the_mask() {
    let _gpu = one_gpu_test();
    let (mut h, _, layer) = masked_atlas();
    settled_mask(&mut h, layer);
    let dir = tempfile::tempdir().unwrap();
    let (masked, _) = masked::pdf_clips(&export_pdf(&mut h, &dir.path().join("masked.pdf")));
    let map = open_frame(&h).map;
    let state = h.state_mut();
    let mut style = state.doc.map_style(map, layer).unwrap();
    for s in style
        .style
        .rules
        .iter_mut()
        .flat_map(|r| &mut r.symbolizers)
    {
        if let vale_style::Symbolizer::Fill { apply_mask, .. } = s {
            *apply_mask = false;
        }
    }
    assert!(state.doc.set_map_style(map, layer, &style));
    state.touch();
    h.run_steps(4);
    let (plain, _) = masked::pdf_clips(&export_pdf(&mut h, &dir.path().join("plain.pdf")));
    assert_eq!(plain + 1, masked, "{plain} {masked}");
}

/// While the shaders of a capture compile, a frame keeps its mask. After
/// them, it captures the mask with no other change.
#[test]
#[ignore = "gpu"]
fn the_capture_of_a_mask_waits_for_the_shaders() {
    use vale_app::globe::gpu::CompileState;
    let _gpu = one_gpu_test();
    let (mut h, _, layer) = masked_atlas();
    settled_mask(&mut h, layer);
    let mask = mask_of(&h, layer);
    let waits = CompileState::Compiling {
        since: std::time::Instant::now(),
    };
    let link = h.state().globe.link_for_test().clone();
    link.set_view_state_for_test(Some(waits));
    // A zoom in past the scale of the capture.
    h.state_mut().atlas.view.zoom *= 3.0;
    h.run_steps(60);
    assert!(std::sync::Arc::ptr_eq(&mask, &mask_of(&h, layer)));
    link.set_view_state_for_test(None);
    h.run_steps(60);
    assert!(!std::sync::Arc::ptr_eq(&mask, &mask_of(&h, layer)));
}

/// The page mask of `layer` in the open frame.
fn mask_of(h: &App, layer: vale_store::LayerId) -> std::sync::Arc<vale_app::mask::PageMask> {
    let frame = open_frame(h).id;
    let mask = h.state().pipeline.page_mask(frame, layer).cloned();
    mask.expect("the frame has a mask")
}

#[test]
#[ignore = "gpu"]
fn a_page_pan_or_zoom_out_does_not_capture_the_mask_again() {
    let _gpu = one_gpu_test();
    let (mut h, _, layer) = masked_atlas();
    settled_mask(&mut h, layer);
    let mask = mask_of(&h, layer);
    let (composes, renders) = (h.state().atlas.composes, h.state().atlas.tile_renders());
    for step in 0..4 {
        h.state_mut().atlas.view.offset += eframe::egui::vec2(40.0, -25.0);
        h.run_steps(30);
        assert!(
            std::sync::Arc::ptr_eq(&mask, &mask_of(&h, layer)),
            "pan {step}"
        );
    }
    assert_eq!(h.state().atlas.composes, composes);
    assert_eq!(h.state().atlas.tile_renders(), renders);

    h.state_mut().atlas.view.zoom *= 0.7;
    h.run_steps(30);
    assert!(std::sync::Arc::ptr_eq(&mask, &mask_of(&h, layer)));
    assert_eq!(h.state().atlas.composes, composes);

    // A zoom in past the scale of the capture captures the mask one time.
    h.state_mut().atlas.view.zoom *= 3.0;
    settled_mask(&mut h, layer);
    h.run_steps(30);
    assert!(!std::sync::Arc::ptr_eq(&mask, &mask_of(&h, layer)));
    assert_eq!(h.state().atlas.composes, composes + 1);
}

#[test]
#[ignore = "gpu"]
fn the_mask_covers_the_part_of_the_frame_that_was_off_screen_at_its_capture() {
    let _gpu = one_gpu_test();
    let (mut h, _, layer) = masked_atlas();
    let (pit, land) = (page_point(&mut h, 0.0, 0.0), page_point(&mut h, 6.0, 0.0));
    // The frame is larger than the screen, and the land is right of it.
    let width = h.ctx.content_rect().width();
    h.state_mut().atlas.view.zoom = 4.0;
    h.run_steps(4);
    let x = screen(&h, land).x;
    h.state_mut().atlas.view.offset.x += 1.3 * width - x;
    let rings = settled_mask(&mut h, layer);
    assert!(screen(&h, land).x > width);
    assert!(in_mask(&rings, land) && !in_mask(&rings, pit));

    // A pan shows the land with the mask of the capture.
    let mask = mask_of(&h, layer);
    let x = screen(&h, land).x;
    h.state_mut().atlas.view.offset.x += 0.5 * width - x;
    h.run_steps(30);
    assert!(std::sync::Arc::ptr_eq(&mask, &mask_of(&h, layer)));
    let at = screen(&h, land);
    h.remove_cursor();
    let image = h.render().unwrap();
    assert!(masked::red(image.get_pixel(at.x as u32, at.y as u32)));
}

#[test]
#[ignore = "gpu"]
fn an_undo_keeps_the_masks_of_the_other_frames() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _, layer) = masked_atlas();
    let state = h.state_mut();
    let session = vale_app::session::Session::open(&dir.path().join("w.gpkg"), &mut state.doc);
    state.session = Some(session.unwrap());
    state.save_waiting().unwrap();
    settled_mask(&mut h, layer);
    let mask = mask_of(&h, layer);
    vale_app::ui::atlas::add_frame(h.state_mut()).expect("a page takes a frame");
    h.run_steps(4);
    h.state_mut().save_waiting().unwrap();

    h.state_mut().undo();
    h.run_steps(30);
    assert_eq!(vale_app::ui::atlas::open_page(h.state()).frames.len(), 1);
    assert!(std::sync::Arc::ptr_eq(&mask, &mask_of(&h, layer)));
    let land = page_point(&mut h, 6.0, 0.0);
    let at = screen(&h, land);
    h.remove_cursor();
    let image = h.render().unwrap();
    assert!(masked::red(image.get_pixel(at.x as u32, at.y as u32)));
}

#[test]
#[ignore = "gpu"]
fn the_pixel_preview_draws_a_raster_layer_in_squares_of_the_page_pixels() {
    use vale_terrain::math::lonlat_to_dir;
    let _gpu = one_gpu_test();
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.set_layout(Layout::Pad);
    vale_app::ui::atlas::add_frame(&mut state).expect("a page takes a frame");
    state.globe.set_face_size(1024);
    let height = state.add_height();
    state.set_raster_display(height, RasterDisplay::Grey);
    state.set_raster_smoothing(height, false);
    state.set_raster_hillshade(height, false);
    // Stripes of two texels around the middle of the frame. One texel is
    // about 3 millimeters on the page.
    let center = [10.0, 20.0];
    let (face, a, b) = vale_terrain::face_of(lonlat_to_dir(center[0], center[1]));
    let texel = |s: f64| ((vale_terrain::warp(s) + 1.0) / 2.0 * 1024.0) as usize;
    let (cx, cy) = (texel(a), texel(b));
    let map = state.globe.raster_map_mut(height).unwrap();
    for y in cy - 100..cy + 100 {
        for x in cx - 100..cx + 100 {
            let level = if (x / 2) % 2 == 0 { 50000 } else { 15000 };
            map.set(face, x, y, level);
        }
    }
    let id = vale_app::ui::atlas::open_page(&state).frames[0].id;
    let frame = state.doc.project.atlas.frame_mut(id).unwrap();
    frame.center = center;
    frame.scale = 3.2e6;
    frame.graticule.on = false;
    // 36 dots per inch are half a pixel in each page point.
    vale_app::ui::atlas::edit_page(&mut state, |p| p.dpi = 36);
    state.touch();
    state.workspace = Workspace::Atlas;
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (1194.0, 834.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(4);
    let frame = open_frame(&h);
    let start = screen(&h, anchor(&frame.shape)) + eframe::egui::vec2(-60.0, 17.0);
    let place = h.state().atlas.place.unwrap();
    let side = place.pixels_per_page_point(1.0) / 0.5;
    assert!(side > 1.5, "{side}");
    // The square of the page pixel that shows a pixel of the row.
    let square = |i: u32| ((start.x + i as f32 + 0.5 - place.rect.min.x) / side).floor();
    // The places in the row where the value changes, and whether each of
    // them is on the edge of a square.
    let changes = |values: &[u8]| -> Vec<(u32, bool)> {
        (0..values.len() as u32 - 1)
            .filter(|&i| values[i as usize].abs_diff(values[i as usize + 1]) > 2)
            .map(|i| (i, square(i) != square(i + 1)))
            .collect()
    };

    let smooth = row(&mut h, start, 120);
    let inside = changes(&smooth).iter().filter(|(_, edge)| !edge).count();
    assert!(inside >= 5, "{smooth:?}");

    h.state_mut().atlas.pixel_preview = true;
    let squares = row(&mut h, start, 120);
    let found = changes(&squares);
    assert!(found.len() >= 5, "{squares:?}");
    assert!(found.iter().all(|(_, edge)| *edge), "{found:?} {squares:?}");
}

#[test]
#[ignore = "gpu"]
fn an_export_wider_than_the_largest_texture_draws_in_strips_with_no_seam() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _, _) = striped_app(dir.path(), 6.4e6);
    let frame = open_frame(&h);
    let bbox = vale_app::atlas::shape_bbox(&frame.shape);
    // The frame is wider and taller than 256 pixels at the export resolution.
    assert!(bbox.width().min(bbox.height()) * EXPORT_PIXELS_PER_MM > 600.0);
    h.state_mut().export_max_side = Some(256);
    let tiled = export_png(&mut h, &dir.path().join("tiled.png"));
    let count = h.state().export_strips;
    assert!(count >= 9, "{count} strips");

    h.state_mut().export_max_side = None;
    h.state_mut().export_strips = 0;
    let whole = export_png(&mut h, &dir.path().join("whole.png"));
    assert_eq!(h.state().export_strips, 1);
    let off = tiled
        .pixels()
        .zip(whole.pixels())
        .filter(|(a, b)| a.0.iter().zip(b.0).any(|(a, b)| a.abs_diff(b) > 8))
        .count();
    assert!(off <= 100, "{off} pixels differ");
}

/// An Atlas workspace with a red and a blue polygon layer that cover the
/// middle of the frame, in World, red below blue.
fn two_squares() -> (App, [vale_store::LayerId; 2]) {
    use vale_store::{Feature, Geometry, GeometryKind};
    use vale_style::Color;
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.set_layout(Layout::Pad);
    state.workspace = Workspace::Atlas;
    vale_app::ui::atlas::add_frame(&mut state).expect("a page takes a frame");
    let square = vec![
        [-60.0, -60.0],
        [60.0, -60.0],
        [60.0, 60.0],
        [-60.0, 60.0],
        [-60.0, -60.0],
    ];
    let ids = [RED, BLUE].map(|color| {
        let layer = state.doc.add_layer(GeometryKind::Polygon);
        let feature = Feature::new(
            Geometry::Polygons(vec![vec![square.clone()]]),
            Default::default(),
        );
        assert!(state.doc.project.add_feature(layer, feature));
        let style = &mut state.doc.entry_mut(layer).unwrap().style;
        style.set_fill(Some(Color::rgb(color[0], color[1], color[2])));
        style.set_stroke(None);
        layer
    });
    state.touch();
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (1194.0, 834.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(4);
    (h, ids)
}

const RED: [u8; 3] = [200, 30, 30];
const BLUE: [u8; 3] = [30, 30, 200];

fn close(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 8)
}

#[test]
#[ignore = "gpu"]
fn a_frame_draws_the_collections_of_its_map_in_their_stacking_order() {
    let _gpu = one_gpu_test();
    let (mut h, [red, _]) = two_squares();
    let frame = open_frame(&h);
    // Off the lines of the graticule.
    let middle = screen(&h, anchor(&frame.shape)) + eframe::egui::vec2(23.0, 17.0);
    let world = h.state().doc.project.world_collection();
    assert_eq!(h.state().doc.project.map_stack(frame.map), [world]);
    let top = pixel(&mut h, middle);
    assert!(close(top, BLUE), "{top:?}");

    // Red is also in a collection on top of World, and it draws once, at
    // its place in the top collection.
    let x = h.state_mut().add_collection_with("Top", red).unwrap();
    assert!(h.state_mut().add_map_collection(frame.map, x));
    assert_eq!(h.state().doc.project.map_stack(frame.map), [world, x]);
    let top = pixel(&mut h, middle);
    assert!(close(top, RED), "{top:?}");

    // World goes on top, so red is again at its place in World, below blue.
    assert!(h.state_mut().move_map_collection(frame.map, x, 0));
    let top = pixel(&mut h, middle);
    assert!(close(top, BLUE), "{top:?}");

    // A map without World draws only red.
    assert!(h.state_mut().remove_map_collection(frame.map, world));
    let top = pixel(&mut h, middle);
    assert!(close(top, RED), "{top:?}");
}

/// A second height layer on top of the first, filled with `level` and
/// shown in grey. The brush paints it.
fn add_grey(h: &mut App, level: u16) -> RasterId {
    let state = h.state_mut();
    let id = state.add_height();
    state.set_raster_display(id, RasterDisplay::Grey);
    state.globe.raster_map_mut(id).unwrap().fill(level);
    state.touch();
    h.run_steps(3);
    id
}

/// The raster layers of the list of the globe, from the bottom.
fn globe_rasters(h: &App) -> Vec<RasterId> {
    use vale_app::globe::StackItem;
    let stack = h.state().globe.stack().unwrap_or_default().iter();
    (stack.filter_map(|item| match item {
        StackItem::Raster { id, .. } => Some(*id),
        _ => None,
    }))
    .collect()
}

fn is_grey(pixel: [u8; 3], level: u16) -> bool {
    let [r, g, b] = pixel;
    r.abs_diff(grey_of(level)) <= 3 && r == g && g == b
}

#[test]
#[ignore = "gpu"]
fn a_frame_draws_a_raster_of_a_collection_that_the_globe_does_not_show() {
    let _gpu = one_gpu_test();
    let (level, below) = (40000, 20000);
    let (mut h, height) = atlas(level);
    // The brush paints the other layer, so the frame reads the copy of
    // `height`.
    let other = add_grey(&mut h, below);
    let frame = open_frame(&h);
    let middle = screen(&h, anchor(&frame.shape)) + eframe::egui::vec2(23.0, 17.0);
    let layer = h.state().doc.project.raster_layer(height).unwrap().id;
    let world = h.state().doc.project.world_collection();
    let state = h.state_mut();
    let x = state.add_collection_with("Rasters", layer).unwrap();
    assert!(state.add_map_collection(frame.map, x));
    assert!(state.set_in_collection(world, layer, false));
    assert!(state.check_collection(x, false));
    h.run_steps(4);
    assert_eq!(globe_rasters(&h), [other]);
    assert!(!h.state().globe.draws_full(height));
    let top = pixel(&mut h, middle);
    assert!(is_grey(top, level), "{top:?}");

    // The switch of the map turns it off.
    h.state_mut().set_map_shown(frame.map, layer, false);
    let top = pixel(&mut h, middle);
    assert!(is_grey(top, below), "{top:?}");
}

#[test]
#[ignore = "gpu"]
fn a_frame_draws_the_raster_layers_in_the_stacking_order_of_its_map() {
    let _gpu = one_gpu_test();
    let (lower_level, upper_level) = (40000, 20000);
    let (mut h, lower) = atlas(lower_level);
    let upper = add_grey(&mut h, upper_level);
    let frame = open_frame(&h);
    let middle = screen(&h, anchor(&frame.shape)) + eframe::egui::vec2(23.0, 17.0);
    let top = pixel(&mut h, middle);
    assert!(is_grey(top, upper_level), "{top:?}");

    // A collection on top of World in the map, and off on the globe, holds
    // the lower layer.
    let layer = h.state().doc.project.raster_layer(lower).unwrap().id;
    let world = h.state().doc.project.world_collection();
    let state = h.state_mut();
    let x = state.add_collection_with("Top", layer).unwrap();
    assert!(state.check_collection(x, false));
    assert!(state.add_map_collection(frame.map, x));
    assert_eq!(state.doc.project.map_stack(frame.map), [world, x]);
    let top = pixel(&mut h, middle);
    assert!(is_grey(top, lower_level), "{top:?}");
    assert_eq!(globe_rasters(&h), [lower, upper]);

    // World goes on top in the map.
    assert!(h.state_mut().move_map_collection(frame.map, x, 0));
    let top = pixel(&mut h, middle);
    assert!(is_grey(top, upper_level), "{top:?}");
    assert_eq!(globe_rasters(&h), [lower, upper]);
}

/// `two_squares` with a grey height layer of `level` in a collection "Top"
/// of its own, off on the globe and on top of World in the map of the
/// frame. Returns the app, the height layer, and the collection.
fn squares_under_grey(level: u16) -> (App, RasterId, vale_store::CollectionId) {
    let (mut h, _) = two_squares();
    let height = add_grey(&mut h, level);
    let frame = open_frame(&h);
    let layer = h.state().doc.project.raster_layer(height).unwrap().id;
    let world = h.state().doc.project.world_collection();
    let state = h.state_mut();
    let top = state.add_collection_with("Top", layer).unwrap();
    assert!(state.set_in_collection(world, layer, false));
    assert!(state.check_collection(top, false));
    assert!(state.add_map_collection(frame.map, top));
    assert_eq!(state.doc.project.map_stack(frame.map), [world, top]);
    h.run_steps(4);
    (h, height, top)
}

/// The pixel of an exported page at the page point `at`, in millimeters.
fn export_pixel(image: &image::RgbaImage, at: Point) -> [u8; 3] {
    let x = (at.x * EXPORT_PIXELS_PER_MM) as u32;
    let y = (at.y * EXPORT_PIXELS_PER_MM) as u32;
    let p = image.get_pixel(x, y);
    [p[0], p[1], p[2]]
}

#[test]
#[ignore = "gpu"]
fn a_raster_in_a_higher_collection_of_the_map_covers_a_vector_below() {
    let _gpu = one_gpu_test();
    let level = 40000;
    let (mut h, _, top) = squares_under_grey(level);
    let frame = open_frame(&h);
    let middle = screen(&h, anchor(&frame.shape)) + eframe::egui::vec2(23.0, 17.0);
    let got = pixel(&mut h, middle);
    assert!(is_grey(got, level), "{got:?}");
    screenshot::save(&mut h, "frame_raster_over_vector");

    // Top goes to the bottom of the map, below the squares.
    assert!(h.state_mut().move_map_collection(frame.map, top, 0));
    let got = pixel(&mut h, middle);
    assert!(close(got, BLUE), "{got:?}");
}

#[test]
#[ignore = "gpu"]
fn an_export_draws_a_raster_in_a_higher_collection_of_the_map_over_a_vector_below() {
    let _gpu = one_gpu_test();
    let level = 40000;
    let (mut h, height, top) = squares_under_grey(level);
    let frame = open_frame(&h);
    let at = anchor(&frame.shape) + kurbo::Vec2::new(23.0, 17.0);
    let dir = tempfile::tempdir().unwrap();
    let image = export_png(&mut h, &dir.path().join("over.png"));
    let got = export_pixel(&image, at);
    assert!(is_grey(got, level), "{got:?}");
    let one = images_in(&export_pdf(&mut h, &dir.path().join("one.pdf")));
    assert!(one > 0, "the PDF has no raster image");

    // A second raster layer at the bottom of the map, and a top raster
    // layer that multiplies: two runs of raster layers, each an image.
    let below = add_grey(&mut h, 20000);
    let layer = h.state().doc.project.raster_layer(below).unwrap().id;
    let world = h.state().doc.project.world_collection();
    let state = h.state_mut();
    let bottom = state.add_collection_with("Bottom", layer).unwrap();
    assert!(state.set_in_collection(world, layer, false));
    assert!(state.add_map_collection(frame.map, bottom));
    assert!(state.move_map_collection(frame.map, bottom, 0));
    let layer = state.doc.project.raster_layer(height).unwrap().id;
    let mut look = state.look(Some(frame.map), layer).unwrap();
    look.blend = BlendMode::Multiply;
    state.set_look(Some(frame.map), layer, look);
    state.touch();
    h.run_steps(4);
    let two = images_in(&export_pdf(&mut h, &dir.path().join("two.pdf")));
    assert_eq!(two, 2 * one);

    // Top goes to the bottom of the map, below the squares.
    let state = h.state_mut();
    assert!(state.move_map_collection(frame.map, top, 0));
    let image = export_png(&mut h, &dir.path().join("under.png"));
    let got = export_pixel(&image, at);
    assert!(close(got, BLUE), "{got:?}");
}

/// The number of raster images in a PDF file.
fn images_in(pdf: &[u8]) -> usize {
    String::from_utf8_lossy(pdf)
        .matches("/Subtype/Image")
        .count()
}

/// An Atlas workspace with a grey height layer of rough ground around
/// `meters`, whose land has the full detail, and a frame at the middle.
fn rough_atlas(meters: f64) -> (App, RasterId) {
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.set_layout(Layout::Pad);
    vale_app::ui::atlas::add_frame(&mut state).expect("a page takes a frame");
    state.globe.set_face_size(256);
    let height = state.add_height();
    state.set_raster_display(height, RasterDisplay::Grey);
    state.set_raster_rivers(height, false);
    state.set_raster_hillshade(height, false);
    assert!(state.set_raster_smoothing(height, true));
    assert!(state.set_raster_feature_size(height, 0.0));
    assert!(state.set_raster_sea_feature_size(height, 0.0));
    assert!(state.set_raster_blend_depth(height, 0.0));
    let map = state.globe.raster_map_mut(height).unwrap();
    for face in 0..6 {
        for y in 0..256 {
            for x in 0..256 {
                let rough = ((x * 7919 + y * 104_729 + face * 31) % 17) as f64 - 8.0;
                let level = vale_terrain::Elevation::default().level(meters + 60.0 * rough);
                map.set(face, x, y, level);
            }
        }
    }
    let id = vale_app::ui::atlas::open_page(&state).frames[0].id;
    let frame = state.doc.project.atlas.frame_mut(id).unwrap();
    frame.center = [10.0, 20.0];
    frame.scale = 3.2e7;
    frame.graticule.on = false;
    state.touch();
    state.workspace = Workspace::Atlas;
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (1194.0, 834.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(4);
    (h, height)
}

/// A row of 120 pixels through the middle of the frame, with the sea floor
/// size `points` in the map of the frame.
fn sea_row(h: &mut App, height: RasterId, points: f32) -> Vec<u8> {
    let frame = open_frame(h);
    let layer = h.state().doc.project.raster_layer(height).unwrap().id;
    h.state_mut()
        .edit_map_raster(frame.map, layer, height, |state| {
            state.set_raster_sea_feature_size(height, points);
        });
    let style = h.state().doc.map_style(frame.map, layer).unwrap();
    let smoothing = style.raster_symbolizer().unwrap().smoothing;
    assert_eq!(smoothing.sea_feature_size, points);
    h.state_mut().touch();
    h.run_steps(4);
    let start = screen(h, anchor(&frame.shape)) + eframe::egui::vec2(-60.0, 17.0);
    row(h, start, 120)
}

#[test]
#[ignore = "gpu"]
fn a_frame_smooths_the_sea_floor_by_the_sea_floor_size() {
    let _gpu = one_gpu_test();
    let (mut h, height) = rough_atlas(-4000.0);
    let rough = sea_row(&mut h, height, 0.0);
    let smooth = sea_row(&mut h, height, 8.0);
    let steps = |r: &[u8]| -> u32 { r.windows(2).map(|w| u32::from(w[0].abs_diff(w[1]))).sum() };
    assert!(steps(&smooth) * 2 < steps(&rough), "{rough:?} {smooth:?}");

    // The land does not change with the sea floor size.
    let (mut h, height) = rough_atlas(4000.0);
    let rough = sea_row(&mut h, height, 0.0);
    assert!(steps(&rough) > 20, "{rough:?}");
    assert_eq!(sea_row(&mut h, height, 8.0), rough);
}

/// A frame that reads a detail map smooths the sea floor by the sea floor
/// size, when the land has a finer size than the sea floor.
#[test]
#[ignore = "gpu"]
fn a_frame_with_a_detail_map_smooths_the_sea_floor_by_the_sea_floor_size() {
    use vale_terrain::math::lonlat_to_dir;
    let _gpu = one_gpu_test();
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.set_layout(Layout::Pad);
    vale_app::ui::atlas::add_frame(&mut state).expect("a page takes a frame");
    state.globe.set_face_size(8192);
    let height = state.add_height();
    state.set_raster_display(height, RasterDisplay::Grey);
    state.set_raster_rivers(height, false);
    state.set_raster_hillshade(height, false);
    assert!(state.set_raster_smoothing(height, true));
    assert!(state.set_raster_blend_depth(height, 0.0));
    let center = [10.0, 20.0];
    let (face, a, b) = vale_terrain::face_of(lonlat_to_dir(center[0], center[1]));
    let texel = |s: f64| ((vale_terrain::warp(s) + 1.0) / 2.0 * 8192.0) as usize;
    let (cx, cy) = (texel(a), texel(b));
    let map = state.globe.raster_map_mut(height).unwrap();
    for y in cy - 600..cy + 600 {
        for x in cx - 600..cx + 600 {
            let rough = ((x * 7919 + y * 104_729) % 17) as f64 - 8.0;
            let level = vale_terrain::Elevation::default().level(-4000.0 + 60.0 * rough);
            map.set(face, x, y, level);
        }
    }
    let id = vale_app::ui::atlas::open_page(&state).frames[0].id;
    let frame = state.doc.project.atlas.frame_mut(id).unwrap();
    frame.center = center;
    frame.scale = 4.0e6;
    frame.graticule.on = false;
    state.touch();
    state.workspace = Workspace::Atlas;
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (1194.0, 834.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(4);

    // The row with the land size `land` and the sea floor size 8 points,
    // once the frame has the tiles that it needs.
    let sea_row = |h: &mut App, land: f32| {
        let frame = open_frame(h);
        let layer = h.state().doc.project.raster_layer(height).unwrap().id;
        h.state_mut()
            .edit_map_raster(frame.map, layer, height, |state| {
                state.set_raster_feature_size(height, land);
                state.set_raster_sea_feature_size(height, 8.0);
            });
        h.state_mut().touch();
        for _ in 0..100 {
            h.run_steps(1);
            if h.state().globe.frame_details_ready(id.0) {
                break;
            }
        }
        h.run_steps(2);
        let level = h.state().globe.frame_detail_level(id.0, height);
        let start = screen(h, anchor(&frame.shape)) + eframe::egui::vec2(-60.0, 17.0);
        (level, row(h, start, 120))
    };
    let steps = |r: &[u8]| -> u32 { r.windows(2).map(|w| u32::from(w[0].abs_diff(w[1]))).sum() };
    let (fine_level, unequal) = sea_row(&mut h, 0.0);
    let (_, equal) = sea_row(&mut h, 8.0);
    assert!(
        fine_level.is_some(),
        "the full land detail needs a detail map"
    );
    assert!(
        steps(&unequal) <= steps(&equal) * 3 / 2 + 4,
        "{fine_level:?} {unequal:?} {equal:?}"
    );
}

/// The frame break distance of `land_frame_break`, in millimeters.
const FRAME_BREAK_MM: f64 = 10.0;

/// The masked atlas with its polygon layer hidden, and the frame cut to its
/// middle, 15 mm in from each side, with a frame break of the land. Returns
/// the app, the screen and the PNG export of the uncut frame with no
/// frame break, and the box of the uncut frame in page millimeters.
fn land_frame_break(
    dir: &std::path::Path,
) -> (App, image::RgbaImage, image::RgbaImage, kurbo::Rect) {
    let (mut h, _, layer) = masked_atlas();
    settled_mask(&mut h, layer);
    hide_in_frame(&mut h, layer);
    // The handles of a selected frame are not part of the map.
    h.state_mut().atlas.selection = vale_app::ui::atlas::AtlasSelection::None;
    h.remove_cursor();
    h.run_steps(4);
    let screen = h.render().unwrap();
    let png = export_png(&mut h, &dir.join("uncut.png"));
    let frame = open_frame(&h);
    let full = vale_app::atlas::shape_bbox(&frame.shape);
    let inner = full.inset(-15.0);
    let record = h.state_mut().doc.project.atlas.frame_mut(frame.id).unwrap();
    record.shape = vale_store::FrameShape::Rectangle([inner.x0, inner.y0, inner.x1, inner.y1]);
    record.frame_break.on = true;
    record.frame_break.distance_mm = FRAME_BREAK_MM;
    record.frame_break.area = vale_store::FrameBreakArea::Land;
    h.state_mut().touch();
    settled_mask(&mut h, vale_app::pipeline::FRAME_BREAK_KEY);
    (h, screen, png, full)
}

/// What a pixel of `land_frame_break` shows: `Some(true)` for land, `Some(false)`
/// for the paper, and `None` for anything else.
fn land_or_paper(p: &image::Rgba<u8>) -> Option<bool> {
    let [r, g, b, _] = p.0;
    if r.min(g).min(b) > 240 {
        return Some(false);
    }
    (masked::ground(p) == masked::Ground::Land).then_some(true)
}

/// Whether each pixel at most `r` pixels from `(x, y)` shows the same
/// ground as it.
fn away_from_coast(image: &image::RgbaImage, (x, y): (u32, u32), r: u32) -> bool {
    let kind = masked::ground(image.get_pixel(x, y));
    let near = (x - r..=x + r).flat_map(|x| (y - r..=y + r).map(move |y| (x, y)));
    matches!(kind, masked::Ground::Land | masked::Ground::Sea)
        && near
            .into_iter()
            .all(|(x, y)| masked::ground(image.get_pixel(x, y)) == kind)
}

#[test]
#[ignore = "gpu"]
fn a_land_frame_break_draws_the_land_outside_the_frame_on_the_screen_and_in_the_png() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let (mut h, uncut_screen, uncut_png, full) = land_frame_break(dir.path());
    let frame = open_frame(&h);
    let state = h.state_mut();
    let region =
        (state.pipeline.frame_break(&state.doc, &frame)).expect("the frame has a frame break");
    h.remove_cursor();
    h.run_steps(4);
    let cut_screen = h.render().unwrap();
    let cut_png = export_png(&mut h, &dir.path().join("cut.png"));
    masked::save_images("frame-break-screen", &uncut_screen, &cut_screen);
    masked::save_images("frame-break-png", &uncut_png, &cut_png);
    let inner = vale_app::atlas::shape_bbox(&frame.shape);
    let place = h.state().atlas.place.unwrap();
    let ppp = h.ctx.pixels_per_point();
    let on_screen = |p: Point| {
        let at = place.to_screen(p) * ppp;
        (at.x as u32, at.y as u32)
    };
    let in_png = |p: Point| {
        let e = EXPORT_PIXELS_PER_MM;
        ((p.x * e) as u32, (p.y * e) as u32)
    };
    let (mut land, mut sea, mut far) = (0, 0, 0);
    let steps = |a: f64, b: f64| (0..((b - a) / 0.5) as u32).map(move |i| a + 0.5 * f64::from(i));
    for y in steps(full.y0 + 0.5, full.y1 - 0.5) {
        for x in steps(full.x0 + 0.5, full.x1 - 0.5) {
            let p = Point::new(x, y);
            let dx = (inner.x0 - x).max(x - inner.x1).max(0.0);
            let dy = (inner.y0 - y).max(y - inner.y1).max(0.0);
            let d = dx.hypot(dy);
            let (s, e) = (on_screen(p), in_png(p));
            let screen = land_or_paper(cut_screen.get_pixel(s.0, s.1));
            let png = land_or_paper(cut_png.get_pixel(e.0, e.1));
            if d > FRAME_BREAK_MM + 1.0 {
                assert_eq!(
                    (screen, png),
                    (Some(false), Some(false)),
                    "past the distance at {p:?}"
                );
                far += 1;
                continue;
            }
            if !(1.0..FRAME_BREAK_MM - 1.0).contains(&d)
                || !away_from_coast(&uncut_screen, s, 3)
                || !away_from_coast(&uncut_png, e, 8)
            {
                continue;
            }
            let uncut = masked::ground(uncut_screen.get_pixel(s.0, s.1));
            if vale_app::frame_break::contains(&region.outside, p) {
                assert_eq!(
                    uncut,
                    masked::Ground::Land,
                    "the region is on land at {p:?}"
                );
                assert_eq!((screen, png), (Some(true), Some(true)), "land at {p:?}");
                land += 1;
            } else if uncut == masked::Ground::Sea {
                assert_eq!((screen, png), (Some(false), Some(false)), "sea at {p:?}");
                sea += 1;
            }
        }
    }
    assert!(land > 100 && sea > 100 && far > 100, "{land} {sea} {far}");
}

/// Saves the PNG export of `land_frame_break` with "Whole parts" off, as
/// `frame-break-whole-parts-plain.png`, and on, as `frame-break-whole-parts.png`.
#[test]
#[ignore = "gpu"]
fn manual_land_frame_break_with_whole_parts() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _, _, _) = land_frame_break(dir.path());
    let cut = export_png(&mut h, &dir.path().join("cut.png"));
    let id = open_frame(&h).id;
    let record = h.state_mut().doc.project.atlas.frame_mut(id).unwrap();
    record.frame_break.whole_parts = true;
    h.state_mut().touch();
    settled_mask(&mut h, vale_app::pipeline::FRAME_BREAK_KEY);
    let whole = export_png(&mut h, &dir.path().join("whole.png"));
    masked::save_images("frame-break-whole-parts", &cut, &whole);
}

/// True if a pixel shows the fill of the masked layer.
fn mask_fill(p: &image::Rgba<u8>) -> bool {
    let [r, g, b, _] = p.0;
    r > 150 && g < 70 && b < 70
}

/// Cuts the frame of the masked atlas to a box around its middle, with a
/// frame break of `area`, and checks that the masked layer keeps its mask
/// in the frame break on the screen and in the PNG, and that nothing draws
/// outside the region. A frame break of a layer has a hidden polygon
/// around the frame as its area.
fn check_masked_frame_break(
    area: vale_store::FrameBreakArea,
    name: &str,
    atlas: fn() -> (App, RasterId, vale_store::LayerId),
) {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _, layer) = atlas();
    // The label moves with the shape.
    let map = open_frame(&h).map;
    assert!(h.state_mut().doc.set_label_classes(map, layer, &[]));
    h.state_mut().touch();
    settled_mask(&mut h, layer);
    h.state_mut().atlas.selection = vale_app::ui::atlas::AtlasSelection::None;
    h.remove_cursor();
    h.run_steps(4);
    let uncut_screen = h.render().unwrap();
    let uncut_png = export_png(&mut h, &dir.path().join("uncut.png"));
    let frame = open_frame(&h);
    let full = vale_app::atlas::shape_bbox(&frame.shape);
    // A box around the middle that cuts the two polygons of the masked layer.
    let at = |fx: f64, fy: f64| (full.x0 + fx * full.width(), full.y0 + fy * full.height());
    let (x0, y0) = at(0.45, 0.375);
    let (x1, y1) = at(0.55, 0.625);
    let inner = kurbo::Rect::new(x0, y0, x1, y1);
    let text =
        r#"{"type":"Polygon","coordinates":[[[-80,-60],[80,-60],[80,70],[-80,70],[-80,-60]]]}"#;
    let doc = &mut h.state_mut().doc;
    let polygon = doc.add_imported(vale_import::geojson::read_str("area", text).unwrap())[0];
    assert!(doc.set_shown(frame.map, polygon, false));
    let record = doc.project.atlas.frame_mut(frame.id).unwrap();
    record.shape = vale_store::FrameShape::Rectangle([inner.x0, inner.y0, inner.x1, inner.y1]);
    record.frame_break.on = true;
    record.frame_break.distance_mm = FRAME_BREAK_MM;
    record.frame_break.area = area;
    record.frame_break.layer = Some(polygon);
    h.state_mut().touch();
    if area == vale_store::FrameBreakArea::Land {
        settled_mask(&mut h, vale_app::pipeline::FRAME_BREAK_KEY);
    }
    settled_mask(&mut h, layer);
    let frame = open_frame(&h);
    let state = h.state_mut();
    let region =
        (state.pipeline.frame_break(&state.doc, &frame)).expect("the frame has a frame break");
    h.remove_cursor();
    h.run_steps(4);
    let cut_screen = h.render().unwrap();
    let cut_png = export_png(&mut h, &dir.path().join("cut.png"));
    masked::save_images(&format!("{name}-screen"), &uncut_screen, &cut_screen);
    masked::save_images(&format!("{name}-png"), &uncut_png, &cut_png);
    let place = h.state().atlas.place.unwrap();
    let ppp = h.ctx.pixels_per_point();
    let on_screen = |p: Point| {
        let at = place.to_screen(p) * ppp;
        (at.x as u32, at.y as u32)
    };
    let in_png = |p: Point| {
        let e = EXPORT_PIXELS_PER_MM;
        ((p.x * e) as u32, (p.y * e) as u32)
    };
    let (mut on, mut off, mut far) = (0, 0, 0);
    let paper = |p: &image::Rgba<u8>| p.0[..3].iter().all(|c| *c > 240);
    let steps = |a: f64, b: f64| (0..((b - a) / 0.5) as u32).map(move |i| a + 0.5 * f64::from(i));
    for y in steps(full.y0 + 0.5, full.y1 - 0.5) {
        for x in steps(full.x0 + 0.5, full.x1 - 0.5) {
            let p = Point::new(x, y);
            // Away from the edge of the region.
            let around = [(0.0, 0.0), (-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)];
            let around = around.map(|(dx, dy)| Point::new(x + dx, y + dy));
            let (s, e) = (on_screen(p), in_png(p));
            let in_region = |q: &Point| vale_app::frame_break::contains(&region.region, *q);
            if !around.iter().any(in_region) {
                let (screen, png) = (cut_screen.get_pixel(s.0, s.1), cut_png.get_pixel(e.0, e.1));
                assert!(paper(screen) && paper(png), "outside at {p:?}");
                far += 1;
                continue;
            }
            let outside = |q: &Point| vale_app::frame_break::contains(&region.outside, *q);
            if !around.iter().all(outside) {
                continue;
            }
            let near = |image: &image::RgbaImage, (x, y): (u32, u32), r: u32| {
                let kind = mask_fill(image.get_pixel(x, y));
                (x - r..=x + r)
                    .all(|x| (y - r..=y + r).all(|y| mask_fill(image.get_pixel(x, y)) == kind))
            };
            if !near(&uncut_screen, s, 3) || !near(&uncut_png, e, 8) {
                continue;
            }
            let uncut = mask_fill(uncut_screen.get_pixel(s.0, s.1));
            let screen = mask_fill(cut_screen.get_pixel(s.0, s.1));
            let png = mask_fill(cut_png.get_pixel(e.0, e.1));
            assert_eq!((screen, png), (uncut, uncut), "at {p:?}");
            match uncut {
                true => on += 1,
                false => off += 1,
            }
        }
    }
    assert!(on > 50 && off > 50 && far > 100, "{on} {off} {far}");
}

#[test]
#[ignore = "gpu"]
fn a_masked_layer_keeps_its_mask_in_a_frame_break_of_a_layer() {
    check_masked_frame_break(
        vale_store::FrameBreakArea::Layer,
        "frame-break-masked-layer",
        masked_atlas,
    );
}

#[test]
#[ignore = "gpu"]
fn a_masked_layer_keeps_its_mask_in_a_frame_break_of_the_land() {
    check_masked_frame_break(
        vale_store::FrameBreakArea::Land,
        "frame-break-masked-land",
        masked_atlas,
    );
}

/// The heights of the mask of `banded_atlas`, in meters: a band in the
/// middle of the land.
const BAND: (f64, f64) = (500.0, 1200.0);

/// The masked atlas with its polygon layer hidden, and in its place a
/// polygon layer over the whole frame with the mask of the heights in
/// `BAND`.
fn banded_atlas() -> (App, RasterId, vale_store::LayerId) {
    let (mut h, height, old) = masked_atlas();
    let text =
        r#"{"type":"Polygon","coordinates":[[[-80,-60],[80,-60],[80,70],[-80,70],[-80,-60]]]}"#;
    let map = open_frame(&h).map;
    let state = h.state_mut();
    let doc = &mut state.doc;
    assert!(doc.set_shown(map, old, false));
    let layer = doc.add_imported(vale_import::geojson::read_str("band", text).unwrap())[0];
    let raster = doc.project.raster_layer(height).unwrap().id;
    let style = &mut doc.entry_mut(layer).unwrap().style;
    style.set_fill(Some(masked::MASK_FILL));
    style.set_stroke(None);
    style.style.mask = Some(vale_style::Mask::Raster {
        layer: raster,
        min: Some(BAND.0),
        max: Some(BAND.1),
        offset: 0.0,
    });
    state.sync_globe();
    state.touch();
    h.run_steps(4);
    (h, height, layer)
}

#[test]
#[ignore = "gpu"]
fn a_frame_break_of_a_layer_masked_to_the_land_follows_the_coast() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let (mut h, height, old) = masked_atlas();
    let text =
        r#"{"type":"Polygon","coordinates":[[[-80,-60],[80,-60],[80,70],[-80,70],[-80,-60]]]}"#;
    let map = open_frame(&h).map;
    let state = h.state_mut();
    let doc = &mut state.doc;
    assert!(doc.set_shown(map, old, false));
    let layer = doc.add_imported(vale_import::geojson::read_str("land", text).unwrap())[0];
    let raster = doc.project.raster_layer(height).unwrap().id;
    let style = &mut doc.entry_mut(layer).unwrap().style;
    style.set_fill(Some(masked::MASK_FILL));
    style.set_stroke(None);
    style.style.mask = Some(vale_style::Mask::Raster {
        layer: raster,
        min: Some(0.0),
        max: None,
        offset: 0.0,
    });
    assert!(doc.set_label_classes(map, layer, &[]));
    state.sync_globe();
    state.touch();
    settled_mask(&mut h, layer);
    h.state_mut().atlas.selection = vale_app::ui::atlas::AtlasSelection::None;
    h.remove_cursor();
    h.run_steps(4);
    let uncut_screen = h.render().unwrap();
    let uncut_png = export_png(&mut h, &dir.path().join("uncut.png"));
    let frame = open_frame(&h);
    let full = vale_app::atlas::shape_bbox(&frame.shape);
    let inner = full.inset(-15.0);
    let record = h.state_mut().doc.project.atlas.frame_mut(frame.id).unwrap();
    record.shape = vale_store::FrameShape::Rectangle([inner.x0, inner.y0, inner.x1, inner.y1]);
    record.frame_break.on = true;
    record.frame_break.distance_mm = FRAME_BREAK_MM;
    record.frame_break.area = vale_store::FrameBreakArea::Layer;
    record.frame_break.layer = Some(layer);
    h.state_mut().touch();
    settled_mask(&mut h, layer);
    let frame = open_frame(&h);
    let state = h.state_mut();
    let region =
        (state.pipeline.frame_break(&state.doc, &frame)).expect("the frame has a frame break");
    h.remove_cursor();
    h.run_steps(4);
    let cut_screen = h.render().unwrap();
    let cut_png = export_png(&mut h, &dir.path().join("cut.png"));
    masked::save_images("frame-break-coast-screen", &uncut_screen, &cut_screen);
    masked::save_images("frame-break-coast-png", &uncut_png, &cut_png);
    let place = h.state().atlas.place.unwrap();
    let ppp = h.ctx.pixels_per_point();
    let on_screen = |p: Point| {
        let at = place.to_screen(p) * ppp;
        (at.x as u32, at.y as u32)
    };
    let in_png = |p: Point| {
        let e = EXPORT_PIXELS_PER_MM;
        ((p.x * e) as u32, (p.y * e) as u32)
    };
    let paper = |p: &image::Rgba<u8>| p.0[..3].iter().all(|c| *c > 240);
    let near = |image: &image::RgbaImage, (x, y): (u32, u32), r: u32| {
        let kind = mask_fill(image.get_pixel(x, y));
        (x - r..=x + r).all(|x| (y - r..=y + r).all(|y| mask_fill(image.get_pixel(x, y)) == kind))
    };
    let (mut land, mut sea) = (0, 0);
    let steps = |a: f64, b: f64| (0..((b - a) / 0.5) as u32).map(move |i| a + 0.5 * f64::from(i));
    for y in steps(full.y0 + 0.5, full.y1 - 0.5) {
        for x in steps(full.x0 + 0.5, full.x1 - 0.5) {
            let p = Point::new(x, y);
            let dx = (inner.x0 - x).max(x - inner.x1).max(0.0);
            let dy = (inner.y0 - y).max(y - inner.y1).max(0.0);
            let d = dx.hypot(dy);
            let (s, e) = (on_screen(p), in_png(p));
            if !(1.0..FRAME_BREAK_MM - 1.0).contains(&d)
                || !near(&uncut_screen, s, 3)
                || !near(&uncut_png, e, 8)
            {
                continue;
            }
            let uncut = mask_fill(uncut_screen.get_pixel(s.0, s.1));
            let (screen, png) = (cut_screen.get_pixel(s.0, s.1), cut_png.get_pixel(e.0, e.1));
            let outside = vale_app::frame_break::contains(&region.outside, p);
            assert_eq!(outside, uncut, "the region follows the coast at {p:?}");
            if uncut {
                assert!(mask_fill(screen) && mask_fill(png), "land at {p:?}");
                land += 1;
            } else {
                assert!(paper(screen) && paper(png), "sea at {p:?}");
                sea += 1;
            }
        }
    }
    assert!(land > 100 && sea > 100, "{land} {sea}");
}

#[test]
#[ignore = "gpu"]
fn a_band_mask_of_a_large_polygon_stays_in_a_frame_break_of_the_land() {
    check_masked_frame_break(
        vale_store::FrameBreakArea::Land,
        "frame-break-band-land",
        banded_atlas,
    );
}

#[test]
#[ignore = "gpu"]
fn a_band_mask_of_a_large_polygon_stays_in_a_frame_break_of_a_layer() {
    check_masked_frame_break(
        vale_store::FrameBreakArea::Layer,
        "frame-break-band-layer",
        banded_atlas,
    );
}

#[test]
#[ignore = "gpu"]
fn the_pdf_image_of_a_land_frame_break_covers_its_region() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let (mut h, ..) = land_frame_break(dir.path());
    let frame = open_frame(&h);
    let state = h.state_mut();
    let region =
        (state.pipeline.frame_break(&state.doc, &frame)).expect("the frame has a frame break");
    let inner = vale_app::atlas::shape_bbox(&frame.shape);
    // The land breaks out at the bottom of the frame.
    assert!(region.bbox.y1 > inner.y1 + 1.0, "{:?}", region.bbox);
    let pdf = export_pdf(&mut h, &dir.path().join("frame-break.pdf"));
    let (width, height) = (widest_image(&pdf), tallest_image(&pdf));
    let (width, height) = (f64::from(width), f64::from(height));
    let e = EXPORT_PIXELS_PER_MM;
    assert!(width >= region.bbox.width() * e, "{width}");
    assert!(height >= region.bbox.height() * e, "{height}");
    let reach = 2.0 * FRAME_BREAK_MM;
    assert!(width <= (inner.width() + reach) * e + 2.0, "{width}");
    assert!(height <= (inner.height() + reach) * e + 2.0, "{height}");
}

fn tallest_image(pdf: &[u8]) -> u32 {
    let raw = String::from_utf8_lossy(pdf);
    (raw.match_indices("/Height"))
        .filter_map(|(at, key)| {
            let rest = raw[at + key.len()..].trim_start();
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().ok()
        })
        .max()
        .unwrap_or(0)
}

#[test]
#[ignore = "gpu"]
fn a_straight_band_edge_has_no_stairs_in_a_frame_and_in_an_export() {
    let _gpu = one_gpu_test();
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.set_layout(Layout::Pad);
    state.workspace = Workspace::Atlas;
    vale_app::ui::atlas::add_frame(&mut state).expect("a page takes a frame");
    let id = vale_app::ui::atlas::open_page(&state).frames[0].id;
    state.globe.set_face_size(128);
    let height = state.add_height();
    state.set_raster_display(height, RasterDisplay::Bands);
    state.set_raster_rivers(height, false);
    state.set_raster_hillshade(height, false);
    state.set_raster_feature_size(height, 0.0);
    state.set_raster_sea_feature_size(height, 0.0);
    let (blue, yellow) = ([40, 60, 200], [220, 200, 40]);
    lines::two_bands(state.globe.bands_mut(height).unwrap(), blue, yellow);
    // Flat ground at sea level next to the land.
    lines::set_edge(state.globe.raster_map_mut(height).unwrap(), 0.0, 900.0);
    let record = state.doc.project.atlas.frame_mut(id).unwrap();
    record.center = [0.0, 0.0];
    // A texel is about 80 km, so it is 8 mm wide.
    record.scale = 1.0e7;
    record.graticule.on = false;
    state.sync_globe();
    state.touch();
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (1194.0, 834.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(6);
    h.remove_cursor();
    h.run_steps(2);

    let inside = frame_inside(&h);
    let places: Vec<(Point, bool)> = lines::edge_sides(128)
        .into_iter()
        .map(|(d, high)| {
            let (lon, lat) = vale_terrain::math::dir_to_lonlat(d);
            (page_point(&mut h, lon, lat), high)
        })
        .filter(|(p, _)| inside.contains(*p))
        .collect();
    assert!(places.len() > 60, "{}", places.len());
    let shown = h.render().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let page = export_png(&mut h, &dir.path().join("edge.png"));
    let scale = h.ctx.pixels_per_point();
    for (p, high) in places {
        let at = screen(&h, p) * scale;
        lines::assert_side(shown.get_pixel(at.x as u32, at.y as u32), high, "frame");
        let [x, y] = [p.x, p.y].map(|v| (v * EXPORT_PIXELS_PER_MM) as u32);
        lines::assert_side(page.get_pixel(x, y), high, "export");
    }
}

#[test]
#[ignore = "gpu"]
fn a_frame_and_an_export_do_not_show_the_rock_overlay() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    // The stroke lifts the sea floor, so all the land is new rock.
    let (mut h, height) = atlas(20000);
    let state = h.state_mut();
    assert_eq!(state.set_rock_detail(height, Some(1)), Ok(true));
    let map = state.globe.raster_map_mut(height).unwrap();
    map.begin_stroke_with(vale_terrain::RockRule::New, 1, 0.003);
    for (face, y, x) in (0..6).flat_map(|f| (0..128 * 128).map(move |k| (f, k / 128, k % 128))) {
        map.set(face, x, y, 50000);
    }
    assert!(map.end_stroke());
    assert!(!map.rock().unwrap().is_empty());
    let pictures = [false, true].map(|on| {
        h.state_mut().globe.preview.rock = on;
        h.state_mut().touch();
        h.run_steps(4);
        let screen = h.render().unwrap();
        let page = export_png(&mut h, &dir.path().join("page.png"));
        let options = color_options(ProjectionKind::Equirectangular, 512);
        let path = dir.path().join("colors.png");
        (screen, page, export_colors(&mut h, height, options, &path))
    });
    assert!(pictures[0] == pictures[1]);
    // The overlay shows in the globe workspace.
    let [on, off] = [true, false].map(|on| {
        h.state_mut().workspace = Workspace::Globe;
        h.state_mut().globe.preview.rock = on;
        h.run_steps(4);
        for _ in 0..400 {
            h.step();
            if !h.state().pipeline.vtiles().loading() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        h.run_steps(2);
        h.render().unwrap()
    });
    let differ = on.pixels().zip(off.pixels()).filter(|(a, b)| a != b);
    assert!(differ.count() > 10_000);
}

/// The options of an export in colors, `width` pixels wide.
fn color_options(kind: ProjectionKind, width: usize) -> RasterExport {
    let projection = ProjectionSpec {
        kind,
        ..equirectangular()
    };
    let bounds = LonLatBounds::WORLD;
    let plane = Plane::new(projection, bounds).unwrap();
    RasterExport {
        content: Content::Colors,
        format: RasterFormat::Png8,
        size: Some((width, plane.height_for(width))),
        projection,
        bounds,
        ..RasterExport::default()
    }
}

/// Starts an export of the layer `id` through the app.
fn start_colors(h: &mut App, id: RasterId, options: RasterExport, path: &std::path::Path) {
    let spec = RasterExportSpec {
        id,
        export: options,
        name: "colors.png".to_string(),
    };
    h.state_mut()
        .run_action(Action::ExportRaster(spec, path.to_path_buf()));
    assert!(h.state().color_export.is_some(), "{}", h.state().status);
}

/// Waits for the end of the export.
fn end_colors(h: &mut App) {
    let start = std::time::Instant::now();
    while h.state().globe.exporting() || h.state().color_export.is_some() {
        assert!(start.elapsed().as_secs() < 600, "the export did not end");
        h.run_steps(1);
    }
    h.run_steps(1);
}

fn export_colors(
    h: &mut App,
    id: RasterId,
    options: RasterExport,
    path: &std::path::Path,
) -> image::RgbaImage {
    start_colors(h, id, options, path);
    end_colors(h);
    image::open(path).unwrap().to_rgba8()
}

#[test]
#[ignore = "gpu"]
fn an_export_in_colors_has_the_colors_of_the_layer_in_a_frame() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let (mut h, height, polygons) = masked_atlas();
    hide_in_frame(&mut h, polygons);
    let state = h.state_mut();
    state.set_raster_hillshade(height, true);
    let map = vale_app::ui::atlas::open_page(state).frames[0].map;
    let layer = state.doc.project.raster_layer(height).unwrap().id;
    state.copy_globe_style(map, layer);
    state.touch();
    h.run_steps(4);
    let page = export_png(&mut h, &dir.path().join("page.png"));

    let kind = ProjectionKind::EqualEarth;
    let options = color_options(kind, 4096);
    let plane = options.plane().unwrap();
    let image = export_colors(&mut h, height, options, &dir.path().join("colors.png"));
    let projection = vale_sphere::Projection::new(plane.spec, 1.0).unwrap();
    let scale = f64::from(image.width()) / plane.extent.width();
    let (mut same, mut count, mut seen) = (0, 0, std::collections::BTreeSet::new());
    for i in -10..=10 {
        for j in -10..=10 {
            let (lon, lat) = (f64::from(i) * 1.3 + 0.4, f64::from(j) * 1.3 + 0.4);
            let p = page_point(&mut h, lon, lat);
            let a = page.get_pixel(
                (p.x * EXPORT_PIXELS_PER_MM) as u32,
                (p.y * EXPORT_PIXELS_PER_MM) as u32,
            );
            let q = projection.forward([lon, lat]).unwrap();
            let b = image.get_pixel(
                ((q.x - plane.extent.x0) * scale) as u32,
                ((plane.extent.y1 - q.y) * scale) as u32,
            );
            assert_eq!(b[3], 255);
            count += 1;
            same += u32::from((0..3).all(|c| a[c].abs_diff(b[c]) <= 12));
            seen.insert(b.0.map(|c| c / 32));
        }
    }
    assert!(seen.len() >= 2, "the image has one color: {seen:?}");
    // A place next to a coast or a steep slope can differ.
    assert!(same * 100 >= count * 90, "{same} of {count} places");
}

#[test]
#[ignore = "gpu"]
fn an_export_in_colors_is_transparent_off_the_map_and_has_no_seam() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let (mut h, height, _) = masked_atlas();
    let options = color_options(ProjectionKind::EqualEarth, 1000);
    let whole = export_colors(&mut h, height, options, &dir.path().join("whole.png"));
    let (width, rows) = whole.dimensions();
    assert_eq!((width, rows), {
        let (w, h) = options.size.unwrap();
        (w as u32, h as u32)
    });
    for corner in [(0, 0), (width - 1, 0), (0, rows - 1), (width - 1, rows - 1)] {
        assert_eq!(whole.get_pixel(corner.0, corner.1).0, [0; 4]);
    }
    assert_eq!(whole.get_pixel(width / 2, rows / 2)[3], 255);

    let before = h.state().export_strips;
    h.state_mut().export_max_side = Some(300);
    let tiles = export_colors(&mut h, height, options, &dir.path().join("tiles.png"));
    assert_eq!(h.state().export_strips - before, 8);
    let off = (tiles.pixels().zip(whole.pixels()))
        .filter(|(a, b)| a.0.iter().zip(b.0).any(|(a, b)| a.abs_diff(b) > 8))
        .count();
    assert!(off <= 100, "{off} pixels differ");
}

#[test]
#[ignore = "gpu"]
fn a_cancel_of_an_export_in_colors_removes_the_file() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let (mut h, height, _) = masked_atlas();
    h.state_mut().export_max_side = Some(300);
    let path = dir.path().join("colors.png");
    let options = color_options(ProjectionKind::Equirectangular, 4000);
    start_colors(&mut h, height, options, &path);
    h.run_steps(3);
    assert!(h.state().globe.export_progress().is_some());
    h.state_mut().globe.cancel_export();
    end_colors(&mut h);
    assert!(!path.exists());
}
