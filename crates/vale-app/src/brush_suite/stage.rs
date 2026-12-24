//! The app that the suite paints with: one device, one renderer, and one
//! project file in the folder of the suite.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui::{self, Rect, pos2, vec2};
use eframe::egui_wgpu::{RenderState, RendererOptions, wgpu};
use vale_globe::math::V3;
use vale_globe::view::GlobeView;
use vale_shell::offscreen::{Offscreen, Picture};
use vale_store::{RasterDisplay, RasterId};
use vale_terrain::{Heightmap, Mode};

use super::cases::{Case, Ground};
use super::replay::{self, Difference, Replay, Rivers};
use crate::document::Document;
use crate::globe::brush::{BrushSettings, FIXED_FLOW, Sample};
use crate::globe::compile;
use crate::globe::gpu::CompileState;
use crate::globe::{Globe, Tool};
use crate::session::Session;
use crate::settings::GraphicsBackend;
use crate::ui::AppState;

/// The size of the window, in points.
const WINDOW: [f32; 2] = [1200.0, 800.0];
/// The side of the part of the window that a picture shows, in points. The
/// panels do not cover it.
const PICTURE: u32 = 360;
/// The radius of the globe in the window for each kilometer, in points.
const POINTS_PER_KM: f64 = 0.36;
/// The middle of the ground, in degrees. An edge between two faces of the
/// heightmap goes through it.
const MIDDLE: (f64, f64) = (45.0, 10.0);
/// The longest wait for the end of one step.
const LIMIT: Duration = Duration::from_secs(300);
/// The frames in a row with no work that end a step.
const IDLE_FRAMES: usize = 3;
/// The most texels of the GPU heightmap that one read copies.
const READ_TEXELS: usize = 1 << 24;

pub(super) struct Stage {
    ctx: egui::Context,
    state: AppState,
    render_state: RenderState,
    offscreen: Offscreen,
    raster: RasterId,
    time: f64,
    /// The errors of the device that no mode took.
    errors: Arc<Mutex<Vec<String>>>,
    /// The ground of the heightmap.
    ground: Option<Ground>,
    /// The mode of the case. A step waits for its shaders.
    wanted: Option<Mode>,
}

/// The part of the frame around the middle of the ground.
fn crop(picture: &Picture) -> Vec<u8> {
    let side = PICTURE.min(picture.width).min(picture.height) as usize;
    let (width, height) = (picture.width as usize, picture.height as usize);
    let (x, y) = ((width - side) / 2, (height - side) / 2);
    let rows = picture.pixels.chunks_exact(4 * width).skip(y).take(side);
    rows.flat_map(|row| &row[4 * x..4 * (x + side)])
        .copied()
        .collect()
}

