use clap::Parser;
use kurbo::Point;
use vale_app::cli::{Args, apply_view};
use vale_app::document::Document;
use vale_app::pipeline::Pipeline;
use vale_sphere::ProjectionKind;

fn parse(args: &[&str]) -> Args {
    let mut v = vec!["vale-app"];
    v.extend_from_slice(args);
    Args::try_parse_from(v).unwrap()
}

#[test]
fn defaults() {
    let a = parse(&[]);
    assert_eq!(a.size().unwrap(), (1280.0, 800.0));
    // Each sample has new feature UUIDs, so the projects are not equal.
    let (doc, sample) = (a.document().unwrap(), Document::sample());
    assert_eq!(doc.frame, sample.frame);
    assert_eq!(doc.project.world, sample.project.world);
    let shape = |d: &Document| -> Vec<(String, usize)> {
        let layers = d.project.layers().iter();
        layers.map(|l| (l.name.clone(), l.features.len())).collect()
    };
    assert_eq!(shape(&doc), shape(&sample));
}

#[test]
fn center_and_projection() {
    let a = parse(&["--center", "-100,40", "--projection", "orthographic"]);
    let doc = a.document().unwrap();
    let spec = doc.projection(doc.first_map());
    assert_eq!(spec.kind, ProjectionKind::Orthographic);
    assert_eq!((spec.lon0, spec.lat0), (-100.0, 40.0));
}

#[test]
fn bad_names() {
    let e = parse(&["--projection", "nope"]).document().unwrap_err();
    assert!(e.to_string().contains("equal-earth"));
    let e = parse(&["--hide", "Nope"]).document().unwrap_err();
    assert!(e.to_string().contains("Land"));
}

#[test]
fn sizes() {
    assert_eq!(
        parse(&["--size", "800x600"]).size().unwrap(),
        (800.0, 600.0)
    );
    assert!(parse(&["--size", "800"]).size().is_err());
}

#[test]
fn safe_areas() {
    let insets = parse(&["--safe-area", "59,0,34,0"])
        .safe_area()
        .unwrap()
        .unwrap()
        .0;
    assert_eq!(
        (insets.top, insets.right, insets.bottom, insets.left),
        (59.0, 0.0, 34.0, 0.0)
    );
    assert!(parse(&[]).safe_area().unwrap().is_none());
    assert!(parse(&["--safe-area", "59,0,34"]).safe_area().is_err());
    assert!(parse(&["--safe-area", "59,0,-34,0"]).safe_area().is_err());
}

#[test]
fn camera_regions() {
    let region = parse(&["--camera-region", "409,9,30,30"])
        .camera_region()
        .unwrap()
        .unwrap();
    assert_eq!((region.left(), region.top()), (409.0, 9.0));
    assert_eq!((region.width(), region.height()), (30.0, 30.0));
    assert!(parse(&[]).camera_region().unwrap().is_none());
    assert!(
        parse(&["--camera-region", "409,9,30"])
            .camera_region()
            .is_err()
    );
    assert!(
        parse(&["--camera-region", "409,9,0,30"])
            .camera_region()
            .is_err()
    );
}

#[test]
fn fold_regions() {
    let region = parse(&["--fold-region", "461,0,28,669"])
        .fold_region()
        .unwrap()
        .unwrap();
    assert_eq!(
        (region.left(), region.width(), region.height()),
        (461.0, 28.0, 669.0)
    );
    assert!(parse(&[]).fold_region().unwrap().is_none());
    assert!(parse(&["--fold-region", "461,0,28"]).fold_region().is_err());
}

#[test]
fn look_at_and_zoom() {
    let a = parse(&["--look-at", "139.7,35.7", "--zoom", "4"]);
    let size = a.size().unwrap();
    let mut doc = a.document().unwrap();
    let mut p = Pipeline::new();
    let fit = p.fit_scale(&doc, size).unwrap();
    apply_view(&a, &mut doc, &mut p, size).unwrap();
    let q = p
        .lonlat_to_page(&doc, size, [139.7, 35.7])
        .unwrap()
        .unwrap();
    assert!((q - Point::new(640.0, 400.0)).hypot() < 1e-6);
    let scale = doc.frame.view.unwrap().scale;
    assert!((scale / (4.0 * fit) - 1.0).abs() < 1e-12);
}

