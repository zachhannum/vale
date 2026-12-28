use std::process::ExitCode;

use anyhow::Context;
use clap::Parser;
use vale_app::app::run_window;
use vale_app::cli::{
    Args, apply_export_form, apply_frame, apply_globe, apply_import, apply_measure, apply_tool,
    apply_view, export_heightmap, parse_pair,
};
use vale_app::globe::stroke_test::Kind as StrokeKind;
use vale_app::globe::{FACE_SIZE, WINDOW_FACE_SIZE};
use vale_app::headless;
use vale_app::pipeline::Pipeline;
use vale_app::session::Session;
use vale_app::ui::desk::Platform;
use vale_app::ui::pad::ModeGroup;
use vale_app::ui::pad::flyout::Flyout;
use vale_app::ui::raster_form::RasterForm;
use vale_app::ui::world_form::WorldForm;
use vale_app::ui::{Action, AppState};

fn run() -> anyhow::Result<u8> {
    let args = Args::parse();
    if let Some(done) = export_heightmap(&args)? {
        let path = done.path.display();
        println!("wrote {path} ({} x {})", done.width, done.height);
        return Ok(0);
    }
    let export = args.export_atlas.is_some() || args.export_heightmap.is_some();
    if (export || !args.export_page.is_empty())
        && let Some(path) = &args.project
        && !path.is_file()
    {
        anyhow::bail!("the project file {} does not exist", path.display());
    }
    let mut doc = args.document()?;
    let session = match &args.project {
        Some(path) => {
            Some(Session::open(path, &mut doc).with_context(|| format!("{}", path.display()))?)
        }
        None => None,
    };
    let page_export = args.page_export()?;
    let size = args.size()?;
    let mut pipeline = Pipeline::new();
    apply_view(&args, &mut doc, &mut pipeline, size)?;
    let ratio = args.pixel_ratio;

    let headless_run = args.export.is_some()
        || args.export_atlas.is_some()
        || args.export_heightmap.is_some()
        || page_export.is_some()
        || args.screenshot.is_some()
        || !args.probe.is_empty()
        || args.report
        || args.stroke_test
        || args.ridge_test
        || args.zoom_test;
    let new_state = |doc, face_size| -> anyhow::Result<AppState> {
        let mut state = AppState::new(doc)?;
        // A new world gets a file next to the project file.
        state.projects = args.locations(!headless_run);
        state.recover_projects();
        if args.starts_on_projects(!headless_run) {
            state.show_projects();
        }
        state.workspace = args.workspace;
        state.set_layout(args.layout);
        if let Some(theme) = args.theme {
            state.desk.theme = theme;
        }
        if args.desk_menu {
            state.desk.menu.toggle();
        }
        state.desk.platform = args.platform;
        state.desk.start.menu_of = args.world_menu.clone();
        if let (Some(panel), Some(aim)) = (args.drag_panel, args.drag_to) {
            state.desk.docking.hold(panel, aim);
        }
        state.pad.workspace = args.workspace;
        for tabs in &args.tabs {
            state.pad.dock_mut().open_tabs(tabs);
        }
        for panel in &args.panel {
            state.pad.dock_mut().open_new(*panel);
        }
        if let Some(width) = args.dock_width {
            state.pad.dock_mut().set_width(width);
        }
        vale_app::cli::apply_brush_mode(&args, &mut state)?;
        state.pad.flyouts.open = args
            .brush_modes
            .then(|| Flyout::Brush(ModeGroup::of(state.globe.brush.mode)));
        state.desk.modes.open = args.brush_modes;
        state.desk.rail.edge = args.rail_edge;
        apply_measure(&args, &mut state)?;
        apply_frame(&args, &mut state)?;
        if args.dock_hidden {
            // The Frame panel of the selected frame opens before the dock
            // collapses.
            if state.atlas.frame().is_some() {
                state
                    .pad
                    .docks
                    .atlas
                    .follow_grouped(vale_app::ui::pad::Panel::Properties);
                state.pad.atlas_selection = Some(state.atlas.selection);
            }
            state.pad.dock_mut().collapsed = true;
        }
        for n in &args.fold_pane {
            if let Some(pane) = n
                .checked_sub(1)
                .and_then(|i| state.pad.dock_mut().panes.get_mut(i))
            {
                pane.folded = true;
            }
        }
        let world = &state.doc.project.world;
        state.world_form = args.world_form.map(|mode| WorldForm::open(mode, world));
        state.settings_page = args.settings.then(Default::default);
        state.settings.forced.clone_from(&args.feature);
        // `run_window` reads the settings of the computer.
        state.settings.has_choice = args.platform == Platform::Win;
        if args.worlds_menu && args.layout == vale_app::ui::Layout::Desktop {
            state.desk.menu.toggle_world();
        } else if args.worlds_menu {
            vale_app::ui::pad::toggle_worlds(&mut state);
        }
        state.pad.panels_menu = args.panels_menu;
        state.pad.view_menu = args.view_menu;
        state.pad.collections_menu = args.collections_menu;
        state.pad.add = args.add_menu;
        apply_globe(&args, &mut state.globe, face_size)?;
        state.form_face_size = args.face_size.map(|size| size as usize);
        if args.raster_form {
            state.raster_form = Some(RasterForm::open(&state));
        }
        apply_export_form(&args, &mut state)?;
        if let Some(session) = &session {
            state.open_rasters(session.load_display_maps()?);
        }
        Ok(state)
    };
    if !headless_run {
        if let Err(e) = vale_app::log_file::install_desktop() {
            eprintln!("log: {e}");
        }
        let mut state = new_state(doc, WINDOW_FACE_SIZE)?;
        state.text_size = args.text_size;
        apply_import(&args, &mut state, false)?;
        apply_tool(&args, &mut state)?;
        // The start screen opens only if the last run ended there.
        let restore = args.starts_on_projects(true) && !args.start_screen;
        let frames = args.smoke_frames.map(u64::from);
        run_window(state, size, frames, session, restore)?;
        return Ok(0);
    }
    if args.export_atlas.is_some() || page_export.is_some() {
        let mut state = new_state(doc.clone(), FACE_SIZE)?;
        state.headless = false;
        let action = match (&args.export_atlas, &page_export) {
            (Some(path), _) => Action::ExportAtlas(path.clone()),
            (None, Some((number, path))) => {
                let page = state
                    .doc
                    .project
                    .atlas
                    .pages
                    .get(number - 1)
                    .with_context(|| {
                        format!(
                            "page {number} is outside the atlas of {} pages",
                            state.doc.project.atlas.pages.len()
                        )
                    })?;
                state.atlas.page = page.id;
                Action::Export(path.clone())
            }
            (None, None) => unreachable!(),
        };
        let setup = egui_kittest::wgpu::default_wgpu_setup();
        let mut harness = headless::ui_harness(state, (128.0, 128.0), 1.0, setup);
        harness.set_render_every_step(true);
        harness.run_steps(3);
        harness.state_mut().run_action(action);
        // The export waits for the tiles of the map frames.
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_secs(600) {
            harness.run_steps(1);
            if harness.state().atlas_export.is_none() {
                break;
            }
        }
        if harness.state().atlas_export.is_some() {
            anyhow::bail!("the atlas export did not end");
        }
        let status = &harness.state().status;
        if !status.starts_with("Exported ") {
            anyhow::bail!("{status}");
        }
        let path = args
            .export_atlas
            .as_ref()
            .or_else(|| page_export.as_ref().map(|(_, path)| path))
            .unwrap();
        println!("wrote {}", path.display());
        return Ok(0);
    }
    if let Some((id, options)) = vale_app::cli::color_export(&args, &doc)? {
        let path = args.export_heightmap.clone().context("no file")?;
        let mut state = new_state(doc.clone(), FACE_SIZE)?;
        state.headless = false;
        // The full detail of the layer comes from the project file.
        state.session = session;
        let setup = egui_kittest::wgpu::default_wgpu_setup();
        let mut harness = headless::ui_harness(state, (128.0, 128.0), 1.0, setup);
        harness.set_render_every_step(true);
        harness.run_steps(3);
        let state = harness.state_mut();
        state.export_raster_with(id, Some(options), path.clone());
        let start = std::time::Instant::now();
        while harness.state().export_note.is_none() {
            if start.elapsed() > std::time::Duration::from_secs(600) {
                anyhow::bail!("the export did not end");
            }
            harness.run_steps(1);
        }
        let status = &harness.state().status;
        if !status.starts_with("Exported ") {
            anyhow::bail!("{status}");
        }
        println!("{status}");
        println!("wrote {}", path.display());
        return Ok(0);
    }
    if args.stroke_test {
        let state = new_state(doc.clone(), FACE_SIZE)?;
        let kind = StrokeKind::Brush(vale_app::globe::stroke_test::SECONDS);
        print!("{}", headless::stroke_test(state, size, ratio, kind)?);
    }
    if args.ridge_test {
        let state = new_state(doc.clone(), WINDOW_FACE_SIZE)?;
        print!(
            "{}",
            headless::stroke_test(state, size, ratio, StrokeKind::Ridge)?
        );
    }
    if args.zoom_test {
        let state = new_state(doc.clone(), FACE_SIZE)?;
        println!("{}", headless::zoom_test(state, size, ratio)?);
    }

    let mut composed = None;
    if let Some(path) = &args.export {
        composed = Some(headless::export(&doc, size, ratio, path)?);
        println!("wrote {}", path.display());
    }
    if let Some(path) = &args.screenshot {
        if args.map_only {
            let image = headless::map_png(&doc, size, ratio)?;
            headless::write_file(path, &image.png)?;
            println!(
                "wrote {} ({} x {})",
                path.display(),
                image.width,
                image.height
            );
            composed = Some(image.composed);
        } else {
            let state = new_state(doc.clone(), FACE_SIZE)?;
            // The renderer can make the face size smaller, and that drops an
            // import. So the import runs after the renderer is there.
            let (camera, fold) = (args.camera_region()?, args.fold_region()?);
            let import = |state: &mut AppState| {
                state.text_size = args.text_size;
                state.pad.camera = camera;
                state.pad.fold = fold;
                apply_import(&args, state, true)?;
                apply_tool(&args, state)?;
                // The flyout of the brush modes closes while no layer is
                // painted, so it opens after the import.
                if args.brush_modes {
                    let group = ModeGroup::of(state.globe.brush.mode);
                    state.pad.flyouts.open = Some(Flyout::Brush(group));
                    // A group with sections opens the section of the mode.
                    let mut modes = group.modes().iter();
                    let index = modes.position(|m| m.2 == state.globe.brush.mode);
                    state.pad.section = index
                        .filter(|_| !group.sections().is_empty())
                        .map(|i| group.section_of(i));
                }
                Ok(())
            };
            let safe_area = args.safe_area()?;
            let (image, state) = headless::ui_png_safe(state, size, ratio, safe_area, import)?;
            if args.import_heightmap.is_some() || args.import_ramp.is_some() {
                println!("{}", state.status);
            }
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)?;
            }
            image.save(path)?;
            println!(
                "wrote {} ({} x {})",
                path.display(),
                image.width(),
                image.height()
            );
            composed = state.composed;
        }
    }
    for spec in &args.probe {
        let at = parse_pair(spec)?;
        match headless::probe(&doc, size, ratio, at)? {
            Some((pos, [r, g, b])) => println!(
                "probe {},{} -> page {:.1},{:.1} rgb {r},{g},{b}",
                at[0], at[1], pos.x, pos.y
            ),
            None => println!("probe {},{} -> not visible", at[0], at[1]),
        }
    }
    if args.report {
        let composed = match composed {
            Some(c) => c,
            None => headless::map_png(&doc, size, ratio)?.composed,
        };
        print!("{}", headless::report(&doc, &composed));
    }
    Ok(0)
}

fn main() -> ExitCode {
    vale_app::trace::install();
    // A trace of the whole run goes to the folder that VALE_TRACE_DIR names.
    if let Some(dir) = std::env::var_os("VALE_TRACE_DIR") {
        match vale_app::trace::start(std::path::Path::new(&dir)) {
            Ok(path) => eprintln!("trace: {}", path.display()),
            Err(e) => eprintln!("trace: {e}"),
        }
    }
    let code = match run() {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("error: {e:#}");
            vale_app::log_file::write(&format!("error: {e:#}"));
            ExitCode::from(1)
        }
    };
    vale_app::trace::stop();
    code
}