impl Stage {
    /// Makes a device as the window does, and opens a new project with one
    /// height layer in the folder `dir`.
    pub(super) fn new(
        dir: &Path,
        backend: GraphicsBackend,
        face_size: usize,
        world_km: f64,
    ) -> Result<Stage, String> {
        let config = crate::trace::wgpu_options(backend);
        let render_state = pollster::block_on(async {
            let instance = config.wgpu_setup.new_instance().await;
            // The window has the same options.
            let options = RendererOptions::default();
            RenderState::create(&config, &instance, None, options).await
        })
        .map_err(|e| e.to_string())?;
        let errors: Arc<Mutex<Vec<String>>> = Arc::default();
        let note = |errors: &Arc<Mutex<Vec<String>>>| {
            let errors = errors.clone();
            move |text: String| {
                let mut errors = errors.lock().unwrap_or_else(PoisonError::into_inner);
                errors.push(text);
            }
        };
        let (error, lost) = (note(&errors), note(&errors));
        let device = &render_state.device;
        device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| error(e.to_string())));
        device.set_device_lost_callback(move |reason, text| {
            // The drop of the device calls this too.
            if reason != wgpu::DeviceLostReason::Destroyed {
                lost(format!("the device is lost: {text}"));
            }
        });

        let mut doc = Document::empty();
        doc.set_radius_km(world_km);
        let mut state = AppState::new(doc).map_err(|e| e.to_string())?;
        state.headless = true;
        let path = dir.join("brush-suite.gpkg");
        // A run that stopped can leave its file.
        let _ = std::fs::remove_file(&path);
        state.session = Some(Session::open(&path, &mut state.doc).map_err(|e| e.to_string())?);
        state.globe.set_face_size(face_size);
        // A stroke waits for the workers, so equal strokes have equal steps.
        state.globe.set_rivers_sync(true);
        state.globe.attach(&render_state);
        state.gpu = crate::gpu_info::GpuInfo::new(&render_state.adapter.get_info());
        crate::trace::attach_gpu(&render_state);
        crate::ui::desk::frame_mask::attach(&render_state);
        let raster = state.add_height();
        // A change of a few meters shows in the greys.
        state.set_raster_display(raster, RasterDisplay::Grey);
        let globe = &mut state.globe;
        if globe.map.face_size() != face_size {
            return Err(format!("the device cannot show {face_size} texels"));
        }
        globe.tool = Tool::Brush;
        globe.preview.graticule = false;
        globe.view = GlobeView::centered(MIDDLE.0, MIDDLE.1);
        let small = 0.45 * f64::from(WINDOW[0].min(WINDOW[1]));
        globe.view.zoom = POINTS_PER_KM * world_km / small;
        let mut stage = Stage {
            ctx: egui::Context::default(),
            state,
            offscreen: Offscreen::new(render_state.clone()),
            render_state,
            raster,
            time: 0.0,
            errors,
            ground: None,
            wanted: None,
        };
        stage.settle()?;
        Ok(stage)
    }

    /// The name of the adapter and the name of the backend.
    pub(super) fn adapter(&self) -> (String, String) {
        let info = self.render_state.adapter.get_info();
        (info.name, format!("{:?}", info.backend))
    }

    /// The errors of the device since the last call.
    pub(super) fn take_errors(&mut self) -> Vec<String> {
        let mut errors = self.errors.lock().unwrap_or_else(PoisonError::into_inner);
        let mut errors = std::mem::take(&mut *errors);
        if self.state.globe.gpu_failed() {
            errors.push("a command buffer failed".to_string());
        }
        errors
    }

    pub(super) fn map(&self) -> &Heightmap {
        &self.state.globe.map
    }

    pub(super) fn world_km(&self) -> f64 {
        self.state.globe.world_km
    }

    fn middle() -> V3 {
        vale_globe::math::lonlat_to_dir(MIDDLE.0, MIDDLE.1)
    }

    pub(super) fn places(&self, case: &Case) -> Vec<V3> {
        case.places(Stage::middle(), self.state.globe.world_km)
    }

    /// Runs one frame of the app and renders it.
    fn frame(&mut self) -> Result<(), String> {
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                pos2(0.0, 0.0),
                vec2(WINDOW[0], WINDOW[1]),
            )),
            time: Some(self.time),
            ..Default::default()
        };
        if let Some(viewport) = input.viewports.get_mut(&input.viewport_id) {
            viewport.native_pixels_per_point = Some(1.0);
        }
        self.time += 1.0 / 60.0;
        let state = &mut self.state;
        let output = self.ctx.run_ui(input, |ui| crate::ui::draw(ui, state));
        self.offscreen.paint(&self.ctx, output);
        // The readbacks of the frame arrive in this wait.
        let wait = wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(LIMIT),
        };
        let polled = self.render_state.device.poll(wait);
        polled.map(drop).map_err(|e| format!("the GPU: {e}"))
    }

    /// Runs frames until the globe has no work. A stroke that waits for
    /// Apply is applied.
    pub(super) fn settle(&mut self) -> Result<(), String> {
        let start = Instant::now();
        let wanted = self.wanted;
        let compiles = |globe: &Globe| {
            let state = wanted.map(|mode| globe.brush_shaders(mode));
            matches!(state, Some(CompileState::Compiling { .. }))
        };
        let mut idle = 0;
        while idle < IDLE_FRAMES {
            if start.elapsed() > LIMIT {
                return Err("the stroke did not end".to_string());
            }
            self.frame()?;
            let globe = &mut self.state.globe;
            if globe.holding().is_some() && globe.held_idle() {
                globe.apply_held();
            }
            let busy = globe.busy()
                || globe.loading()
                || globe.details_loading()
                || globe.rivers_pending()
                || compile::compiling()
                || compiles(globe);
            idle = if busy { 0 } else { idle + 1 };
            if compile::compiling() || compiles(&self.state.globe) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        Ok(())
    }

    /// Puts the ground of a case on the heightmap, and gives the brush the
    /// settings of the case.
    pub(super) fn prepare(&mut self, case: &Case) -> Result<(), String> {
        let raster = self.raster;
        let rivers = case.pass == super::cases::Pass::Rivers;
        self.state.set_raster_rivers(raster, rivers);
        if self.ground != Some(case.ground) {
            let globe = &mut self.state.globe;
            let texels = case
                .ground
                .texels(&globe.map, Stage::middle(), globe.world_km);
            for (face, x, y, level) in texels {
                globe.map.set(face, x, y, level);
            }
            self.ground = Some(case.ground);
        }
        // The panel gives the brush the kept settings of a mode in the
        // frame after its choice.
        self.state.globe.brush.mode = case.mode;
        self.state.globe.request_brush(case.mode);
        self.wanted = Some(case.mode);
        self.settle()?;
        let old = self.state.globe.brush;
        let mut brush = BrushSettings {
            mode: case.mode,
            value_range: old.value_range,
            world_km: old.world_km,
            elevation: old.elevation,
            ..BrushSettings::default()
        };
        (case.settings)(&mut brush);
        self.state.globe.brush = brush;
        self.settle()?;
        if self.state.globe.brush_shaders(case.mode) == CompileState::Failed {
            return Err("the shaders of the brush did not compile".to_string());
        }
        self.save()
    }

    /// Forgets the ground, so that the next case makes it again.
    pub(super) fn spoil(&mut self) {
        self.ground = None;
    }

    /// Paints the stroke of a case, with one place of the pen in each frame.
    pub(super) fn stroke(&mut self, case: &Case) -> Result<(), String> {
        let radius = case.radius_km / self.state.globe.world_km;
        self.state.globe.pen_down();
        for dir in self.places(case) {
            let sample = Sample {
                dir: Some(dir),
                flow: FIXED_FLOW,
                radius,
            };
            self.state.globe.pen_sample(sample, Instant::now());
            self.frame()?;
        }
        self.state.globe.pen_up();
        self.settle()
    }

    /// Paints the stroke of a case, and returns what the CPU gives for the
    /// same changes.
    pub(super) fn stroke_and_replay(&mut self, case: &Case) -> Result<Replay, String> {
        let before = self.map().snapshot();
        let globe = &self.state.globe;
        let rivers: Rivers = globe.brush_rivers();
        globe.start_recording();
        let painted = self.stroke(case);
        let ops = self.state.globe.take_recording();
        painted?;
        let fill = case.mode == Mode::Coastline;
        Ok(replay::replay(&before, rivers, ops, fill))
    }

    /// Writes the waiting changes to the project file.
    pub(super) fn save(&mut self) -> Result<(), String> {
        self.state.save_waiting().map_err(|e| e.to_string())
    }

    /// Takes back the last stroke, or puts it back.
    pub(super) fn step(&mut self, redo: bool) -> Result<(), String> {
        self.save()?;
        if redo {
            self.state.redo();
        } else {
            self.state.undo();
        }
        self.settle()
    }

    /// The heightmap in the project file.
    pub(super) fn file_map(&mut self) -> Result<Heightmap, String> {
        self.save()?;
        let session = self.state.session.as_ref().ok_or("no project file")?;
        session.wait_for_save();
        let rasters = session.rasters();
        let raster = rasters.iter().find(|r| r.id == self.raster);
        let raster = raster.ok_or("the file has no layer")?;
        let stop = std::sync::atomic::AtomicBool::new(false);
        let map = Session::read_map(session.database(), raster, &stop);
        map.map_err(|e| e.to_string())?
            .ok_or_else(|| "no heightmap".to_string())
    }

    /// The picture of the ground in the last frame.
    pub(super) fn picture(&self) -> Result<Vec<u8>, String> {
        self.offscreen.read().map(|picture| crop(&picture))
    }

    /// Compares the whole heightmap on the GPU with the heightmap.
    pub(super) fn gpu_difference(&self) -> Result<Difference, String> {
        let map = self.map();
        let (n, tile) = (map.face_size(), map.tile_size());
        let rows = (0..6).flat_map(|face| {
            (0..n).step_by(tile).map(move |y0| {
                let (y1, x1) = ((y0 + tile).min(n), n);
                (face, vale_terrain::TexelRect { x0: 0, y0, x1, y1 })
            })
        });
        let rows: Vec<_> = rows.collect();
        let mut found = Difference::default();
        for part in rows.chunks((READ_TEXELS / (n * tile)).max(1)) {
            let levels = vale_globe::gpu::read_full(&self.render_state, part)
                .ok_or("the GPU gives no heightmap")?;
            for (&(face, rect), levels) in part.iter().zip(&levels) {
                let mut own = Vec::with_capacity(levels.len());
                map.read_rect(face, rect, &mut own);
                found.add(&own, levels, 0);
            }
        }
        Ok(found)
    }
}