#[test]
fn the_layout_and_the_panels_come_from_the_flags() {
    use vale_app::ui::pad::Panel;
    use vale_app::ui::{Layout, Workspace};
    let args = Args::parse_from(["vale-app"]);
    assert_eq!(args.layout, Layout::Desktop);
    assert!(args.panel.is_empty());
    let flags = ["--layout", "pad", "--panel", "brush", "--panel", "layers"];
    let args = Args::parse_from(["vale-app"].into_iter().chain(flags));
    assert_eq!(args.workspace, Workspace::Globe);
    assert_eq!(args.layout, Layout::Pad);
    assert_eq!(args.panel, vec![Panel::Brush, Panel::Layers]);
    assert!(args.tabs.is_empty() && args.dock_width.is_none());
    let flags = [
        "--tabs",
        "layers,toolbox",
        "--tabs",
        "brush",
        "--dock-width",
        "460",
    ];
    let args = Args::parse_from(["vale-app"].into_iter().chain(flags));
    let tabs = vec![vec![Panel::Layers, Panel::Toolbox], vec![Panel::Brush]];
    assert_eq!((args.tabs, args.dock_width), (tabs, Some(460.0)));
    assert!(Args::try_parse_from(["vale-app", "--tabs", "layers,moon"]).is_err());
    assert!(Args::try_parse_from(["vale-app", "--tabs", "item"]).is_err());
    let flags = [
        "--workspace",
        "atlas",
        "--tabs",
        "properties,labels",
        "--frame",
        "2",
    ];
    let args = Args::parse_from(["vale-app"].into_iter().chain(flags));
    assert_eq!(args.tabs, vec![vec![Panel::Properties, Panel::Labels]]);
    assert_eq!(args.frame, Some(2));
    assert_eq!(args.world_form, None);
    assert!(!args.brush_modes);
    let args = Args::parse_from(["vale-app", "--layout", "pad", "--brush-modes"]);
    assert!(args.brush_modes);
    assert!(!args.panels_menu);
    let args = Args::parse_from(["vale-app", "--layout", "pad", "--panels-menu"]);
    assert!(args.panels_menu);
    assert!(!args.view_menu);
    let args = Args::parse_from(["vale-app", "--layout", "pad", "--view-menu"]);
    assert!(args.view_menu);
    assert!(!args.dock_hidden);
    let args = Args::parse_from(["vale-app", "--layout", "pad", "--dock-hidden"]);
    assert!(args.dock_hidden);
    assert!(args.fold_pane.is_empty());
    let args = Args::parse_from(["vale-app", "--fold-pane", "1", "--fold-pane", "3"]);
    assert_eq!(args.fold_pane, [1, 3]);
    assert!(Args::try_parse_from(["vale-app", "--more-tools"]).is_err());
    let args = Args::parse_from(["vale-app", "--world-form", "new"]);
    assert_eq!(
        args.world_form,
        Some(vale_app::ui::world_form::FormMode::New)
    );
}

#[test]
fn the_export_of_the_heightmap_needs_a_project() {
    let args = parse(&["--project", "w.gpkg", "--export-heightmap", "w.tif"]);
    assert_eq!(args.export_heightmap, Some("w.tif".into()));
    assert_eq!(parse(&[]).export_heightmap, None);
    let error = Args::try_parse_from(["vale-app", "--export-heightmap", "w.tif"]).unwrap_err();
    assert_eq!(
        error.kind(),
        clap::error::ErrorKind::MissingRequiredArgument
    );
    assert!(error.to_string().contains("--project"), "{error}");
}

#[test]
fn atlas_exports_take_a_project_and_a_one_based_page() {
    let atlas = parse(&["--project", "w.gpkg", "--export-atlas", "atlas.pdf"]);
    assert_eq!(atlas.export_atlas, Some("atlas.pdf".into()));

    let page = parse(&["--project", "w.gpkg", "--export-page", "2", "page.pdf"]);
    assert_eq!(page.page_export().unwrap(), Some((2, "page.pdf".into())));
    let zero = parse(&["--project", "w.gpkg", "--export-page", "0", "page.png"]);
    assert!(
        zero.page_export()
            .unwrap_err()
            .to_string()
            .contains("above zero")
    );

    for flags in [
        vec!["--export-atlas", "atlas.pdf"],
        vec!["--export-page", "1", "page.pdf"],
    ] {
        let args = std::iter::once("vale-app").chain(flags);
        let error = Args::try_parse_from(args).unwrap_err();
        assert_eq!(
            error.kind(),
            clap::error::ErrorKind::MissingRequiredArgument
        );
        assert!(error.to_string().contains("--project"), "{error}");
    }
}

#[test]
fn measure_reads_an_open_path_and_a_closed_path() {
    use vale_app::cli::parse_measure;

    let open = parse_measure("0,0 40,10  -20.5,40").unwrap();
    assert_eq!(open.positions(), [[0.0, 0.0], [40.0, 10.0], [-20.5, 40.0]]);
    assert!(!open.closed);

    let closed = parse_measure("0,0 40,10 20,40 0,0").unwrap();
    assert_eq!(closed.positions(), [[0.0, 0.0], [40.0, 10.0], [20.0, 40.0]]);
    assert!(closed.closed);

    let flag = parse(&["--measure", "-10,5 10,5"]);
    assert_eq!(flag.measure.as_deref(), Some("-10,5 10,5"));
    assert_eq!(parse(&[]).measure, None);
}

#[test]
fn measure_rejects_bad_paths() {
    use vale_app::cli::parse_measure;

    for (spec, part) in [
        ("0,0", "two or more places"),
        ("", "two or more places"),
        ("0,0 0,0", "two or more places"),
        ("0,0 10,0 0,0", "three or more places"),
        ("0,0 10", "expected LON,LAT"),
        ("0,0 x,1", "not a number"),
    ] {
        let error = format!("{:#}", parse_measure(spec).unwrap_err());
        assert!(error.contains("--measure"), "{spec}: {error}");
        assert!(error.contains(part), "{spec}: {error}");
    }
}

#[test]
fn measure_chooses_the_tool_in_the_open_workspace() {
    use vale_app::cli::apply_measure;
    use vale_app::globe::Tool;
    use vale_app::ui::atlas::AtlasTool;
    use vale_app::ui::{AppState, Workspace};

    for workspace in ["globe", "atlas"] {
        let args = parse(&["--workspace", workspace, "--measure", "0,0 40,10 20,40 0,0"]);
        let mut state = AppState::new(Document::sample()).unwrap();
        state.workspace = args.workspace;
        apply_measure(&args, &mut state).unwrap();
        assert!(state.measuring(), "{workspace}");
        assert!(state.measure.closed);
        assert_eq!(state.measure.points.len(), 3);
        match state.workspace {
            Workspace::Globe => assert_eq!(state.globe.tool, Tool::Measure),
            Workspace::Atlas => assert_eq!(state.atlas.tool, AtlasTool::Measure),
        }
        // The first frame keeps the path.
        state.sync_measure();
        assert_eq!(state.measure.points.len(), 3, "{workspace}");
    }
}

#[test]
fn frame_selects_a_map_frame_of_the_open_page() {
    use vale_app::cli::apply_frame;
    use vale_app::ui::AppState;
    use vale_app::ui::atlas::{AtlasSelection, open_page};

    let mut state = AppState::new(Document::sample()).unwrap();
    apply_frame(&parse(&["--frame", "2"]), &mut state).unwrap();
    // A page with fewer frames gets new frames.
    let frames = open_page(&state).frames.clone();
    assert!(frames.len() >= 2);
    assert_eq!(state.atlas.selection, AtlasSelection::Frame(frames[1].id));
    apply_frame(&parse(&["--frame", "1"]), &mut state).unwrap();
    assert_eq!(state.atlas.selection, AtlasSelection::Frame(frames[0].id));
    assert!(apply_frame(&parse(&["--frame", "0"]), &mut state).is_err());
}

#[test]
fn the_export_form_flags_open_the_form_with_a_format_and_a_range() {
    use vale_app::cli::apply_export_form;
    use vale_app::ui::export_form::PagesMode;
    use vale_app::ui::{AppState, ExportFormat};
    let a = parse(&[
        "--workspace",
        "atlas",
        "--export-form",
        "--export-format",
        "png",
        "--export-range",
        "2-3,5",
    ]);
    assert_eq!(a.export_range().unwrap(), Some(vec![(2, 3), (5, 5)]));
    let mut state = AppState::new(Document::sample()).unwrap();
    let open = state.atlas.page;
    apply_export_form(&a, &mut state).unwrap();
    assert!(state.doc.project.atlas.pages.len() >= 5);
    assert_eq!(state.atlas.page, open);
    let form = state.export_form.unwrap();
    assert_eq!(form.format, ExportFormat::Png);
    assert_eq!(form.pages, PagesMode::Range);
    assert_eq!(form.selected[..5], [false, true, true, false, true]);
    assert_eq!(form.range, "2–3, 5");

    let a = parse(&["--export-form"]);
    let mut state = AppState::new(Document::sample()).unwrap();
    apply_export_form(&a, &mut state).unwrap();
    assert_eq!(state.export_form.unwrap().format, ExportFormat::Pdf);

    let a = parse(&["--export-form", "--export-range", "4–2, 7"]);
    assert_eq!(a.export_range().unwrap(), Some(vec![(2, 4), (7, 7)]));
    for bad in ["0-1", "", "a-b", "2,x"] {
        let a = parse(&["--export-form", "--export-range", bad]);
        assert!(a.export_range().is_err(), "{bad}");
    }
    let only = ["vale-app", "--export-format", "png"];
    assert!(Args::try_parse_from(only).is_err());
}

#[test]
fn ramp_editor_flag_opens_the_editor() {
    use vale_app::cli::apply_import;
    use vale_app::ui::pad::Page;
    use vale_app::ui::{AppState, LayerRef, RasterSpec};

    let args = parse(&["--layout", "pad", "--panel", "layers", "--ramp-editor"]);
    assert!(args.ramp_editor);
    let mut state = AppState::new(Document::sample()).unwrap();
    let id = state.add_raster(RasterSpec::height("Height", 64)).unwrap();
    state.select(Some(LayerRef::Raster(id)));
    apply_import(&args, &mut state, true).unwrap();
    let draft = state.ramp_draft.as_ref().unwrap();
    assert_eq!(draft.colors.len(), 2);
    assert_eq!(draft.layer, Some(id));
    assert_eq!(state.pad.layer, Some(LayerRef::Raster(id)));
    assert_eq!(state.pad.page, Some(Page::RampEditor));
}

#[test]
fn the_brush_selects_a_height_layer_on_the_globe() {
    use vale_app::cli::apply_tool;
    use vale_app::globe::Tool;
    use vale_app::ui::{AppState, LayerRef};
    let mut doc = Document::sample();
    let project = &mut doc.project;
    // The first raster layer is visible, but no collection of the globe has
    // it.
    let other = project.add_raster("Temperature".into(), 64, "°C".into(), -40.0, 40.0);
    let layer = project.raster_layer(other).unwrap().id;
    let climate = project.add_collection("Climate").unwrap();
    assert!(project.set_in_collection(climate, layer, true));
    let world = project.world_collection();
    assert!(project.set_in_collection(world, layer, false));
    let height = project.add_raster("Height".into(), 64, "m".into(), -6000.0, 6000.0);
    let mut state = AppState::new(doc).unwrap();
    apply_tool(&parse(&["--tool", "brush"]), &mut state).unwrap();
    assert_eq!(state.selected_layer, Some(LayerRef::Raster(height)));
    assert_eq!(state.globe.tool, Tool::Brush);
}
