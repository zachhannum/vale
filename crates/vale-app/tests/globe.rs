mod common;

mod images;
mod lines;
mod masked;
mod screenshot;

use clap::Parser;
use eframe::egui::{self, Pos2, Vec2};
use eframe::egui_wgpu;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use lines::{CRATER_RADIUS, set_crater};
use lines::{
    LINE_WEIGHT, LineColumn, MEASURE_COLORS, canvas_image, even_slope, flat_land, flat_sea,
    grey_bands, hide_rivers, measure_line, measure_stops, set_coast_line, set_heights,
    set_top_line, show_as, two_bands,
};
use masked::{assert_masked, masked_square, painted};
use vale_app::cli::{Args, apply_globe, apply_globe_view};
use vale_app::document::Document;
use vale_app::globe::brush::{AreaPaint, slerp};
use vale_app::globe::math::{V3, add, angle, cross, lonlat_to_dir, normalize, scale as scale_v};
use vale_app::globe::snap::Run;
use vale_app::globe::view::GlobeView;
use vale_app::globe::{FACE_SIZE, Tool};
use vale_app::globe::{compile, edges, gpu};
use vale_app::headless;
use vale_app::pen::{PenEvent, PenPhase, PenQueue};
use vale_app::session::Session;
use vale_app::ui::gradient::{DESKTOP, GRADIENT, band_row, stop_x};
use vale_app::ui::{AppState, LayerRef, RasterSpec, Workspace, draw};
use vale_import::geojson;
use vale_store::{RasterDisplay, RasterId};
use vale_style::{Color, Stroke, StrokeKind};
use vale_terrain::{
    Bands, ChannelCut, ChannelMap, CoarseHeights, Elevation, FarSide, FlowMap, Limits, Mode, Rain,
    StopLine, TrenchMargin, TrenchSide, WindowHeights, channel_map, window_channels,
};

/// The sample world with its vector layers hidden, so that each place of the
/// globe shows the heightmap.
fn state() -> AppState {
    let mut state = AppState::new(Document::sample()).unwrap();
    state.headless = true;
    let ids: Vec<_> = state.doc.project.layers().iter().map(|l| l.id).collect();
    for id in ids {
        state.doc.set_visible(id, false);
    }
    state
}

/// A harness of a world with a height layer that the brush paints.
fn harness() -> Harness<'static, AppState> {
    harness_with_step(1.0 / 4.0)
}

/// A harness with steps of `dt` seconds. A double tap needs short steps.
fn harness_with_step(dt: f32) -> Harness<'static, AppState> {
    let mut state = state();
    add_height(&mut state);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .with_pixels_per_point(1.0)
        .with_step_dt(dt)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(2);
    h
}

/// The place on the globe under a screen position.
fn place(h: &Harness<'static, AppState>, pos: Pos2) -> V3 {
    let globe = &h.state().globe;
    globe.view.unproject(globe.rect, pos).unwrap()
}

/// The distance on screen from a place on the globe to a screen position.
fn off(h: &Harness<'static, AppState>, place: V3, pos: Pos2) -> f32 {
    let globe = &h.state().globe;
    (globe.view.project(globe.rect, place).unwrap() - pos).length()
}

fn button(h: &mut Harness<'static, AppState>, button: egui::PointerButton, pos: Pos2, down: bool) {
    h.event(egui::Event::PointerMoved(pos));
    h.event(egui::Event::PointerButton {
        pos,
        button,
        pressed: down,
        modifiers: egui::Modifiers::NONE,
    });
}

fn wheel(h: &mut Harness<'static, AppState>, unit: egui::MouseWheelUnit, delta: Vec2) {
    h.event(egui::Event::MouseWheel {
        unit,
        delta,
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    });
}

fn touch(h: &mut Harness<'static, AppState>, id: u64, phase: egui::TouchPhase, pos: Pos2) {
    touch_with_force(h, id, phase, pos, None);
}

fn touch_with_force(
    h: &mut Harness<'static, AppState>,
    id: u64,
    phase: egui::TouchPhase,
    pos: Pos2,
    force: Option<f32>,
) {
    h.event(egui::Event::Touch {
        device_id: egui::TouchDeviceId(0),
        id: egui::TouchId(id),
        phase,
        pos,
        force,
    });
}

/// The first finger is also the pointer, as in the window on iPad.
fn first_finger(h: &mut Harness<'static, AppState>, phase: egui::TouchPhase, pos: Pos2) {
    first_touch(h, phase, pos, None);
}

/// The first touch is also the pointer. A touch with a force is a pen.
fn first_touch(
    h: &mut Harness<'static, AppState>,
    phase: egui::TouchPhase,
    pos: Pos2,
    force: Option<f32>,
) {
    touch_with_force(h, 1, phase, pos, force);
    h.event(egui::Event::PointerMoved(pos));
    if phase != egui::TouchPhase::Move {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: phase == egui::TouchPhase::Start,
            modifiers: egui::Modifiers::NONE,
        });
    }
    if phase == egui::TouchPhase::End {
        h.event(egui::Event::PointerGone);
    }
}

const A: Pos2 = Pos2::new(600.0, 350.0);
const B: Pos2 = Pos2::new(680.0, 420.0);

#[test]
fn the_app_opens_on_the_globe() {
    let args = Args::try_parse_from(["vale-app"]).unwrap();
    assert_eq!(args.workspace, Workspace::Globe);
    let h = harness();
    let s = h.state();
    assert_eq!(s.workspace, Workspace::Globe);
    assert!(s.composed.is_none());
    // The globe has the full width, with no side panels.
    assert_eq!(s.globe.rect.width(), 1280.0);
    assert!(h.query_by_label("Projection").is_none());
}

#[test]
fn the_atlas_is_reachable() {
    let mut h = harness();
    h.get_by_label("Atlas").click();
    h.run_steps(3);
    let s = h.state();
    assert_eq!(s.workspace, Workspace::Atlas);
    assert!(s.atlas.place.is_some());
    assert!(h.query_by_label(vale_app::ui::panels::ADD_MENU).is_some());
    h.get_by_label("Globe").click();
    h.run_steps(2);
    assert_eq!(h.state().workspace, Workspace::Globe);

    for name in ["atlas", "map"] {
        let args = Args::try_parse_from(["vale-app", "--workspace", name]).unwrap();
        assert_eq!(args.workspace, Workspace::Atlas);
    }
}

#[test]
fn look_at_and_zoom_set_the_globe_view() {
    let args = Args::try_parse_from(["vale-app", "--look-at", "40,-30", "--zoom", "3"]).unwrap();
    let mut view = GlobeView::centered(0.0, 0.0);
    apply_globe_view(&args, &mut view).unwrap();
    assert_eq!(view.zoom, 3.0);
    let center = view.rot.inv_mul_vec([0.0, 0.0, 1.0]);
    assert!(angle(center, lonlat_to_dir(40.0, -30.0)) < 1e-9);
}

#[test]
fn a_mouse_drag_rotates_with_each_button() {
    for which in [
        egui::PointerButton::Primary,
        egui::PointerButton::Secondary,
        egui::PointerButton::Middle,
    ] {
        let mut h = harness();
        let grabbed = place(&h, A);
        button(&mut h, which, A, true);
        h.run_steps(1);
        h.event(egui::Event::PointerMoved(B));
        h.run_steps(1);
        button(&mut h, which, B, false);
        h.run_steps(1);
        assert!(off(&h, grabbed, B) < 0.05, "{which:?}");
        assert_eq!(h.state().globe.view.zoom, 1.0);
        assert!(!h.state().globe.nav.active());
    }
}

#[test]
fn a_shift_drag_twists_about_the_middle() {
    let mut h = harness();
    let center = h.state().globe.rect.center();
    let middle = place(&h, center);
    let from = center + Vec2::new(100.0, 0.0);
    let to = center + Vec2::new(0.0, 100.0);
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::SHIFT));
    button(&mut h, egui::PointerButton::Primary, from, true);
    h.run_steps(1);
    h.event(egui::Event::PointerMoved(to));
    h.run_steps(1);
    button(&mut h, egui::PointerButton::Primary, to, false);
    h.run_steps(1);
    assert!(off(&h, middle, center) < 0.05);
    // A quarter turn clockwise on screen: north was up and now points right.
    let up = h.state().globe.view.rot.inv_mul_vec([1.0, 0.0, 0.0]);
    let before = GlobeView::centered(15.0, 25.0)
        .rot
        .inv_mul_vec([0.0, 1.0, 0.0]);
    assert!(angle(up, before) < 1e-6);
}

#[test]
fn the_wheel_zooms_about_the_pointer() {
    let mut h = harness();
    let under = place(&h, A);
    h.hover_at(A);
    h.run_steps(1);
    wheel(&mut h, egui::MouseWheelUnit::Line, Vec2::new(0.0, 3.0));
    h.run_steps(30);
    assert!(h.state().globe.view.zoom > 1.1);
    assert!(off(&h, under, A) < 0.05);
}

#[test]
fn a_trackpad_scroll_rotates() {
    let mut h = harness();
    let under = place(&h, A);
    h.hover_at(A);
    h.run_steps(1);
    wheel(&mut h, egui::MouseWheelUnit::Point, B - A);
    h.run_steps(30);
    assert_eq!(h.state().globe.view.zoom, 1.0);
    assert!(off(&h, under, B) < 1.0, "{}", off(&h, under, B));
}

#[test]
fn a_trackpad_pinch_zooms_about_the_pointer() {
    let mut h = harness();
    let under = place(&h, A);
    h.hover_at(A);
    h.run_steps(1);
    h.event(egui::Event::Zoom(1.5));
    h.run_steps(2);
    assert!((h.state().globe.view.zoom - 1.5).abs() < 1e-6);
    assert!(off(&h, under, A) < 0.05);
}

#[test]
fn a_trackpad_rotate_gesture_twists_about_the_pointer() {
    let mut h = harness();
    let center = h.state().globe.rect.center();
    let under = place(&h, center);
    h.hover_at(center);
    h.run_steps(1);
    // egui counts a clockwise turn as positive.
    h.event(egui::Event::Rotate(std::f32::consts::FRAC_PI_2));
    h.run_steps(2);
    assert!(off(&h, under, center) < 0.05);
    let right = h.state().globe.view.rot.inv_mul_vec([1.0, 0.0, 0.0]);
    let up_before = GlobeView::centered(15.0, 25.0)
        .rot
        .inv_mul_vec([0.0, 1.0, 0.0]);
    assert!(angle(right, up_before) < 1e-6);
}

#[test]
fn one_finger_rotates() {
    let mut h = harness();
    let grabbed = place(&h, A);
    first_finger(&mut h, egui::TouchPhase::Start, A);
    h.run_steps(1);
    first_finger(&mut h, egui::TouchPhase::Move, B);
    h.run_steps(1);
    first_finger(&mut h, egui::TouchPhase::End, B);
    h.run_steps(2);
    assert!(off(&h, grabbed, B) < 0.05);
    assert!(!h.state().globe.nav.active());
}

#[test]
fn two_fingers_zoom_and_twist() {
    let mut h = harness();
    let center = h.state().globe.rect.center();
    let middle = place(&h, center);
    first_finger(
        &mut h,
        egui::TouchPhase::Start,
        center - Vec2::new(50.0, 0.0),
    );
    h.run_steps(1);
    touch(
        &mut h,
        2,
        egui::TouchPhase::Start,
        center + Vec2::new(50.0, 0.0),
    );
    h.run_steps(1);
    // Twice as far apart, and a quarter turn clockwise on screen.
    first_finger(
        &mut h,
        egui::TouchPhase::Move,
        center - Vec2::new(0.0, 100.0),
    );
    touch(
        &mut h,
        2,
        egui::TouchPhase::Move,
        center + Vec2::new(0.0, 100.0),
    );
    h.run_steps(1);
    assert!((h.state().globe.view.zoom - 2.0).abs() < 1e-6);
    assert!(off(&h, middle, center) < 0.05);
    let right = h.state().globe.view.rot.inv_mul_vec([1.0, 0.0, 0.0]);
    let up_before = GlobeView::centered(15.0, 25.0)
        .rot
        .inv_mul_vec([0.0, 1.0, 0.0]);
    assert!(angle(right, up_before) < 1e-6);
}

/// Two taps of one finger at `pos`. The second touch drags by `drag` before
/// it lifts.
fn double_tap_and_drag(h: &mut Harness<'static, AppState>, pos: Pos2, drag: Vec2) {
    use egui::TouchPhase::{End, Move, Start};
    first_finger(h, Start, pos);
    h.run_steps(1);
    first_finger(h, End, pos);
    h.run_steps(1);
    first_finger(h, Start, pos);
    h.run_steps(1);
    for i in 1..=4 {
        first_finger(h, Move, pos + drag * (i as f32 / 4.0));
        h.run_steps(1);
    }
    first_finger(h, End, pos + drag);
    h.run_steps(2);
}

#[test]
fn a_double_tap_zooms_in_and_a_double_tap_and_drag_up_zooms_out() {
    let mut h = harness_with_step(0.01);
    let grabbed = place(&h, A);
    double_tap_and_drag(&mut h, A, Vec2::ZERO);
    assert!((h.state().globe.view.zoom - 2.0).abs() < 1e-6);
    assert!(off(&h, grabbed, A) < 0.05);
    double_tap_and_drag(&mut h, A, Vec2::new(0.0, -100.0));
    assert!((h.state().globe.view.zoom - 1.0).abs() < 1e-6);
    // The finger of the drag does not turn the globe.
    assert!(off(&h, grabbed, A) < 0.05);
}

#[test]
fn a_double_tap_does_not_zoom_with_the_measure_tool_and_a_drag_does() {
    let mut h = harness_with_step(0.01);
    h.state_mut().globe.tool = Tool::Measure;
    double_tap_and_drag(&mut h, A, Vec2::ZERO);
    assert_eq!(h.state().globe.view.zoom, 1.0);
    h.run_steps(50);
    double_tap_and_drag(&mut h, A, Vec2::new(0.0, 100.0));
    assert!((h.state().globe.view.zoom - 2.0).abs() < 1e-6);
}

#[test]
fn a_double_tap_and_drag_zooms_the_flat_view() {
    let mut h = harness_with_step(0.01);
    h.state_mut().globe.world_view = vale_app::globe::WorldView::Flat;
    h.run_steps(2);
    let before = h.state().globe.flat.zoom;
    double_tap_and_drag(&mut h, A, Vec2::new(0.0, 100.0));
    let zoom = h.state().globe.flat.zoom;
    assert!((zoom / before - 2.0).abs() < 1e-6, "{before} {zoom}");
}

#[test]
fn a_touch_on_the_tool_bar_does_not_move_the_globe() {
    let mut h = harness();
    let before = h.state().globe.view;
    first_finger(&mut h, egui::TouchPhase::Start, Pos2::new(600.0, 10.0));
    h.run_steps(1);
    first_finger(&mut h, egui::TouchPhase::Move, Pos2::new(650.0, 300.0));
    h.run_steps(1);
    first_finger(&mut h, egui::TouchPhase::End, Pos2::new(650.0, 300.0));
    h.run_steps(1);
    assert_eq!(h.state().globe.view, before);
}

#[test]
#[ignore = "gpu"]
fn the_screenshot_draws_the_heightmap_on_the_globe() {
    let _gpu = one_gpu_test();
    let mut state = state();
    add_height(&mut state);
    show_as(&mut state, RasterDisplay::Grey);
    // A high patch in the middle of the face that looks at the eye.
    state.globe.view = GlobeView::centered(0.0, 0.0);
    let n = state.globe.map.face_size();
    for y in n / 2 - 40..n / 2 + 40 {
        for x in n / 2 - 40..n / 2 + 40 {
            state.globe.map.set(0, x, y, u16::MAX);
        }
    }
    let (img, state) = headless::ui_png(state, (1280.0, 800.0), 1.0).unwrap();
    std::fs::create_dir_all("../../target/app").unwrap();
    img.save("../../target/app/test-globe.png").unwrap();
    let rect = state.globe.rect;
    let at = |dx: f32, dy: f32| {
        let p = rect.center() + Vec2::new(dx, dy);
        img.get_pixel(p.x as u32, p.y as u32).0
    };
    let (patch, disk, outside) = (at(4.0, 4.0), at(150.0, 104.0), at(-600.0, 0.0));
    assert!(patch[0] > 240, "{patch:?}");
    assert!(disk[0] > 40 && disk[0] < 140, "{disk:?}");
    assert_eq!(disk[0], disk[1]);
    assert_ne!(outside, disk);
    assert!(state.composed.is_none());
}

#[test]
#[ignore = "gpu"]
fn the_globe_draws_vector_layers_with_great_circle_edges_up_to_its_edge() {
    let _gpu = one_gpu_test();
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.globe.view = GlobeView::centered(0.0, 0.0);
    // A polygon that goes around the edge of the globe at longitude 90, a
    // line with one long edge, and a point on each side of the globe.
    let ids: Vec<_> = [
        r#"{"type":"Polygon","coordinates":[[[60,-30],[120,-30],[120,30],[60,30],[60,-30]]]}"#,
        r#"{"type":"LineString","coordinates":[[-50,40],[50,40]]}"#,
        r#"{"type":"MultiPoint","coordinates":[[-40,-20],[170,-20]]}"#,
    ]
    .into_iter()
    .map(|text| {
        state
            .doc
            .add_imported(geojson::read_str("shapes", text).unwrap())[0]
    })
    .collect();
    let (red, green, blue) = (
        Color::rgb(255, 0, 0),
        Color::rgb(0, 255, 0),
        Color::rgb(0, 0, 255),
    );
    for (id, fill, stroke) in [
        (ids[0], Some(red), None),
        (ids[1], None, Some(green)),
        (ids[2], Some(blue), None),
    ] {
        let style = &mut state.doc.entry_mut(id).unwrap().style;
        style.set_fill(fill);
        style.set_stroke(stroke.map(|color| Stroke::solid(color, 4.0)));
        style.set_point_radius(5.0);
    }
    let hidden = state.doc.add_imported(
        geojson::read_str(
            "hidden",
            r#"{"type":"Polygon","coordinates":[[[-20,-70],[20,-70],[20,-50],[-20,-50],[-20,-70]]]}"#,
        )
        .unwrap(),
    )[0];
    state
        .doc
        .entry_mut(hidden)
        .unwrap()
        .style
        .set_fill(Some(red));
    state.doc.set_visible(hidden, false);

    let (img, state) = headless::ui_png(state, (1280.0, 800.0), 1.0).unwrap();
    img.save("../../target/app/test-globe-vectors.png").unwrap();
    let (rect, view) = (state.globe.rect, state.globe.view);
    let pixel = |p: Pos2| {
        let [r, g, b, _] = img.get_pixel(p.x as u32, p.y as u32).0;
        [r, g, b]
    };
    let at = |lon: f64, lat: f64| pixel(view.project(rect, lonlat_to_dir(lon, lat)).unwrap());
    let radius = view.radius(rect) as f32;
    let edge = |dx: f32, dy: f32| pixel(rect.center() + Vec2::new(dx, dy));

    // The fill goes to the edge of the globe and stops there.
    assert_eq!(at(75.0, 0.0), [255, 0, 0]);
    assert_eq!(edge(radius - 3.0, 0.0), [255, 0, 0]);
    let outside = edge(radius + 3.0, 0.0);
    assert!(outside[0] < 60, "{outside:?}");
    assert_ne!(at(50.0, 0.0), [255, 0, 0]);
    // The side of the polygon at latitude 30 is a great circle, so it is
    // north of that latitude in the middle.
    assert_eq!(at(75.0, 30.5), [255, 0, 0]);

    // The line is a great circle and not a line of latitude.
    let middle = slerp(lonlat_to_dir(-50.0, 40.0), lonlat_to_dir(50.0, 40.0), 0.5);
    assert_eq!(pixel(view.project(rect, middle).unwrap()), [0, 255, 0]);
    assert_ne!(at(0.0, 40.0), [0, 255, 0]);

    assert_eq!(at(-40.0, -20.0), [0, 0, 255]);
    // The hidden layer is not there.
    assert_ne!(at(0.0, -60.0), [255, 0, 0]);
}

#[test]
#[ignore = "gpu"]
fn a_hatched_square_marker_on_the_globe_has_lines_and_gaps() {
    use vale_style::expr::Property;
    use vale_style::{Hatch, MarkerShape, Rule, Style, Symbolizer};
    let _gpu = one_gpu_test();
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.globe.view = GlobeView::centered(0.0, 0.0);
    let red = Color::rgb(255, 0, 0);
    let hatch = Hatch {
        cross: false,
        angle: 45.0,
        spacing: 5.0,
        line_width: 1.0,
    };
    // One layer for each shape, and the square in the middle has a hatch.
    for (i, shape) in MarkerShape::ALL.into_iter().enumerate() {
        let lon = -40.0 + 20.0 * i as f64;
        let text = format!(r#"{{"type":"Point","coordinates":[{lon},0]}}"#);
        let id = state
            .doc
            .add_imported(geojson::read_str(shape.id(), &text).unwrap())[0];
        let hatch = (shape == MarkerShape::Square).then_some(hatch);
        state.doc.entry_mut(id).unwrap().style.style = Style {
            mask: None,
            rules: vec![Rule::new(
                shape.label(),
                vec![Symbolizer::Marker {
                    radius: Property::constant(20.0),
                    shape,
                    fill: Some(Property::constant(red)),
                    hatch,
                    stroke: None,
                }],
            )],
        };
    }
    let (img, state) = headless::ui_png(state, (1280.0, 800.0), 1.0).unwrap();
    std::fs::create_dir_all("../../target/app").unwrap();
    img.save("../../target/app/test-globe-markers.png").unwrap();
    let (rect, view) = (state.globe.rect, state.globe.view);
    let center = view.project(rect, lonlat_to_dir(-20.0, 0.0)).unwrap();
    let (mut line, mut gap) = (0, 0);
    for dy in -17..=17 {
        for dx in -17..=17 {
            let p = center + Vec2::new(dx as f32, dy as f32);
            let [r, g, b, _] = img.get_pixel(p.x as u32, p.y as u32).0;
            if r > 220 && g < 40 && b < 40 {
                line += 1;
            } else if r < 200 || g > 100 {
                gap += 1;
            }
        }
    }
    assert!(line > 100 && gap > 300, "{line} {gap}");
    // The solid diamond next to it is red in the middle.
    let diamond = view.project(rect, lonlat_to_dir(0.0, 0.0)).unwrap();
    let [r, g, b, _] = img.get_pixel(diamond.x as u32, diamond.y as u32).0;
    assert_eq!([r, g, b], [255, 0, 0]);
}

#[test]
#[ignore = "gpu"]
fn a_translucent_line_has_one_alpha_at_a_corner_and_a_crossing() {
    let _gpu = one_gpu_test();
    for pixels_per_point in [1.0, 2.0] {
        check_translucent_line(pixels_per_point);
    }
}

fn check_translucent_line(pixels_per_point: f32) {
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.globe.view = GlobeView::centered(10.0, 0.0);
    // An even red ground under the lines.
    let ground = state.doc.add_imported(
        geojson::read_str(
            "ground",
            r#"{"type":"Polygon","coordinates":[[[-40,-40],[60,-40],[60,40],[-40,40],[-40,-40]]]}"#,
        )
        .unwrap(),
    )[0];
    let style = &mut state.doc.entry_mut(ground).unwrap().style;
    style.set_fill(Some(Color::rgb(255, 0, 0)));
    style.set_stroke(None);
    // A line with a right angle at (0, 0), and a line that crosses itself.
    let lines = state.doc.add_imported(
        geojson::read_str(
            "lines",
            r#"{"type":"MultiLineString","coordinates":[[[-30,0],[0,0],[0,30]],[[30,-30],[50,-10],[50,-30],[30,-10]]]}"#,
        )
        .unwrap(),
    )[0];
    let style = &mut state.doc.entry_mut(lines).unwrap().style;
    style.set_fill(None);
    style.set_stroke(Some(Stroke::solid(Color::rgba(0, 0, 255, 128), 8.0)));

    let size = (1280.0, 800.0);
    let (img, state) = headless::ui_png(state, size, pixels_per_point.into()).unwrap();
    std::fs::create_dir_all("../../target/app").unwrap();
    img.save(format!(
        "../../target/app/test-globe-translucent-line-{pixels_per_point}x.png"
    ))
    .unwrap();
    let (rect, view) = (state.globe.rect, state.globe.view);
    let pixel = |p: Pos2| img.get_pixel(p.x as u32, p.y as u32).0;
    let at = |dir: V3| view.project(rect, dir).unwrap() * pixels_per_point;
    let middle = pixel(at(lonlat_to_dir(-15.0, 0.0)));
    // The line mixes with the ground.
    assert!(middle[0] > 80 && middle[0] < 180, "{middle:?}");
    assert!(middle[2] > 80 && middle[2] < 180, "{middle:?}");
    let even = |center: Pos2, what: &str| {
        for dy in -2..=2 {
            for dx in -2..=2 {
                let p = pixel(center + Vec2::new(dx as f32, dy as f32));
                for c in 0..3 {
                    let d = (i32::from(p[c]) - i32::from(middle[c])).abs();
                    assert!(d <= 2, "{what} {dx} {dy}: {p:?} and {middle:?}");
                }
            }
        }
    };
    even(at(lonlat_to_dir(0.0, 0.0)), "corner");
    let (a, b) = (lonlat_to_dir(30.0, -30.0), lonlat_to_dir(50.0, -10.0));
    let (c, d) = (lonlat_to_dir(50.0, -30.0), lonlat_to_dir(30.0, -10.0));
    let crossing = normalize(cross(cross(a, b), cross(c, d)));
    let crossing = if crossing[0] < 0.0 {
        scale_v(crossing, -1.0)
    } else {
        crossing
    };
    even(at(crossing), "crossing");
    assert_eq!(pixel(at(slerp(a, b, 0.2))), middle);
}

/// The face size of the brush tests.
const BRUSH_FACE_SIZE: usize = 256;

/// One test at a time makes a wgpu device. Software adapters fail when two
/// threads make devices at the same time.
fn one_gpu_test() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A harness with the wgpu renderer and a height layer that the brush
/// paints. Each step renders, so each step runs the GPU work of the globe.
fn gpu_harness() -> Harness<'static, AppState> {
    gpu_harness_on(render_state())
}

fn render_state() -> egui_wgpu::RenderState {
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    egui_kittest::wgpu::create_render_state(setup, egui_wgpu::RendererOptions::PREDICTABLE)
}

/// A harness as `gpu_harness` on this render state.
fn gpu_harness_on(render_state: egui_wgpu::RenderState) -> Harness<'static, AppState> {
    gpu_harness_at(render_state, 1.0)
}

/// A harness as `gpu_harness` with `pixels_per_point`.
fn gpu_harness_at(
    render_state: egui_wgpu::RenderState,
    pixels_per_point: f64,
) -> Harness<'static, AppState> {
    gpu_harness_of(render_state, pixels_per_point, BRUSH_FACE_SIZE)
}

/// A harness as `gpu_harness` with a height layer of `face_size` texels.
fn gpu_harness_of(
    render_state: egui_wgpu::RenderState,
    pixels_per_point: f64,
    face_size: usize,
) -> Harness<'static, AppState> {
    let mut state = state();
    state.globe.set_face_size(face_size);
    add_height(&mut state);
    let size = (640.0, 480.0);
    let mut h = headless::ui_harness_on(state, size, pixels_per_point, render_state);
    h.set_render_every_step(true);
    h.run_steps(3);
    h
}

/// Runs frames until the stroke is in the CPU heightmap. A held stroke is
/// applied.
fn settle(h: &mut Harness<'static, AppState>) {
    for _ in 0..400 {
        h.step();
        let globe = &mut h.state_mut().globe;
        if globe.holding().is_some() {
            globe.apply_held();
        }
        if !h.state().globe.busy() {
            return;
        }
    }
    panic!("the stroke did not end");
}

/// Runs frames until the canvas stops moving. The width of the brush panel
/// follows the controls of the mode, and the canvas follows the panel.
fn settle_canvas(h: &mut Harness<'static, AppState>) {
    let mut still = 0;
    for _ in 0..20 {
        let rect = h.state().globe.rect;
        h.step();
        still = if h.state().globe.rect == rect {
            still + 1
        } else {
            0
        };
        if still == 2 {
            return;
        }
    }
    panic!("the canvas did not stop");
}

/// Chooses a brush mode as the UI does. The next frame brings back the
/// settings that the mode keeps, so the settings of a test go after it.
fn choose_mode(h: &mut Harness<'static, AppState>, mode: vale_terrain::Mode) {
    h.state_mut().globe.brush.mode = mode;
    h.step();
}

/// A drag of the primary mouse button across the middle of the globe. Returns
/// the middle.
fn mouse_stroke(h: &mut Harness<'static, AppState>) -> Pos2 {
    let c = h.state().globe.rect.center();
    let (from, to) = (c - Vec2::new(40.0, 0.0), c + Vec2::new(40.0, 0.0));
    button(h, egui::PointerButton::Primary, from, true);
    h.step();
    for i in 1..=8 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 8.0)));
        h.step();
    }
    button(h, egui::PointerButton::Primary, to, false);
    h.step();
    c
}

#[test]
fn face_size_sets_the_heightmap_of_the_globe() {
    let args = Args::try_parse_from(["vale-app", "--face-size", "512", "--stroke-test"]).unwrap();
    assert!(args.stroke_test);
    let mut state = state();
    apply_globe(&args, &mut state.globe, FACE_SIZE).unwrap();
    assert_eq!(state.globe.map.face_size(), 512);
    assert_eq!(state.globe.stats.face_size, 512);

    let args = Args::try_parse_from(["vale-app"]).unwrap();
    apply_globe(&args, &mut state.globe, FACE_SIZE).unwrap();
    assert_eq!(state.globe.map.face_size(), FACE_SIZE);

    let args = Args::try_parse_from(["vale-app", "--face-size", "0"]).unwrap();
    assert!(apply_globe(&args, &mut state.globe, FACE_SIZE).is_err());
}

/// Worker threads compile the pipelines of the globe, so the frames on the
/// test thread create none, and the first frames draw the globe.
#[test]
#[ignore = "gpu"]
fn the_first_frame_of_the_globe_creates_no_pipeline_on_its_thread() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    let image = canvas_image(&mut h);
    assert_eq!(compile::pipelines_on_this_thread(), 0);
    let (w, hh) = image.dimensions();
    assert_ne!(image.get_pixel(w / 2, hh / 2), image.get_pixel(2, 2));
}

/// A frame where the globe does not change copies the kept picture of the
/// globe, and draws none of its passes.
#[test]
#[ignore = "gpu"]
fn a_frame_where_the_globe_does_not_change_copies_the_globe_picture() {
    let _gpu = one_gpu_test();
    let render_state = render_state();
    let mut h = gpu_harness_on(render_state.clone());
    settle(&mut h);
    let image = canvas_image(&mut h);
    let before = gpu::kept_stats(&render_state);
    assert!(before.full > 0, "{before:?}");
    // The pointer moves over the canvas, and only the UI changes.
    let c = h.state().globe.rect.center();
    h.event(egui::Event::PointerMoved(c + Vec2::new(5.0, 5.0)));
    h.run_steps(3);
    let after = gpu::kept_stats(&render_state);
    assert_eq!((after.full, after.partial), (before.full, before.partial));
    assert!(after.skipped >= before.skipped + 3, "{before:?} {after:?}");
    assert!(canvas_image(&mut h) == image);
}

/// Paints a stroke across the middle of the globe while the view is still.
/// Each frame of the stroke draws again only a rectangle around the change,
/// and the kept picture is then equal to a full draw.
fn assert_stroke_draws_its_rectangle(
    h: &mut Harness<'static, AppState>,
    render_state: &egui_wgpu::RenderState,
) {
    h.get_by_label("Brush").click();
    h.run_steps(2);
    settle(h);
    let start = gpu::kept_stats(render_state);
    let canvas = h.state().globe.rect;
    let c = canvas.center();
    let (from, to) = (c - Vec2::new(40.0, 0.0), c + Vec2::new(40.0, 0.0));
    button(h, egui::PointerButton::Primary, from, true);
    h.step();
    let mut rects = Vec::new();
    for i in 1..=8 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 8.0)));
        h.step();
        let stats = gpu::kept_stats(render_state);
        rects.extend(stats.last_rect);
    }
    let stroke = gpu::kept_stats(render_state);
    assert_eq!(stroke.full, start.full, "{start:?} {stroke:?}");
    assert!(stroke.partial > start.partial, "{start:?} {stroke:?}");
    let area = |r: &[u32; 4]| (r[2] - r[0]) * (r[3] - r[1]);
    let whole = (canvas.width() * canvas.height()) as u32;
    assert!(rects.iter().all(|r| area(r) < whole / 4), "{rects:?}");
    button(h, egui::PointerButton::Primary, to, false);
    h.step();
    settle(h);
    let kept = canvas_image(h);
    gpu::drop_kept(render_state);
    let full = canvas_image(h);
    let differ = (kept.pixels().zip(full.pixels()))
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(differ, 0, "{differ} pixels differ from a full draw");
    let painted = gpu::kept_stats(render_state);
    assert!(painted.full > stroke.full, "{painted:?}");
}

#[test]
#[ignore = "gpu"]
fn a_stroke_draws_again_only_its_rectangle_and_the_kept_picture_equals_a_full_draw() {
    let _gpu = one_gpu_test();
    let render_state = render_state();
    let mut h = gpu_harness_on(render_state.clone());
    assert_stroke_draws_its_rectangle(&mut h, &render_state);
}

#[test]
#[ignore = "gpu"]
fn a_stroke_across_a_stop_line_with_hillshade_and_smoothing_keeps_a_picture_equal_to_a_full_draw() {
    let _gpu = one_gpu_test();
    let render_state = render_state();
    let mut h = gpu_harness_on(render_state.clone());
    h.state_mut().globe.view = GlobeView::centered(0.0, 0.0);
    // The coast runs across the middle of the stroke.
    let globe = &mut h.state_mut().globe;
    set_heights(&mut globe.map, |d| 400.0 * d[2] - 20.0);
    set_coast_line(&mut h, true);
    let id = brush_layer(&h);
    assert!(h.state_mut().set_raster_hillshade(id, true));
    set_smoothing(&mut h, id, true, 4.0);
    h.run_steps(3);
    assert_stroke_draws_its_rectangle(&mut h, &render_state);
}

#[test]
#[ignore = "gpu"]
fn painting_changes_the_globe() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    h.get_by_label("Brush").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.tool, Tool::Brush);
    let view = h.state().globe.view;
    let before = canvas_image(&mut h);
    mouse_stroke(&mut h);
    settle(&mut h);
    let after = canvas_image(&mut h);
    // The drag paints and does not rotate.
    assert_eq!(h.state().globe.view, view);
    let (w, hh) = before.dimensions();
    let under = (w / 2 + 7, hh / 2 + 5);
    let far = (w / 2 + 7, hh / 2 + 120);
    let red = |img: &image::RgbaImage, (x, y): (u32, u32)| img.get_pixel(x, y).0[0];
    assert!(
        red(&after, under) > red(&before, under) + 4,
        "{} and {}",
        red(&after, under),
        red(&before, under)
    );
    assert_eq!(
        after.get_pixel(far.0, far.1),
        before.get_pixel(far.0, far.1)
    );
}

#[test]
#[ignore = "gpu"]
fn the_debug_panel_shows_the_stroke_delay() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    assert!(h.query_by_label_contains("Stroke delay").is_none());
    h.get_by_label("Debug").click();
    h.get_by_label("Brush").click();
    h.run_steps(2);
    assert!(h.query_by_label("Stroke delay: no stroke").is_some());
    assert!(h.state().globe.rect.width() < 640.0);
    mouse_stroke(&mut h);
    settle(&mut h);
    for _ in 0..400 {
        if h.state().globe.stats.last().unwrap().delay_ms.count > 0 {
            break;
        }
        h.step();
    }
    h.run_steps(2);
    let label = h.get_by_label_contains("Stroke delay: last");
    let text = label.accesskit_node().value().unwrap();
    // "Stroke delay: last 1.23 ms, mean ..."
    let number = text
        .strip_prefix("Stroke delay: last ")
        .and_then(|rest| rest.split_once(" ms"))
        .map(|(number, _)| number.parse::<f64>());
    assert!(matches!(number, Some(Ok(ms)) if ms > 0.0), "{text}");
    assert!(h.query_by_label_contains("GPU: ").is_some());
    assert!(h.query_by_label_contains("Frame interval").is_some());
    assert!(h.query_by_label_contains("is not included").is_some());
}

#[test]
#[ignore = "gpu"]
fn a_stroke_reaches_the_cpu_heightmap_and_undo_puts_it_back() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    h.state_mut().globe.tool = Tool::Brush;
    let before = canvas_image(&mut h);
    let base = h.state().globe.map.base();
    let c = mouse_stroke(&mut h);
    let under = place(&h, c);
    // The stroke is on the GPU only, until its texels come back.
    settle(&mut h);
    let globe = &h.state().globe;
    assert!(globe.map.sample(under) > base);
    assert!(globe.map.allocated_tiles() > 0);
    assert!(globe.can_undo());
    let painted = canvas_image(&mut h);
    assert_ne!(painted.as_raw(), before.as_raw());

    assert!(h.state_mut().globe.undo());
    assert_eq!(h.state().globe.map.sample(under), base);
    assert_eq!(h.state().globe.map.allocated_tiles(), 0);
    let after = canvas_image(&mut h);
    assert!(
        after.as_raw() == before.as_raw(),
        "the render is not as before"
    );
}

#[test]
#[ignore = "gpu"]
fn navigate_is_unchanged_with_the_brush_tool_off() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    assert_eq!(h.state().globe.tool, Tool::Pan);
    let c = h.state().globe.rect.center();
    let (from, to) = (c - Vec2::new(40.0, 0.0), c + Vec2::new(40.0, 20.0));
    let grabbed = place(&h, from);
    button(&mut h, egui::PointerButton::Primary, from, true);
    h.step();
    h.event(egui::Event::PointerMoved(to));
    h.step();
    button(&mut h, egui::PointerButton::Primary, to, false);
    h.run_steps(3);
    assert!(off(&h, grabbed, to) < 0.05);
    // A pen also rotates.
    let grabbed = place(&h, from);
    first_touch(&mut h, egui::TouchPhase::Start, from, Some(0.5));
    h.step();
    first_touch(&mut h, egui::TouchPhase::Move, to, Some(0.5));
    h.step();
    first_touch(&mut h, egui::TouchPhase::End, to, Some(0.5));
    h.run_steps(3);
    assert!(off(&h, grabbed, to) < 0.05);

    let globe = &h.state().globe;
    assert!(!globe.busy());
    assert!(globe.stats.last().is_none());
    assert_eq!(globe.map.allocated_tiles(), 0);
    assert!(!globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn in_the_brush_tool_a_pen_paints_and_the_other_input_moves_the_globe() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(1);
    let c = h.state().globe.rect.center();
    let (from, to) = (c - Vec2::new(40.0, 0.0), c + Vec2::new(40.0, 20.0));

    // The secondary button and a finger rotate, and they do not paint.
    let grabbed = place(&h, from);
    button(&mut h, egui::PointerButton::Secondary, from, true);
    h.step();
    h.event(egui::Event::PointerMoved(to));
    h.step();
    button(&mut h, egui::PointerButton::Secondary, to, false);
    h.run_steps(2);
    assert!(off(&h, grabbed, to) < 0.05);
    let grabbed = place(&h, from);
    first_finger(&mut h, egui::TouchPhase::Start, from);
    h.step();
    first_finger(&mut h, egui::TouchPhase::Move, to);
    h.step();
    first_finger(&mut h, egui::TouchPhase::End, to);
    h.run_steps(2);
    assert!(off(&h, grabbed, to) < 0.05);
    assert!(h.state().globe.stats.last().is_none());

    // A pen paints, and it does not rotate.
    let view = h.state().globe.view;
    let base = h.state().globe.map.base();
    let under = place(&h, c);
    first_touch(&mut h, egui::TouchPhase::Start, from, Some(0.5));
    h.step();
    first_touch(&mut h, egui::TouchPhase::Move, c, Some(0.5));
    h.step();
    first_touch(&mut h, egui::TouchPhase::Move, to, Some(0.5));
    h.step();
    first_touch(&mut h, egui::TouchPhase::End, to, Some(0.5));
    settle(&mut h);
    assert_eq!(h.state().globe.view, view);
    assert!(h.state().globe.map.sample(under) > base);
    assert_eq!(h.state().globe.stats.last().unwrap().id, 1);
}

#[test]
#[ignore = "gpu"]
fn the_zoom_test_zooms_in_and_out_and_gives_the_frame_time() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    h.get_by_label("Debug").click();
    h.run_steps(2);
    let zoom = h.state().globe.view.zoom;
    h.state_mut().globe.start_zoom_test(0.5);
    let mut deepest = zoom;
    for _ in 0..10_000 {
        if !h.state().globe.zoom_testing() {
            break;
        }
        h.run_steps(1);
        deepest = deepest.max(h.state().globe.view.zoom);
    }
    let globe = &h.state().globe;
    assert!(!globe.zoom_testing());
    assert!(deepest > zoom * 10.0, "{deepest}");
    assert_eq!(globe.view.zoom, zoom);
    let report = globe.zoom_report.as_deref().unwrap();
    assert!(report.contains(" frames, mean "), "{report}");
    h.run_steps(2);
    assert!(h.query_by_label("Zoom test").is_some());
}

#[test]
#[ignore = "gpu"]
fn the_stroke_test_runs_and_gives_the_stroke_delay() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    h.get_by_label("Debug").click();
    h.run_steps(2);
    let brush = h.state().globe.brush;
    let kind = vale_app::globe::stroke_test::Kind::Brush(0.25);
    h.state_mut().globe.start_stroke_test(kind);
    assert!(h.state().globe.busy());
    settle(&mut h);
    h.run_steps(2);
    let globe = &h.state().globe;
    let report = globe.test_report.as_deref().unwrap();
    assert!(report.contains("raise, 160 pt"), "{report}");
    assert!(report.contains("smooth, 160 pt"), "{report}");
    assert!(report.contains("Stroke 3: raise, 4 pt"), "{report}");
    assert!(report.contains("Stroke 4: smooth, 4 pt"), "{report}");
    assert_eq!(report.matches("Stroke delay: last ").count(), 4, "{report}");
    assert_eq!(report.matches("Passes in a frame").count(), 4, "{report}");
    assert_eq!(globe.stats.backlog, 0);
    assert!(globe.stats.last().unwrap().delay_ms.count >= 1);
    assert_eq!(globe.brush, brush);
    // The stroke is in the CPU heightmap, on both sides of a face edge.
    let base = globe.map.base();
    assert!(globe.map.sample(lonlat_to_dir(30.0, 21.0)) > base);
    assert!(globe.map.sample(lonlat_to_dir(60.0, 21.0)) > base);
    assert!(h.query_by_label("Stroke test").is_some());
    std::fs::create_dir_all("../../target/app").unwrap();
    let frame = h.render().unwrap();
    frame.save("../../target/app/test-brush-debug.png").unwrap();
}

#[test]
#[ignore = "gpu"]
fn the_ridge_test_applies_one_ridge_and_gives_its_time() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    h.get_by_label("Debug").click();
    h.run_steps(2);
    let brush = h.state().globe.brush;
    let before = h.state().globe.map.sample(lonlat_to_dir(45.0, 20.0));
    assert!(h.query_by_label("Run ridge test").is_some());
    h.state_mut().select_height();
    let kind = vale_app::globe::stroke_test::Kind::Ridge;
    h.state_mut().globe.start_stroke_test(kind);
    assert!(h.state().globe.busy());
    settle(&mut h);
    h.run_steps(2);
    let globe = &h.state().globe;
    let report = globe.test_report.as_deref().unwrap();
    assert!(report.contains("Stroke 1 (OceanRidge): "), "{report}");
    assert!(report.contains(" s from pen up to done"), "{report}");
    assert_eq!(globe.brush, brush);
    assert_eq!(globe.holding(), None);
    // The ridge is applied to the CPU heightmap.
    assert_ne!(globe.map.sample(lonlat_to_dir(45.0, 20.0)), before);
}

#[test]
#[ignore = "gpu"]
fn a_fast_stroke_of_a_small_brush_does_not_fall_behind() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.state_mut().globe.brush.size_points = 4.0;
    h.run_steps(1);
    let base = h.state().globe.map.base();
    let c = h.state().globe.rect.center();
    let (from, to) = (c - Vec2::new(110.0, 0.0), c + Vec2::new(110.0, 0.0));
    let under = place(&h, c);
    button(&mut h, egui::PointerButton::Primary, from, true);
    h.step();
    h.event(egui::Event::PointerMoved(to));
    h.step();
    // One frame took all stamps of the move.
    assert_eq!(h.state().globe.stats.backlog, 0);
    button(&mut h, egui::PointerButton::Primary, to, false);
    settle(&mut h);
    h.run_steps(2);

    let globe = &h.state().globe;
    let stroke = globe.stats.last().unwrap();
    // The move gives half of the stamps, and the release gives the other half.
    assert!(stroke.stamps.worst >= 150.0, "{}", stroke.stamps_line());
    assert!(stroke.stamps.count <= 3, "{}", stroke.stamps_line());
    // 32 stamps go in one pass on each face that they touch.
    let passes = stroke.passes.worst;
    assert!(
        passes >= stroke.stamps.worst / 32.0,
        "{}",
        stroke.passes_line()
    );
    assert!(
        passes <= stroke.stamps.worst / 8.0,
        "{}",
        stroke.passes_line()
    );
    assert_eq!(globe.stats.backlog, 0);
    assert!(globe.map.sample(under) > base);
    assert!(globe.map.sample(place(&h, c + Vec2::new(100.0, 0.0))) > base);
    assert_eq!(globe.map.sample(place(&h, c + Vec2::new(0.0, 40.0))), base);
}

/// A pen stroke across the middle of the globe, with half of the full force.
fn pen_stroke(h: &mut Harness<'static, AppState>) {
    let c = h.state().globe.rect.center();
    let (from, to) = (c - Vec2::new(40.0, 0.0), c + Vec2::new(40.0, 0.0));
    first_touch(h, egui::TouchPhase::Start, from, Some(0.5));
    h.step();
    for i in 1..=8 {
        let pos = from.lerp(to, i as f32 / 8.0);
        first_touch(h, egui::TouchPhase::Move, pos, Some(0.5));
        h.step();
    }
    first_touch(h, egui::TouchPhase::End, to, Some(0.5));
    h.step();
}

#[test]
#[ignore = "gpu"]
fn the_four_modes_work_with_a_mouse_and_with_a_pen() {
    let _gpu = one_gpu_test();
    for pen in [false, true] {
        let mut h = gpu_harness();
        h.state_mut().globe.tool = Tool::Brush;
        h.run_steps(1);
        let base = h.state().globe.map.base();
        let under = place(&h, h.state().globe.rect.center());
        let level = Elevation::default().level(3000.0);
        h.state_mut().globe.brush.flatten_level = Some(level);
        let mut stroke = |mode: Mode| {
            h.state_mut().globe.brush.mode = mode;
            match pen {
                true => pen_stroke(&mut h),
                false => drop(mouse_stroke(&mut h)),
            }
            settle(&mut h);
            h.state().globe.map.sample(under)
        };
        let raised = stroke(Mode::Raise);
        assert!(raised > base, "pen {pen}: {raised}");
        // The ground next to the stroke is lower, so the middle goes down.
        let smooth = stroke(Mode::Smooth);
        assert!(smooth < raised && smooth > base, "pen {pen}: {smooth}");
        let lowered = stroke(Mode::Lower);
        assert!(lowered < smooth, "pen {pen}: {lowered}");
        let flat = stroke(Mode::Flatten);
        assert!(flat > lowered && flat <= level, "pen {pen}: {flat}");
        assert_eq!(h.state().globe.stats.last().unwrap().id, 4);
    }
}

#[test]
#[ignore = "gpu"]
fn a_press_on_the_globe_picks_the_flatten_level() {
    use vale_terrain::Mode;
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(1);
    let base = h.state().globe.map.base();
    let c = mouse_stroke(&mut h);
    settle(&mut h);

    // A mouse press picks the level, and it does not paint.
    h.state_mut().globe.brush.mode = Mode::Flatten;
    h.state_mut().globe.pick_level = true;
    settle_canvas(&mut h);
    let under = place(&h, c);
    let raised = h.state().globe.map.sample(under);
    assert!(raised > base);
    button(&mut h, egui::PointerButton::Primary, c, true);
    h.step();
    button(&mut h, egui::PointerButton::Primary, c, false);
    h.run_steps(2);
    let globe = &h.state().globe;
    assert_eq!(globe.brush.flatten_level, Some(raised));
    assert!(!globe.pick_level && !globe.busy());
    assert_eq!(globe.stats.last().unwrap().id, 1);
    assert_eq!(globe.map.sample(under), raised);

    // A pen picks the level of the ground beside the stroke.
    let beside = c + Vec2::new(0.0, 90.0);
    h.state_mut().globe.pick_level = true;
    first_touch(&mut h, egui::TouchPhase::Start, beside, Some(0.3));
    h.step();
    first_touch(&mut h, egui::TouchPhase::End, beside, Some(0.3));
    h.run_steps(2);
    let globe = &h.state().globe;
    assert_eq!(globe.brush.flatten_level, Some(base));
    assert!(!globe.pick_level);
    assert_eq!(globe.stats.last().unwrap().id, 1);

    // The next stroke moves the ground to that level.
    mouse_stroke(&mut h);
    settle(&mut h);
    let flat = h.state().globe.map.sample(under);
    assert!(flat < raised && flat >= base, "{flat}");
    assert_eq!(h.state().globe.stats.last().unwrap().id, 2);
    std::fs::create_dir_all("../../target/app").unwrap();
    let frame = h.render().unwrap();
    frame.save("../../target/app/test-brush-panel.png").unwrap();
}

#[test]
fn the_brush_panel_has_the_rate_of_flatten_and_the_opacity_and_value_of_paint() {
    // Other panels also have a Rate or an Opacity, so the test counts them.
    let count = |h: &Harness<'static, AppState>, label: &str| h.query_all_by_label(label).count();
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    let label = |h: &Harness<'static, AppState>| {
        let names = ["Rate", "Opacity", "Strength", "Value"];
        names.map(|name| count(h, name))
    };
    let [rate, opacity, strength, value] = label(&h);
    assert!(strength > 0);
    h.get_by_label("Flatten").click();
    h.run_steps(2);
    let [flat_rate, flat_opacity, flat_strength, flat_value] = label(&h);
    assert!(flat_rate > rate && flat_strength < strength);
    assert_eq!((flat_opacity, flat_value), (opacity, value));
    assert!(h.query_by_label("Flatten level").is_some());

    h.get_by_label("Paint").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, vale_terrain::Mode::Paint);
    // The Opacity slider and the Value slider take the place of the Rate
    // slider, and the paint mode has no level at the stroke start.
    let [paint_rate, paint_opacity, paint_strength, paint_value] = label(&h);
    assert_eq!(paint_rate, rate);
    assert_eq!(paint_opacity, flat_opacity + flat_rate - rate);
    assert_eq!(paint_strength, flat_strength);
    assert!(paint_value > value);
    assert!(h.query_by_label("Flatten level").is_none());
    assert!(h.query_by_label("Pick from globe").is_none());
    assert!(h.query_by_label("Level at stroke start").is_none());
}

#[test]
fn the_brush_panel_locks_the_ground_size_of_the_brush() {
    let mut h = harness();
    assert!(h.query_by_label("Lock size").is_none());
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    for label in ["Raise", "Lower", "Smooth", "Flatten", "Radius", "Hardness"] {
        assert!(h.query_all_by_label(label).next().is_some(), "{label}");
    }
    assert!(h.query_by_label("Pick from globe").is_none());
    h.get_by_label("Flatten").click();
    h.run_steps(2);
    assert!(h.query_by_label("Pick from globe").is_some());

    // Without the lock, the brush covers half of the ground at twice the zoom.
    let world_km = h.state().doc.project.world.radius_km;
    let km = |h: &Harness<'static, AppState>| {
        let globe = &h.state().globe;
        globe.brush.radius_km(globe.radius(), world_km)
    };
    let before = km(&h);
    assert!((before - 36.0 / h.state().globe.radius() * world_km).abs() < 1e-6);
    h.state_mut().globe.view.zoom = 2.0;
    h.run_steps(1);
    assert!((km(&h) - before / 2.0).abs() < 1e-6);

    h.get_by_label("Lock size").click();
    h.run_steps(2);
    assert!(h.state().globe.brush.lock.is_some());
    let locked = km(&h);
    assert!((locked - before / 2.0).abs() < 1e-6);
    for zoom in [0.5, 1.0, 8.0, 40.0] {
        h.state_mut().globe.view.zoom = zoom;
        h.run_steps(1);
        assert!((km(&h) - locked).abs() < 1e-6, "zoom {zoom}");
    }
}

/// A GPU harness with no graticule, and the color at the middle of the globe.
fn preview_harness() -> Harness<'static, AppState> {
    let mut h = gpu_harness();
    let globe = &mut h.state_mut().globe;
    globe.preview.graticule = false;
    globe.preview.panel = true;
    globe.view = GlobeView::centered(0.0, 0.0);
    h.step();
    h
}

/// Sets the whole world to one elevation and returns the color at the middle
/// of the globe.
fn color_at(h: &mut Harness<'static, AppState>, meters: f64) -> [u8; 3] {
    h.state_mut()
        .globe
        .map
        .fill(Elevation::default().level(meters));
    middle(h)
}

fn middle(h: &mut Harness<'static, AppState>) -> [u8; 3] {
    let img = canvas_image(h);
    let p = img.get_pixel(img.width() / 2, img.height() / 2).0;
    [p[0], p[1], p[2]]
}

fn close(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2)
}

#[test]
#[ignore = "gpu"]
fn the_ramp_has_separate_colors_above_and_below_sea_level() {
    let _gpu = one_gpu_test();
    let mut h = preview_harness();
    let bands = &mut h.state_mut().globe.map.bands;
    two_bands(bands, [0, 0, 200], [200, 0, 0]);
    for meters in [-5000.0, -1500.0, -100.0] {
        let [r, g, b] = color_at(&mut h, meters);
        assert!(r <= 2 && g <= 2 && b >= 98, "{meters}: {:?}", [r, g, b]);
    }
    for meters in [100.0, 1500.0, 5000.0] {
        let [r, g, b] = color_at(&mut h, meters);
        assert!(r >= 98 && g <= 2 && b <= 2, "{meters}: {:?}", [r, g, b]);
    }
    // Ground at 0 m is sea.
    let [r, _, b] = color_at(&mut h, 0.0);
    assert!(r <= 2 && b >= 98, "{:?}", [r, b]);
}

#[test]
#[ignore = "gpu"]
fn a_range_from_0_m_draws_level_0_as_a_flat_sea() {
    let _gpu = one_gpu_test();
    let mut h = preview_harness();
    let bands = Bands::with_range(0.0, 3000.0, true).unwrap();
    let land = bands.bands()[0].color;
    h.state_mut().globe.map.bands = bands;
    h.state_mut().globe.map.fill(0);
    let sea = middle(&mut h);
    assert!(close(sea, vale_terrain::FLAT_SEA), "{sea:?}");
    h.state_mut().globe.map.fill(1);
    let ground = middle(&mut h);
    assert!(close(ground, land), "{ground:?}");
}

#[test]
#[ignore = "gpu"]
fn the_preview_shows_the_color_of_the_band() {
    let _gpu = one_gpu_test();
    let mut h = preview_harness();
    let bands = h.state().globe.map.bands.bands();
    for meters in [-3000.0, -150.0, 300.0, 1500.0, 4500.0] {
        let band = bands.iter().find(|b| b.min <= meters && meters < b.max);
        let color = color_at(&mut h, meters);
        assert!(close(color, band.unwrap().color), "{meters}: {color:?}");
    }
}

#[test]
#[ignore = "gpu"]
fn the_grey_display_shows_the_plain_greyscale() {
    let _gpu = one_gpu_test();
    let mut h = preview_harness();
    let [r, g, b] = color_at(&mut h, 1500.0);
    assert!(r != g || g != b);
    h.get_by_label("Grey").click();
    h.step();
    let grey = middle(&mut h);
    let level = (f32::from(Elevation::default().level(1500.0)) / 65535.0 * 255.0).round() as u8;
    assert!(close(grey, [level; 3]), "{grey:?}");
    h.get_by_label("Bands").click();
    h.step();
    assert_eq!(middle(&mut h), [r, g, b]);
}

#[test]
#[ignore = "gpu"]
fn the_gradient_display_has_a_smooth_ramp() {
    let _gpu = one_gpu_test();
    let mut h = preview_harness();
    // Two heights in the band from 1000 m to 2000 m.
    let (low, high) = (color_at(&mut h, 1200.0), color_at(&mut h, 1800.0));
    assert_eq!(low, high);
    // The choice of the display has the name of the gradient control.
    let role = egui::accesskit::Role::Button;
    h.get_by_role_and_label(role, "Gradient").click();
    h.step();
    let id = h.state().shown_raster().unwrap().id;
    let display = h.state().doc.project.raster(id).unwrap().display;
    assert_eq!(display, RasterDisplay::Gradient);
    let (low, high) = (color_at(&mut h, 1200.0), color_at(&mut h, 1800.0));
    assert_ne!(low, high);
    let map = h.state().globe.map.bands.clone();
    let bands = map.bands();
    let band = |m: f64| *bands.iter().find(|b| b.min <= m && m < b.max).unwrap();
    // The color at the middle of a band is the color of the band, and the
    // color between two middles follows the blend.
    for meters in [1500.0, 1200.0, 1800.0, 2400.0, 2600.0, -1500.0, -600.0] {
        let shown = color_at(&mut h, meters);
        let want = band(meters).gradient_at(meters);
        assert!(close(shown, want), "{meters}: {shown:?} and {want:?}");
    }
    assert!(close(color_at(&mut h, 1500.0), band(1500.0).color));
    // An inner edge has no step.
    let (below, above) = (color_at(&mut h, 1999.0), color_at(&mut h, 2001.0));
    assert!(close(below, above), "{below:?} and {above:?}");
    // From an end of the range to the middle of the band at that end, the
    // color does not change.
    let colors = map.colors();
    for meters in [-5900.0, -5100.0] {
        assert!(close(color_at(&mut h, meters), colors[0]), "{meters}");
    }
    for meters in [5100.0, 5900.0] {
        assert!(close(color_at(&mut h, meters), colors[colors.len() - 1]));
    }
    // Sea level is a hard edge between the two bands next to it.
    let sea = map.sea().unwrap();
    assert!(close(color_at(&mut h, 1.0), colors[sea]));
    assert!(close(color_at(&mut h, -1.0), colors[sea - 1]));
}

#[test]
#[ignore = "gpu"]
fn a_change_of_a_stop_shows_in_the_same_frame() {
    let _gpu = one_gpu_test();
    let mut h = preview_harness();
    let before = color_at(&mut h, 300.0);
    // The frame that changes the stop also draws the globe.
    let frame = |h: &mut Harness<'static, AppState>| {
        h.step();
        let rect = h.state().globe.rect;
        let img = h.render().unwrap();
        let c = rect.center();
        let p = img.get_pixel(c.x as u32, c.y as u32).0;
        [p[0], p[1], p[2]]
    };
    // The stop at 200 m colors the band at 300 m.
    let bands = &mut h.state_mut().globe.map.bands;
    let index = bands.stops().iter().position(|s| s.value == 200.0).unwrap();
    assert!(bands.remove(index));
    let removed = frame(&mut h);
    assert_ne!(removed, before);
    // The new band from 250 m keeps the color until it gets its own.
    let bands = &mut h.state_mut().globe.map.bands;
    let added = bands.add(250.0).unwrap();
    assert_eq!(frame(&mut h), removed);
    h.state_mut().globe.map.bands.set_color(added, [255, 0, 0]);
    let shown = frame(&mut h);
    assert_ne!(shown, removed);
    h.state_mut().globe.map.bands.move_to(added, 400.0);
    let moved = frame(&mut h);
    assert_ne!(moved, shown);
}

#[test]
fn the_gradient_adds_moves_and_removes_a_stop() {
    let mut h = harness();
    h.get_by_label(vale_app::ui::elevation::PANEL).click();
    h.run_steps(2);
    let id = h.state().shown_raster().unwrap().id;
    let count = h.state().globe.map.bands.stops().len();
    // The choice of the display, a button, has the same name.
    let role = egui::accesskit::Role::Unknown;
    let rect = h.get_by_role_and_label(role, GRADIENT).rect();
    let bands = Bands::default();
    let x = |meters: f64| stop_x(rect, &DESKTOP, &bands, meters);
    let on_bar = |meters: f64| Pos2::new(x(meters), rect.top() + DESKTOP.bar / 2.0);
    let handle = |meters: f64| Pos2::new(x(meters), rect.top() + DESKTOP.bar + 6.0);
    let stops = |h: &Harness<'static, AppState>| h.state().globe.map.bands.stops().to_vec();

    button(&mut h, egui::PointerButton::Primary, on_bar(5000.0), true);
    h.step();
    button(&mut h, egui::PointerButton::Primary, on_bar(5000.0), false);
    h.step();
    let added = stops(&h);
    assert_eq!(added.len(), count + 1);
    let index = count - 1;
    assert!((added[index].value - 5000.0).abs() < 80.0, "{added:?}");
    assert_eq!(h.state().globe.preview.selected, Some((id, index)));

    // A sideways drag on the handle moves the stop.
    button(&mut h, egui::PointerButton::Primary, handle(5000.0), true);
    h.step();
    for meters in [4600.0, 4300.0, 4100.0] {
        h.event(egui::Event::PointerMoved(handle(meters)));
        h.step();
    }
    button(&mut h, egui::PointerButton::Primary, handle(4100.0), false);
    h.step();
    let moved = stops(&h)[index].value;
    assert!((moved - 4100.0).abs() < 80.0, "{moved}");
    assert_eq!(stops(&h).len(), count + 1);

    // Sea level stays.
    let sea = h.state().globe.map.bands.sea().unwrap();
    button(&mut h, egui::PointerButton::Primary, handle(0.0), true);
    h.step();
    h.event(egui::Event::PointerMoved(handle(-3000.0)));
    h.step();
    button(&mut h, egui::PointerButton::Primary, handle(-3000.0), false);
    h.step();
    assert_eq!(stops(&h)[sea].value, 0.0);

    // A click on the selected stop clears the selection, and the next
    // click selects the stop again.
    for selected in [None, Some((id, index))] {
        button(&mut h, egui::PointerButton::Primary, handle(moved), true);
        h.step();
        button(&mut h, egui::PointerButton::Primary, handle(moved), false);
        h.step();
        assert_eq!(h.state().globe.preview.selected, selected);
    }
    h.get_by_label(vale_app::ui::elevation::REMOVE)
        .scroll_to_me();
    h.run();
    h.get_by_label(vale_app::ui::elevation::REMOVE).click();
    h.step();
    assert_eq!(stops(&h).len(), count);
}

/// A level for a texel with no relation to the texels next to it.
fn noise(face: usize, x: usize, y: usize) -> u16 {
    let mut v = (face as u32 * 73_856_093) ^ (x as u32 * 19_349_663) ^ (y as u32 * 83_492_791);
    v ^= v >> 13;
    v = v.wrapping_mul(0x5bd1_e995);
    (v ^ (v >> 15)) as u16
}

#[test]
#[ignore = "gpu"]
fn no_seam_shows_at_a_face_edge_or_at_a_cube_corner() {
    let _gpu = one_gpu_test();
    assert_no_seam(RasterDisplay::Grey);
}

#[test]
#[ignore = "gpu"]
fn the_gradient_shows_no_seam_at_a_face_edge_or_at_a_cube_corner() {
    let _gpu = one_gpu_test();
    assert_no_seam(RasterDisplay::Gradient);
}

/// Makes sure that the globe shows no seam at the 8 corners and at the
/// middles of the 12 edges of the cube, in a display. The bands are grey,
/// so the colors of the Gradient display are near the Grey display.
fn assert_no_seam(display: RasterDisplay) {
    const N: usize = 16;
    const ZOOM: f64 = 15.0;
    let mut h = gpu_harness_of(render_state(), 1.0, N);
    show_as(h.state_mut(), display);
    hide_rivers(h.state_mut());
    let globe = &mut h.state_mut().globe;
    globe.preview.graticule = false;
    grey_bands(&mut globe.map.bands);
    for face in 0..6 {
        for y in 0..N {
            for x in 0..N {
                globe.map.set(face, x, y, noise(face, x, y));
            }
        }
    }
    // The 8 corners and the middles of the 12 edges.
    let mut places = Vec::new();
    for x in [-1.0, 0.0, 1.0f64] {
        for y in [-1.0, 0.0, 1.0f64] {
            for z in [-1.0, 0.0, 1.0f64] {
                if x.abs() + y.abs() + z.abs() >= 2.0 {
                    places.push([x, y, z]);
                }
            }
        }
    }
    assert_eq!(places.len(), 20);
    // The filter changes the height by one texel step over one texel at most.
    // A seam is a jump of a large part of a texel step in one pixel.
    for [x, y, z] in places {
        let lat = z.atan2(x.hypot(y)).to_degrees();
        let lon = y.atan2(x).to_degrees();
        let globe = &mut h.state_mut().globe;
        globe.view = GlobeView::centered(lon, lat);
        globe.view.zoom = ZOOM;
        let img = canvas_image(&mut h);
        let texel = h.state().globe.view.radius(h.state().globe.rect) * std::f64::consts::FRAC_PI_2
            / N as f64;
        let limit = (3.0 * 255.0 / texel).ceil() as u8 + 1;
        assert!(limit < 12, "{limit}");
        let mut seen = [u8::MAX, 0];
        for py in 0..img.height() - 1 {
            for px in 0..img.width() - 1 {
                let v = img.get_pixel(px, py).0[0];
                seen = [seen[0].min(v), seen[1].max(v)];
                for other in [img.get_pixel(px + 1, py), img.get_pixel(px, py + 1)] {
                    let step = v.abs_diff(other.0[0]);
                    let place = [x, y, z];
                    assert!(
                        step <= limit,
                        "{display:?}: {step} at {px}, {py}, {place:?}"
                    );
                }
            }
        }
        // The B-spline shows a peak of one texel less high, so the view of
        // a few texels of noise has a range of about 60 to 140 levels.
        assert!(seen[1] - seen[0] > 40, "{display:?}: {seen:?}");
    }
}

/// The largest step of the grey level from a pixel to the pixel next to it,
/// and the range of the grey levels.
fn largest_step(img: &image::RgbaImage) -> (u8, u8) {
    let (mut step, mut seen) = (0, [u8::MAX, 0]);
    for py in 0..img.height() - 1 {
        for px in 0..img.width() - 1 {
            let v = img.get_pixel(px, py).0[0];
            seen = [seen[0].min(v), seen[1].max(v)];
            for other in [img.get_pixel(px + 1, py), img.get_pixel(px, py + 1)] {
                step = step.max(v.abs_diff(other.0[0]));
            }
        }
    }
    (step, seen[1] - seen[0])
}

/// The middle of face 0 is a corner of four tiles. The face +z has no tile.
#[test]
#[ignore = "gpu"]
fn no_seam_shows_at_a_tile_edge_at_each_zoom() {
    const N: usize = 2 * vale_terrain::TILE_SIZE;
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    show_as(h.state_mut(), RasterDisplay::Grey);
    let globe = &mut h.state_mut().globe;
    globe.set_face_size(N);
    globe.preview.graticule = false;
    // A slope from the south pole to the north pole. The face +z has the
    // level of the north pole, which is the base level.
    let slope = |z: f64| (32768.0 + 24000.0 * z.min(0.55)) as u16;
    globe.map.fill(slope(1.0));
    for face in [0, 1, 2, 3, 5] {
        for y in 0..N {
            for x in 0..N {
                let level = slope(globe.map.texel_dir(face, x, y)[2]);
                globe.map.set(face, x, y, level);
            }
        }
    }
    assert_eq!(globe.map.allocated_tiles(), 5 * 4);
    // The whole globe, then the tile corner, then the edge of the face with
    // no tile. The level is the same on the two sides of that edge.
    for (lon, lat, zoom, range) in [
        (0.0, 0.0, 1.0, 100),
        (20.0, 30.0, 1.0, 70),
        (0.0, 0.0, 8.0, 20),
        (0.0, 0.0, 60.0, 2),
        (0.0, 45.0, 8.0, 0),
    ] {
        let globe = &mut h.state_mut().globe;
        globe.view = GlobeView::centered(lon, lat);
        globe.view.zoom = zoom;
        let img = canvas_image(&mut h);
        // The part of the canvas that is well inside the edge of the globe.
        let radius = h.state().globe.view.radius(h.state().globe.rect);
        let half = ((0.6 * radius) as u32).min(img.width().min(img.height()) / 2 - 1);
        let (x, y) = (img.width() / 2 - half, img.height() / 2 - half);
        let img = image::imageops::crop_imm(&img, x, y, 2 * half, 2 * half).to_image();
        let (step, seen) = largest_step(&img);
        // The slope gives a step of 1 grey level at most.
        assert!(step <= 2, "a step of {step} at {lon}, {lat}, zoom {zoom}");
        assert!(
            seen >= range,
            "a range of {seen} at {lon}, {lat}, zoom {zoom}"
        );
    }
    // Noise in the four tiles at the corner. A texel is many pixels wide, and
    // the filter changes the height by one texel step over one texel at most.
    let globe = &mut h.state_mut().globe;
    for y in N / 2 - 8..N / 2 + 8 {
        for x in N / 2 - 8..N / 2 + 8 {
            globe.map.set(0, x, y, noise(0, x % 16, y % 16));
        }
    }
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.view.zoom = 480.0;
    let img = canvas_image(&mut h);
    let texel =
        h.state().globe.view.radius(h.state().globe.rect) * std::f64::consts::FRAC_PI_2 / N as f64;
    let limit = (3.0 * 255.0 / texel).ceil() as u8 + 1;
    assert!(limit < 12, "{limit}");
    let (step, seen) = largest_step(&img);
    assert!(step <= limit, "a step of {step} in the noise");
    assert!(seen > 60, "{seen}");
}

/// Sets each texel of some faces to noise.
fn set_noise(h: &mut Harness<'static, AppState>, faces: &[usize], seed: usize) {
    let map = &mut h.state_mut().globe.map;
    let n = map.face_size();
    for &face in faces {
        for y in 0..n {
            for x in 0..n {
                // The noise takes small numbers only.
                let block = (x / 16 * 16 + y / 16) as u16;
                let level = noise(face + seed, x % 16, y % 16) ^ block.wrapping_mul(251);
                map.set(face, x, y, level);
            }
        }
    }
}

#[test]
#[ignore = "gpu"]
fn a_large_change_reaches_the_gpu_in_parts() {
    let _gpu = one_gpu_test();
    let all = [0, 1, 2, 3, 4, 5];
    // The first and the last face change again while strips wait.
    let again = [0, 5];
    let mut parts = gpu_harness();
    parts.state_mut().globe.uploads.budget = 16 * BRUSH_FACE_SIZE;
    set_noise(&mut parts, &all, 0);
    parts.step();
    assert!(parts.state().globe.busy());
    assert!(!parts.state().globe.can_undo());
    set_noise(&mut parts, &again, 6);
    let mut steps = 0;
    while parts.state().globe.busy() {
        parts.step();
        steps += 1;
        assert!(steps < 400, "the texels did not reach the GPU");
    }
    // Each frame sends two budgets, and the six faces are 96 budgets.
    assert!(steps >= 40, "{steps}");

    let mut whole = gpu_harness();
    set_noise(&mut whole, &all, 0);
    set_noise(&mut whole, &again, 6);
    whole.step();
    assert!(!whole.state().globe.busy());

    for (lon, lat) in [(15.0, 25.0), (-165.0, -25.0), (100.0, 80.0)] {
        for h in [&mut parts, &mut whole] {
            h.state_mut().globe.view = GlobeView::centered(lon, lat);
        }
        let (a, b) = (canvas_image(&mut parts), canvas_image(&mut whole));
        assert!(
            a.as_raw() == b.as_raw(),
            "the render differs at {lon}, {lat}"
        );
    }
}

fn pen_event(phase: PenPhase, pos: Pos2, time: f64) -> PenEvent {
    let hovers = matches!(phase, PenPhase::Hover | PenPhase::HoverEnd);
    PenEvent {
        phase,
        pos: [pos.x, pos.y],
        force: if hovers { 0.0 } else { 0.5 },
        altitude: Some(1.0),
        azimuth: Some(2.0),
        height: hovers.then_some(0.4),
        time,
        // The touch of `first_touch`.
        touch: if hovers { 0 } else { 1 },
    }
}

/// A harness in the brush tool, with a pen queue as on iPad.
fn queue_harness() -> (Harness<'static, AppState>, PenQueue) {
    let mut h = gpu_harness();
    let queue = PenQueue::default();
    h.state_mut().globe.pen.queue = Some(queue.clone());
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(1);
    (h, queue)
}

#[test]
#[ignore = "gpu"]
fn the_debug_panel_shows_240_samples_per_second_for_a_pen_from_the_queue() {
    let _gpu = one_gpu_test();
    let (mut h, queue) = queue_harness();
    h.state_mut().globe.debug = true;
    h.run_steps(2);
    assert!(h.query_by_label("Pen and timing").is_some());
    assert!(h.query_by_label("Pen source: UIKit").is_some());
    assert!(h.query_by_label("Last stroke: none").is_some());
    let c = h.state().globe.rect.center();
    let (from, to) = (c - Vec2::new(40.0, 0.0), c + Vec2::new(40.0, 0.0));
    let view = h.state().globe.view;
    let base = h.state().globe.map.base();
    let under = place(&h, c);

    // Each frame has two samples in the queue and one touch in egui, as on
    // iPad at 120 frames per second.
    let at = |i: u32| from.lerp(to, i as f32 / 40.0);
    let time = |i: u32| 500.0 + f64::from(i) / 240.0;
    queue.push([pen_event(PenPhase::Down, from, time(0))]);
    first_touch(&mut h, egui::TouchPhase::Start, from, Some(0.5));
    h.step();
    for i in (1..40).step_by(2) {
        queue.push([
            pen_event(PenPhase::Move, at(i), time(i)),
            pen_event(PenPhase::Move, at(i + 1), time(i + 1)),
        ]);
        first_touch(&mut h, egui::TouchPhase::Move, at(i + 1), Some(0.5));
        h.step();
    }
    queue.push([pen_event(PenPhase::Up, to, time(41))]);
    first_touch(&mut h, egui::TouchPhase::End, to, Some(0.5));
    settle(&mut h);
    h.run_steps(2);

    let globe = &h.state().globe;
    assert!((globe.pen.stats.rate().unwrap() - 240.0).abs() < 1e-6);
    assert_eq!(globe.view, view);
    assert!(globe.map.sample(under) > base);
    // The touches in egui did not start a second stroke.
    assert_eq!(globe.stats.last().unwrap().id, 1);
    assert!(
        h.query_by_label("Last stroke: 42 samples, 240 per second")
            .is_some()
    );
    assert!(h.query_by_label("Pen force: 0.50").is_some());
    assert!(h.query_by_label_contains("Tilt: 57°").is_some());
}

#[test]
#[ignore = "gpu"]
fn the_brush_circle_follows_a_pen_that_hovers() {
    let _gpu = one_gpu_test();
    let (mut h, queue) = queue_harness();
    assert_eq!(h.state().globe.input.pos, None);
    let c = h.state().globe.rect.center();
    for (i, pos) in [c, c + Vec2::new(30.0, -20.0)].into_iter().enumerate() {
        queue.push([pen_event(PenPhase::Hover, pos, i as f64)]);
        h.step();
        assert_eq!(h.state().globe.input.pos, Some(pos));
    }
    assert!(h.state().cursor_lonlat.is_some());
    assert_eq!(
        h.state().globe.pen.stats.hover_line(),
        "Hover: seen, height 0.40"
    );
    // The view did not move, and no stroke started.
    assert!(h.state().globe.stats.last().is_none());

    // A pen above the tool bar has no circle.
    queue.push([pen_event(PenPhase::Hover, Pos2::new(300.0, 10.0), 2.0)]);
    h.step();
    assert_eq!(h.state().globe.input.pos, None);
    queue.push([pen_event(PenPhase::Hover, c, 3.0)]);
    h.step();
    assert_eq!(h.state().globe.input.pos, Some(c));
    queue.push([pen_event(PenPhase::HoverEnd, c, 4.0)]);
    h.step();
    assert_eq!(h.state().globe.input.pos, None);

    // A hover event at the start of a stroke arrives after the pen is down.
    // After the stroke, the circle does not go back to the start.
    let to = c + Vec2::new(40.0, 0.0);
    queue.push([
        pen_event(PenPhase::Down, c, 5.0),
        pen_event(PenPhase::Hover, c, 5.0),
    ]);
    h.step();
    queue.push([pen_event(PenPhase::Move, to, 5.1)]);
    h.step();
    assert_eq!(h.state().globe.input.pos, Some(to));
    queue.push([pen_event(PenPhase::Up, to, 5.2)]);
    h.step();
    assert_eq!(h.state().globe.input.pos, None);
    settle(&mut h);
    let near = to + Vec2::new(5.0, 5.0);
    queue.push([pen_event(PenPhase::Hover, near, 5.3)]);
    h.step();
    assert_eq!(h.state().globe.input.pos, Some(near));
}

#[test]
#[ignore = "gpu"]
fn with_the_queue_a_finger_rotates_the_pen_paints_and_a_palm_does_nothing() {
    let _gpu = one_gpu_test();
    let (mut h, queue) = queue_harness();
    let c = h.state().globe.rect.center();
    let (from, to) = (c - Vec2::new(40.0, 0.0), c + Vec2::new(40.0, 20.0));

    let grabbed = place(&h, from);
    first_finger(&mut h, egui::TouchPhase::Start, from);
    h.step();
    first_finger(&mut h, egui::TouchPhase::Move, to);
    h.step();
    first_finger(&mut h, egui::TouchPhase::End, to);
    h.run_steps(2);
    assert!(off(&h, grabbed, to) < 0.05);
    assert!(h.state().globe.stats.last().is_none());

    let view = h.state().globe.view;
    let base = h.state().globe.map.base();
    let under = place(&h, c);
    queue.push([pen_event(PenPhase::Down, from, 1.0)]);
    first_touch(&mut h, egui::TouchPhase::Start, from, Some(0.5));
    h.step();
    // A palm comes down and moves.
    let palm = c + Vec2::new(60.0, 90.0);
    touch(&mut h, 7, egui::TouchPhase::Start, palm);
    queue.push([pen_event(PenPhase::Move, c, 1.01)]);
    first_touch(&mut h, egui::TouchPhase::Move, c, Some(0.5));
    h.step();
    touch(
        &mut h,
        7,
        egui::TouchPhase::Move,
        palm + Vec2::new(30.0, -50.0),
    );
    queue.push([pen_event(PenPhase::Up, to, 1.02)]);
    first_touch(&mut h, egui::TouchPhase::End, to, Some(0.5));
    h.step();
    touch(&mut h, 7, egui::TouchPhase::End, palm);
    settle(&mut h);

    let globe = &h.state().globe;
    assert_eq!(globe.view, view);
    assert_eq!(globe.nav.palms, 1);
    assert!(globe.map.sample(under) > base);
    assert_eq!(globe.stats.last().unwrap().id, 1);
}

/// A smooth value from -1 to 1 for each place, with no pattern.
fn value_noise(p: V3) -> f64 {
    let cell = p.map(f64::floor);
    let corner = |dx: f64, dy: f64, dz: f64| {
        let [x, y, z] = [cell[0] + dx, cell[1] + dy, cell[2] + dz].map(|v| v as i64 as u32);
        let mut v =
            x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663) ^ z.wrapping_mul(83_492_791);
        v ^= v >> 13;
        v = v.wrapping_mul(0x5bd1_e995);
        f64::from((v ^ (v >> 15)) & 0xffff) / 32767.5 - 1.0
    };
    let [tx, ty, tz] = [0, 1, 2].map(|i| {
        let t = p[i] - cell[i];
        t * t * (3.0 - 2.0 * t)
    });
    let mix = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let plane = |dz: f64| {
        let low = mix(corner(0.0, 0.0, dz), corner(1.0, 0.0, dz), tx);
        let high = mix(corner(0.0, 1.0, dz), corner(1.0, 1.0, dz), tx);
        mix(low, high, ty)
    };
    mix(plane(0.0), plane(1.0), tz)
}

/// Hills of 4 sizes, from -1 to 1. The largest hills are `1 / scale` radians
/// wide.
fn hills(d: V3, scale: f64) -> f64 {
    let octave = |i: i32| value_noise(d.map(|v| v * scale * f64::from(1 << i))) / f64::from(1 << i);
    (0..4).map(octave).sum::<f64>() / 1.875
}

/// The elevation of an island with hills around `center`, in meters. The
/// coast is about 0.9 radians from the center.
fn island(d: V3, center: V3) -> f64 {
    let cone = 2600.0 * (1.0 - angle(d, center) / 0.9);
    (cone + 900.0 * hills(d, 5.0)).max(-2500.0)
}

/// Puts the island in the middle of the view of `centered(0, 0)`.
fn set_island(map: &mut vale_terrain::Heightmap) {
    let center = lonlat_to_dir(0.0, 0.0);
    let n = map.face_size();
    for face in 0..6 {
        for y in 0..n {
            for x in 0..n {
                let meters = island(map.texel_dir(face, x, y), center);
                map.set(face, x, y, Elevation::default().level(meters));
            }
        }
    }
}

/// The number of pixels of the canvas that show a river on land.
fn river_pixels(h: &Harness<'static, AppState>, img: &image::RgbaImage) -> usize {
    let globe = &h.state().globe;
    let land = Elevation::default().level(150.0);
    let min = globe.rect.min.ceil();
    let pixels = img.enumerate_pixels().filter(|(x, y, p)| {
        let [r, g, b, _] = p.0.map(i32::from);
        let pos = min + Vec2::new(*x as f32 + 0.5, *y as f32 + 0.5);
        let on_land = globe
            .unproject(pos)
            .is_some_and(|dir| globe.map.sample(dir) >= land);
        on_land && b > r + 60 && b > g + 30
    });
    pixels.count()
}

fn save(img: &image::RgbaImage, name: &str) {
    std::fs::create_dir_all("../../target/app").unwrap();
    img.save(format!("../../target/app/{name}.png")).unwrap();
}

#[test]
#[ignore = "gpu"]
fn rivers_show_on_the_globe_and_a_switch_hides_them() {
    let _gpu = one_gpu_test();
    let mut h = preview_harness();
    set_island(&mut h.state_mut().globe.map);
    let on = canvas_image(&mut h);
    save(&on, "rivers-on");
    assert!(h.state().globe.channels().unwrap().has_rivers());
    let count = river_pixels(&h, &on);
    assert!(count > 300, "{count}");

    h.get_by_label("Rivers").click();
    h.run_steps(2);
    assert!(!h.state().panel_raster().unwrap().rivers);
    let off = canvas_image(&mut h);
    save(&off, "rivers-off");
    assert_eq!(river_pixels(&h, &off), 0);
}

#[test]
#[ignore = "gpu"]
fn the_flow_map_follows_each_stroke_and_each_undo() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    let globe = &mut h.state_mut().globe;
    globe.map.fill(Elevation::default().level(-100.0));
    globe.tool = Tool::Brush;
    globe.brush.strength_m = 4000.0;
    globe.brush.size_points = 60.0;
    h.run_steps(2);
    assert!(!h.state().globe.channels().unwrap().has_rivers());

    // The stroke makes a ridge above the sea. Its sides have a slope.
    let c = mouse_stroke(&mut h);
    settle(&mut h);
    let globe = &h.state().globe;
    assert!(globe.map.sample(place(&h, c)) > Elevation::default().level(0.0));
    assert!(globe.channels().unwrap().has_rivers());

    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(!h.state().globe.channels().unwrap().has_rivers());

    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(h.state().globe.channels().unwrap().has_rivers());
}

/// Runs frames until the rivers of the last change are on the GPU.
fn settle_rivers(h: &mut Harness<'static, AppState>) {
    for _ in 0..4000 {
        h.step();
        if !h.state().globe.rivers_pending() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the rivers did not arrive");
}

#[test]
#[ignore = "gpu"]
fn painting_does_not_wait_for_the_flow_map() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    let globe = &mut h.state_mut().globe;
    globe.set_rivers_sync(false);
    globe.view = GlobeView::centered(0.0, 0.0);
    set_island(&mut globe.map);
    globe.tool = Tool::Brush;
    h.step();
    settle_rivers(&mut h);
    let rivers =
        |h: &Harness<'static, AppState>| h.state().globe.channels().unwrap().bytes().to_vec();
    let before = rivers(&h);
    assert!(h.state().globe.channels().unwrap().has_rivers());

    let c = mouse_stroke(&mut h);
    let under = place(&h, c);
    let level = h.state().globe.map.sample(under);
    settle(&mut h);
    // The stroke is complete, and its rivers are not.
    let globe = &h.state().globe;
    assert!(globe.map.sample(under) > level);
    assert!(globe.can_undo());
    assert!(globe.rivers_pending());
    assert_eq!(rivers(&h), before);

    settle_rivers(&mut h);
    assert_ne!(rivers(&h), before);
}

#[test]
#[ignore = "gpu"]
fn carve_cuts_a_valley_along_a_river_and_stays_above_the_sea() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.preview.graticule = false;
    set_island(&mut globe.map);
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Carve;
    globe.brush.size_points = 80.0;
    globe.brush.strength_m = 3000.0;
    h.run_steps(2);
    save(&canvas_image(&mut h), "carve-before");

    let map = &h.state().globe.map;
    let n = map.face_size();
    let texels = || (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    let levels = |map: &vale_terrain::Heightmap| -> Vec<u16> {
        texels()
            .map(|(face, x, y)| map.get(face, x as i64, y as i64))
            .collect()
    };
    let before = levels(map);
    // The rivers of the app are the rivers of the whole heightmap.
    let channels = channel_map(&CoarseHeights::new(map), 6371.0);
    assert!(channels.bytes() == h.state().globe.channels().unwrap().bytes());

    mouse_stroke(&mut h);
    settle(&mut h);
    save(&canvas_image(&mut h), "carve-after");
    let after = levels(&h.state().globe.map);
    let sea = Elevation::default().level(0.0);
    let at = |x: usize| (x as f64 + 0.5) * channels.size() as f64 / n as f64 - 0.5;
    let (mut on_river, mut cut) = (0, 0);
    for (i, (face, x, y)) in texels().enumerate() {
        let (old, new) = (before[i], after[i]);
        let (distance, flow) = channels.sample(face, at(x), at(y));
        assert!(new <= old, "{new} over {old}");
        assert!(new >= old.min(sea), "{new} under the sea from {old}");
        // The valley of the largest river is 6 channel texels wide on each side.
        if flow == 0 || distance > 6.1 {
            assert_eq!(new, old, "far from a river, at {distance}");
        }
        if distance < 0.5 && flow > 0 && new < old {
            on_river += 1;
        }
        if new + 20 < old {
            cut += 1;
        }
    }
    assert!(on_river > 50, "{on_river}");
    assert!(cut > 200, "{cut}");
}

#[test]
fn the_brush_panel_has_the_carve_mode() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    h.get_by_label("Carve").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Carve);
}

#[test]
fn the_brush_panel_has_the_ridge_mode() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    h.get_by_label("Ridge").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Ridge);
}

/// The mean of the numbers, which are not empty.
fn mean(values: &[f64]) -> f64 {
    assert!(values.len() > 20, "{}", values.len());
    values.iter().sum::<f64>() / values.len() as f64
}

#[test]
#[ignore = "gpu"]
fn ridge_raises_the_land_between_the_rivers_and_leaves_the_sea() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.preview.graticule = false;
    set_island(&mut globe.map);
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Ridge;
    globe.brush.size_points = 80.0;
    globe.brush.strength_m = 3000.0;
    h.run_steps(2);
    save(&canvas_image(&mut h), "ridge-before");

    let map = &h.state().globe.map;
    let n = map.face_size();
    let texels = || (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    let levels = |map: &vale_terrain::Heightmap| -> Vec<u16> {
        texels()
            .map(|(face, x, y)| map.get(face, x as i64, y as i64))
            .collect()
    };
    let before = levels(map);
    let channels = channel_map(&CoarseHeights::new(map), 6371.0);
    assert!(channels.bytes() == h.state().globe.channels().unwrap().bytes());

    mouse_stroke(&mut h);
    settle(&mut h);
    save(&canvas_image(&mut h), "ridge-after");
    let after = levels(&h.state().globe.map);
    let sea = Elevation::default().level(0.0);
    let at = |x: usize| (x as f64 + 0.5) * channels.size() as f64 / n as f64 - 0.5;
    // The rise of each texel that the stroke raised, near a river and far
    // from each river.
    let (mut near, mut far) = (Vec::new(), Vec::new());
    for (i, (face, x, y)) in texels().enumerate() {
        let (old, new) = (before[i], after[i]);
        assert!(new >= old, "{new} under {old}");
        if old <= sea {
            assert_eq!(new, old, "the sea floor");
        }
        if new == old {
            continue;
        }
        let (distance, _) = channels.sample(face, at(x), at(y));
        if distance < 0.5 {
            near.push(f64::from(new - old));
        } else if distance > 3.0 {
            far.push(f64::from(new - old));
        }
    }
    let (near, far) = (mean(&near), mean(&far));
    assert!(far > 2.0 * near, "{near} {far}");
}

#[test]
fn the_brush_panel_has_the_deposit_mode() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    h.get_by_label("Deposit").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Deposit);
}

#[test]
fn the_tool_bar_has_the_area_paint_of_the_mountains_the_island_and_the_basin() {
    use vale_app::ui::panels::AREA_PAINTS;
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    // Each button of the area paint shows once, in the tool bar above the
    // globe, and the brush panel has none.
    let buttons = |h: &Harness<'static, AppState>| {
        let top = h.state().globe.rect.top();
        AREA_PAINTS
            .iter()
            .filter(|(_, name)| {
                let nodes: Vec<_> = h.query_all_by_label(name).collect();
                assert!(nodes.len() <= 1, "{name}");
                nodes.iter().any(|n| n.rect().bottom() <= top)
            })
            .count()
    };
    assert_eq!(buttons(&h), 0);
    for (mode, count) in [(Mode::Basin, 3), (Mode::Island, 2), (Mode::Mountains, 2)] {
        h.state_mut().globe.brush.mode = mode;
        h.state_mut().globe.brush.area_paint = AreaPaint::Add;
        h.run_steps(2);
        assert_eq!(buttons(&h), count, "{mode:?}");
        let (paint, name) = AREA_PAINTS[count - 1];
        h.get_by_label(name).click();
        h.run_steps(2);
        assert_eq!(h.state().globe.brush.area_paint, paint, "{mode:?}");
    }
    h.state_mut().globe.tool = Tool::Pan;
    h.run_steps(2);
    assert_eq!(buttons(&h), 0);
}

#[test]
fn the_brush_panel_has_the_terrace_mode_with_a_step() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_by_label("Step").is_none());
    assert!(h.query_all_by_label("Strength").next().is_some());
    h.get_by_label("Terrace").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Terrace);
    assert!(h.query_all_by_label("Step").next().is_some());
    assert!(h.query_all_by_label("Strength").next().is_none());
}

#[test]
fn the_brush_panel_has_the_shape_mode_with_a_shape() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    // The mode button has the name of the mode, and so does the slider.
    assert_eq!(h.query_all_by_label("Shape").count(), 1);
    h.get_by_label("Shape").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Shape);
    assert!(h.query_all_by_label("Shape").count() >= 2);
    assert!(h.query_all_by_label("Strength").next().is_none());
}

#[test]
#[ignore = "gpu"]
fn deposit_raises_low_ground_to_the_fill_level_and_leaves_the_sea() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.preview.graticule = false;
    set_island(&mut globe.map);
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Deposit;
    globe.brush.size_points = 80.0;
    h.run_steps(2);
    save(&canvas_image(&mut h), "deposit-before");

    let map = &h.state().globe.map;
    let n = map.face_size();
    let texels = || (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    let levels = |map: &vale_terrain::Heightmap| -> Vec<u16> {
        texels()
            .map(|(face, x, y)| map.get(face, x as i64, y as i64))
            .collect()
    };
    let before = levels(map);
    let channels = channel_map(&CoarseHeights::new(map), 6371.0);
    assert!(channels.fills() == h.state().globe.channels().unwrap().fills());

    mouse_stroke(&mut h);
    settle(&mut h);
    save(&canvas_image(&mut h), "deposit-after");
    let after = levels(&h.state().globe.map);
    let sea = Elevation::default().level(0.0);
    let at = |x: usize| (x as f64 + 0.5) * channels.size() as f64 / n as f64 - 0.5;
    let mut raised = 0;
    for (i, (face, x, y)) in texels().enumerate() {
        let (old, new) = (before[i], after[i]);
        assert!(new >= old, "{new} under {old}");
        if old < sea {
            assert_eq!(new, old, "the sea floor");
        }
        if new == old {
            continue;
        }
        raised += 1;
        // The GPU stamp can differ from the CPU stamp by 1 level.
        let fill = channels.fill_level(face, at(x), at(y));
        assert!(f64::from(new) <= fill + 1.0, "{new} over {fill}");
    }
    assert!(raised > 100, "{raised}");
}

#[test]
#[ignore = "gpu"]
fn ridge_in_a_near_view_reads_the_window() {
    const N: usize = 2048;
    let _gpu = one_gpu_test();
    let mut h = island_harness(N, 0.2, 14.0);
    let globe = &mut h.state_mut().globe;
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Ridge;
    globe.brush.size_points = 80.0;
    globe.brush.strength_m = 3000.0;
    h.run_steps(2);

    // The texels of face 0 around the stroke.
    let texels = || (N / 4..3 * N / 4).flat_map(|y| (N / 4..3 * N / 4).map(move |x| (x, y)));
    let levels = |map: &vale_terrain::Heightmap| -> Vec<u16> {
        texels()
            .map(|(x, y)| map.get(0, x as i64, y as i64))
            .collect()
    };
    let map = &h.state().globe.map;
    let before = levels(map);
    let w = h.state().globe.window().unwrap().window();
    assert_eq!(w.cell, 1);
    let flow = FlowMap::new(&CoarseHeights::new(map));
    let window = window_channels(&WindowHeights::new(map, w), &flow, 6371.0);
    assert!(window.bytes() == h.state().globe.window().unwrap().bytes());
    let channels = flow.channels(6371.0);
    let at = |x: usize| (x as f64 + 0.5) * channels.size() as f64 / N as f64 - 0.5;

    mouse_stroke(&mut h);
    settle(&mut h);
    let after = levels(&h.state().globe.map);
    // The rise of each texel that the stroke raised: near a river of the
    // window, far from each river of the window, and far from each river of
    // the window but near a river of the channel map.
    let (mut near, mut far, mut far_in_window) = (Vec::new(), Vec::new(), Vec::new());
    for (i, (x, y)) in texels().enumerate() {
        let (old, new) = (before[i], after[i]);
        if new == old {
            continue;
        }
        assert!(new > old, "{new} under {old}");
        let (u, v) = w.channel_of_texel(x as i64, y as i64);
        let (distance, _) = window.lookup(u, v).expect("the window covers the stroke");
        let rise = f64::from(new - old);
        if distance < 0.5 {
            near.push(rise);
        } else if distance > 3.0 {
            far.push(rise);
            if channels.sample(0, at(x), at(y)).0 < 0.5 {
                far_in_window.push(rise);
            }
        }
    }
    let (near, far, far_in_window) = (mean(&near), mean(&far), mean(&far_in_window));
    assert!(far > 2.0 * near, "{near} {far}");
    assert!(far_in_window > 2.0 * near, "{near} {far_in_window}");
}

#[test]
fn the_brush_panel_has_the_erode_mode() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    h.get_by_label("Erode").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Erode);
}

#[test]
fn the_brush_panel_has_the_channel_width_and_the_floodplain_of_the_carve_mode() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    let shown =
        |h: &Harness<'static, AppState>, label| h.query_all_by_label(label).next().is_some();
    for (mode, rows) in [
        ("Raise", [false, false]),
        ("Carve", [true, true]),
        ("Erode", [true, false]),
        ("Uplift", [false, false]),
    ] {
        h.get_by_label(mode).click();
        h.run_steps(2);
        let rows_shown = [shown(&h, "Channel width"), shown(&h, "Floodplain")];
        assert_eq!(rows_shown, rows, "{mode}");
    }
    h.get_by_label("Carve").click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!((brush.channel_km, brush.floodplain_km), (0.6, 10.0));
    set_slider(&mut h, "Channel width", 2.0);
    set_slider(&mut h, "Floodplain", 25.0);
    let brush = &h.state().globe.brush;
    assert_eq!((brush.channel_km, brush.floodplain_km), (2.0, 25.0));
    // The stamps of the stroke get the channels in radians.
    let shape = brush.channel_shape(1000.0);
    assert!((shape.width - 0.002).abs() < 1e-12, "{shape:?}");
    assert!((shape.floodplain - 0.025).abs() < 1e-12, "{shape:?}");
}

#[test]
fn the_brush_panel_has_the_weather_mode_and_its_angle_slider() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Raise);
    assert!(h.query_all_by_label("Angle").next().is_none());
    h.get_by_label("Weather").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Weather);
    assert!(h.query_all_by_label("Angle").next().is_some());
    assert_eq!(h.state().globe.brush.talus_deg, 0.5);
}

#[test]
fn the_brush_panel_has_the_warp_mode_and_its_two_sliders() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_all_by_label("Scale").next().is_none());
    h.get_by_label("Warp").click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(brush.mode, Mode::Warp);
    assert_eq!((brush.warp_km, brush.scale_km), (50.0, 200.0));
    assert!(h.query_all_by_label("Strength").next().is_some());
    assert!(h.query_all_by_label("Scale").next().is_some());
    assert!(h.query_all_by_label("Seed").next().is_some());
}

#[test]
fn the_brush_panel_has_the_push_mode_with_no_strength() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_all_by_label("Strength").next().is_some());
    h.get_by_label("Push").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Push);
    assert!(h.query_all_by_label("Strength").next().is_none());
    assert!(h.query_all_by_label("Flow").next().is_some());
    assert!(h.query_all_by_label("Floor").next().is_some());
}

#[test]
fn the_brush_panel_has_the_noise_mode_and_its_settings() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_all_by_label("Ridged").next().is_none());
    let count = |h: &Harness<'static, AppState>, label| h.query_all_by_label(label).count();
    let before = [count(&h, "Raise"), count(&h, "Lower")];
    h.get_by_label("Noise").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Noise);
    for label in ["Scale", "Grain", "Relief", "Seed"] {
        assert!(h.query_all_by_label(label).next().is_some(), "{label}");
    }
    // The Raise and Lower sliders take the place of the Strength slider.
    assert!(h.query_all_by_label("Strength").next().is_none());
    let after = [count(&h, "Raise"), count(&h, "Lower")];
    assert!(after[0] > before[0] && after[1] > before[1]);
    assert!(!h.state().globe.brush.noise_ridged);
    // The Invert switch shows with the ridged noise only.
    assert!(h.query_all_by_label("Invert").next().is_none());
    h.get_by_label("Ridged").click();
    h.run_steps(2);
    assert!(h.state().globe.brush.noise_ridged);
    h.get_by_label("Invert").click();
    h.run_steps(2);
    assert!(h.state().globe.brush.noise_inverted);
}

#[test]
fn the_brush_panel_has_the_coastline_mode_and_its_settings() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    h.get_by_label("Coastline").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Coastline);
    for label in [
        "Land", "Sea", "Scale", "Grain", "Detail", "Inlets", "None", "Rias", "Fjords", "Seed",
    ] {
        assert!(h.query_all_by_label(label).next().is_some(), "{label}");
    }
    assert!(h.query_all_by_label("Strength").next().is_none());
    // Width, Depth, and Reach show while the inlets are on.
    for label in ["Width", "Depth", "Reach"] {
        assert!(h.query_all_by_label(label).next().is_none(), "{label}");
    }
    h.get_by_label("Fjords").click();
    h.run_steps(2);
    let brush = h.state().globe.brush;
    assert_eq!(brush.inlet_kind, vale_terrain::InletKind::Fjord);
    assert_eq!(brush.inlet_width_km, vale_terrain::FJORD_WIDTH_KM);
    for label in ["Width", "Depth", "Reach"] {
        assert!(h.query_all_by_label(label).next().is_some(), "{label}");
    }
    screenshot::save(&mut h, "desktop-coastline-fjords");
}

/// A Coastline stroke with `inlets` along the coast of the island of
/// `set_island`. Returns the levels before and after the stroke.
fn coastline_stroke(
    inlets: vale_terrain::InletKind,
) -> (Harness<'static, AppState>, Vec<u16>, Vec<u16>) {
    let mut h = gpu_harness();
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(30.0, 0.0);
    globe.preview.graticule = false;
    set_island(&mut globe.map);
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Coastline;
    globe.brush.set_inlet_kind(inlets);
    h.run_steps(2);
    settle_rivers(&mut h);
    assert!(h.state().globe.channels().unwrap().has_rivers());
    let before = all_levels(&h);
    // The coast of the island is about 51° from its center.
    let samples = (0..=20)
        .map(|i| vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(51.5, f64::from(i) - 10.0)),
            flow: 0.5,
            radius: 0.08,
        })
        .collect();
    let channels = h.state().globe.channels().unwrap().bytes().to_vec();
    pen_line_of(&mut h, samples, |h| {
        // The rivers do not change during the stroke.
        assert!(h.state().globe.channels().unwrap().bytes() == channels);
    });
    settle(&mut h);
    let after = all_levels(&h);
    (h, before, after)
}

#[test]
#[ignore = "gpu"]
fn a_coastline_stroke_with_fjords_drowns_the_valleys_in_one_undo_step() {
    use vale_terrain::InletKind;
    let _gpu = one_gpu_test();
    let sea = Elevation::default().level(0.0);
    let drowned = |before: &[u16], after: &[u16]| {
        let pairs = before.iter().zip(after);
        pairs.filter(|&(&b, &a)| b > sea && a < sea).count()
    };
    let (_, before, plain) = coastline_stroke(InletKind::None);
    assert!(plain != before);
    let (mut h, before, after) = coastline_stroke(InletKind::Fjord);
    let (plain, fjords) = (drowned(&before, &plain), drowned(&before, &after));
    assert!(fjords > plain + 50, "{fjords} and {plain}");
    // One undo puts back the ground from before the stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == after);
}

/// Runs frames until no stroke and no upload waits, and the rivers of the
/// last change are on the GPU.
fn settle_all(h: &mut Harness<'static, AppState>) {
    settle(h);
    settle_rivers(h);
    run_until_idle(h);
}

#[test]
#[ignore = "gpu"]
fn a_coastline_stroke_fills_the_inland_holes_in_one_undo_step() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(30.0, 0.0);
    globe.preview.graticule = false;
    // A low plain 20 m above the sea, with the only sea far from the
    // stroke, so no new water joins the old water.
    let map = &mut globe.map;
    let n = map.face_size();
    let sea_center = lonlat_to_dir(-90.0, 0.0);
    let (plain, deep) = (
        Elevation::default().level(20.0),
        Elevation::default().level(-500.0),
    );
    for face in 0..6 {
        for y in 0..n {
            for x in 0..n {
                let far = angle(map.texel_dir(face, x, y), sea_center) > 0.5;
                map.set(face, x, y, if far { plain } else { deep });
            }
        }
    }
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Coastline;
    globe.brush.coast_sea_m = 1000.0;
    settle_all(&mut h);
    let before = (all_levels(&h), canvas_image(&mut h));
    let samples = (0..=20)
        .map(|i| vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(30.0, f64::from(i) - 10.0)),
            flow: 0.5,
            radius: 0.08,
        })
        .collect();
    pen_line_of(&mut h, samples, |_| {});
    settle_all(&mut h);
    let after = all_levels(&h);
    let sea = Elevation::default().level(0.0);
    let pairs = || before.0.iter().zip(&after);
    assert!(pairs().any(|(b, a)| a > b), "the land does not grow");
    // Each texel that was land is still land: the new water joins no old
    // water, so the fill lifts it to sea level.
    let lifted = pairs().filter(|&(&b, &a)| b >= sea && a == sea).count();
    assert!(lifted > 100, "{lifted}");
    assert!(pairs().all(|(&b, &a)| b < sea || a >= sea));
    // The GPU has the texels of the CPU: a new harness with the CPU map
    // draws the same picture.
    let shown = canvas_image(&mut h);
    let mut copy = gpu_harness();
    let globe = &mut copy.state_mut().globe;
    globe.view = GlobeView::centered(30.0, 0.0);
    globe.preview.graticule = false;
    globe.set_map(h.state().globe.map.snapshot());
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Coastline;
    settle_all(&mut copy);
    assert!(canvas_image(&mut copy).as_raw() == shown.as_raw());
    drop(copy);
    // One undo puts back the ground from before the stroke.
    assert!(h.state_mut().globe.undo());
    settle_all(&mut h);
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
}

/// The bytes of the curves and of the index of lines on the GPU, with the
/// straightened lines.
fn line_bytes(
    lines: &vale_terrain::ChannelLines,
    straight: &vale_terrain::ChannelLines,
) -> [usize; 2] {
    let (a, b) = (lines.to_gpu(), straight.to_gpu());
    [
        (a.curves.len() + b.curves.len()) * 4,
        (a.index.len() + b.index.len()) * 4,
    ]
}

/// Prints the bytes of the river lines on the GPU and the delay of a
/// Coastline stroke with fjords on the first height layer of the project
/// file of `VALE_COAST_PROJECT`. Copy the file first: the test opens it.
#[test]
#[ignore = "gpu"]
fn manual_line_bytes_and_delay_of_a_coastline_stroke() {
    use vale_app::session::Session;
    use vale_terrain::{
        CoarseHeights, FlowMap, InletKind, WINDOW_CELLS, Window, WindowHeights, window_channels,
    };
    let Ok(path) = std::env::var("VALE_COAST_PROJECT") else {
        return;
    };
    let _gpu = one_gpu_test();
    let mut doc = Document::sample();
    let session = Session::open(std::path::Path::new(&path), &mut doc).unwrap();
    let km = doc.project.world.radius_km;
    let (_, map) = session.load_maps().unwrap().remove(0);
    let n = map.face_size();
    let sea = map.elevation().level(0.0);
    let land = map.elevation().level(300.0);
    let start = std::time::Instant::now();
    let flow = FlowMap::new(&CoarseHeights::new(&map));
    let channels = flow.channels(km);
    let global = line_bytes(channels.lines(), channels.straight_lines());
    eprintln!(
        "world {km} km, face {n}, global lines {global:?} bytes, {:.0} ms",
        start.elapsed().as_secs_f64() * 1000.0
    );
    // A coast: sea at a place and land 1° east of it.
    let mut coast = None;
    'find: for lat in (-60..=60).step_by(3) {
        for lon in (-180..180).step_by(3) {
            let (lon, lat) = (f64::from(lon), f64::from(lat));
            let at = |lon: f64| map.sample(lonlat_to_dir(lon, lat));
            if at(lon) < sea && at(lon + 1.0) > land {
                coast = Some((lon + 0.5, lat));
                break 'find;
            }
        }
    }
    let (lon, lat) = coast.expect("a coast");
    let mut worst = [0, 0];
    for cell in [1, 2, 4] {
        let window = Window::centered(lonlat_to_dir(lon, lat), n, cell, WINDOW_CELLS);
        let near = window_channels(&WindowHeights::new(&map, window), &flow, km);
        let bytes = line_bytes(near.lines(), near.straight_lines());
        eprintln!("window of cell {cell} at {lon}, {lat}: {bytes:?} bytes");
        worst = [worst[0].max(bytes[0]), worst[1].max(bytes[1])];
    }
    let limit = 128 << 20;
    assert!(global[0].max(worst[0]) < limit && global[1].max(worst[1]) < limit);

    for inlets in [InletKind::None, InletKind::Ria, InletKind::Fjord] {
        let mut h = gpu_harness();
        let globe = &mut h.state_mut().globe;
        globe.world_km = km;
        globe.set_map(map.snapshot());
        globe.view = GlobeView::centered(lon, lat);
        globe.view.zoom = 4.0;
        globe.tool = Tool::Brush;
        globe.brush.mode = Mode::Coastline;
        globe.brush.set_inlet_kind(inlets);
        run_until_idle(&mut h);
        settle_rivers(&mut h);
        let samples = (0..=40)
            .map(|i| vale_app::globe::brush::Sample {
                dir: Some(lonlat_to_dir(lon, lat + f64::from(i) * 0.1 - 2.0)),
                flow: 0.5,
                radius: 30.0 / km,
            })
            .collect();
        let start = std::time::Instant::now();
        pen_line_of(&mut h, samples, |_| {});
        settle(&mut h);
        let stats = h.state().globe.stats.last().unwrap().clone();
        eprintln!(
            "{inlets:?}: stroke {:.0} ms, delay mean {:.1} ms, worst {:.1} ms, {} stamps",
            start.elapsed().as_secs_f64() * 1000.0,
            stats.delay_ms.mean(),
            stats.delay_ms.worst,
            stats.stamps_line(),
        );
    }
}

#[test]
fn the_brush_panel_has_the_floor_and_the_ceiling() {
    use egui::accesskit::Role;
    for mode in ["Raise", "Erode", "Warp", "Push"] {
        let mut h = harness();
        h.state_mut().globe.tool = Tool::Brush;
        h.run_steps(2);
        h.get_by_label(mode).click();
        h.run_steps(2);
        // The elevations that take no input.
        let off = |h: &Harness<'static, AppState>| {
            let values = h.query_all_by_role(Role::SpinButton);
            values.filter(|v| v.accesskit_node().is_disabled()).count()
        };
        // Both limits are off at the start.
        let brush = h.state().globe.brush;
        assert!(!brush.floor_on && !brush.ceiling_on, "{mode}");
        assert_eq!((brush.floor_m, brush.ceiling_m), (0.0, 1000.0), "{mode}");
        assert_eq!(brush.limits(), Limits::default(), "{mode}");
        assert_eq!(off(&h), 2, "{mode}");

        h.get_by_role_and_label(Role::CheckBox, "Floor").click();
        h.run_steps(2);
        let brush = h.state().globe.brush;
        assert!(brush.floor_on && !brush.ceiling_on, "{mode}");
        assert_eq!(off(&h), 1, "{mode}");
        h.get_by_role_and_label(Role::CheckBox, "Ceiling").click();
        h.run_steps(2);
        let brush = h.state().globe.brush;
        assert!(brush.floor_on && brush.ceiling_on, "{mode}");
        assert_eq!(off(&h), 0, "{mode}");
        let (floor, ceiling) = (
            Elevation::default().level(0.0),
            Elevation::default().level(1000.0),
        );
        assert_eq!(brush.limits(), Limits { floor, ceiling }, "{mode}");

        // A drag on the elevation of the ceiling changes it.
        let pos = {
            let values = h.query_all_by_role(Role::SpinButton);
            let mut value = values.filter(|v| v.accesskit_node().numeric_value() == Some(1000.0));
            value.next_back().unwrap().rect().center()
        };
        button(&mut h, egui::PointerButton::Primary, pos, true);
        h.step();
        for i in 1..=5 {
            let moved = pos + Vec2::new(8.0 * i as f32, 0.0);
            h.event(egui::Event::PointerMoved(moved));
            h.step();
        }
        let to = pos + Vec2::new(40.0, 0.0);
        button(&mut h, egui::PointerButton::Primary, to, false);
        h.run_steps(2);
        let brush = h.state().globe.brush;
        assert!(brush.ceiling_m > 1000.0, "{mode}: {}", brush.ceiling_m);
        assert_eq!(brush.floor_m, 0.0, "{mode}");
    }
}

#[test]
fn the_plus_button_of_the_ceiling_raises_it_by_one_step() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    h.get_by_label("Raise").click();
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Ceiling")
        .click();
    h.run_steps(2);
    let (min, max) = h.state().globe.brush.value_range;
    let step = 10f64.powf(((max - min) / 100.0).log10().floor());
    let before = h.state().globe.brush.ceiling_m;
    h.get_by_label("Increase Ceiling").click();
    h.run_steps(2);
    let after = h.state().globe.brush.ceiling_m;
    assert!(
        (after - (before + step)).abs() < 1e-9,
        "{before} {after} {step}"
    );
    h.get_by_label("Decrease Ceiling").click();
    h.run_steps(2);
    assert!((h.state().globe.brush.ceiling_m - before).abs() < 1e-9);
}

/// The level of each texel of the heightmap.
fn map_levels(map: &vale_terrain::Heightmap) -> Vec<u16> {
    let n = map.face_size();
    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    texels
        .map(|(face, x, y)| map.get(face, x as i64, y as i64))
        .collect()
}

#[test]
#[ignore = "gpu"]
fn weather_lowers_a_steep_hill_and_one_undo_puts_it_back() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    // A texel of this world is 614 m wide, so the limit of 10 degrees is
    // 108 m for each texel.
    h.state_mut().doc.set_radius_km(100.0);
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Weather;
    globe.brush.talus_deg = 10.0;
    globe.brush.size_points = 40.0;
    // A cone of 3,000 m with a side of 375 m for each texel.
    let top = lonlat_to_dir(0.0, 0.0);
    let n = globe.map.face_size();
    for face in 0..6 {
        for y in 0..n {
            for x in 0..n {
                let part = 1.0 - angle(globe.map.texel_dir(face, x, y), top) / 0.05;
                if part > 0.0 {
                    globe
                        .map
                        .set(face, x, y, Elevation::default().level(3000.0 * part));
                }
            }
        }
    }
    h.run_steps(2);
    let before = map_levels(&h.state().globe.map);
    let peak = h.state().globe.map.sample(top);
    let sum = |levels: &[u16]| levels.iter().map(|&l| i64::from(l)).sum::<i64>();

    mouse_stroke(&mut h);
    settle(&mut h);
    let globe = &h.state().globe;
    assert_eq!(globe.world_km, 100.0);
    let after = map_levels(&globe.map);
    let lowered = globe.map.sample(top);
    assert!(lowered + 200 < peak, "{lowered} from {peak}");
    let (down, up) = before
        .iter()
        .zip(&after)
        .fold((0, 0), |(down, up), (b, a)| {
            (down + usize::from(a < b), up + usize::from(a > b))
        });
    assert!(down > 50 && up > 50, "{down} down, {up} up");
    // The ground moves, and its amount stays.
    assert_eq!(sum(&after), sum(&before));
    assert_eq!(globe.stats.last().unwrap().id, 1);
    std::fs::create_dir_all("../../target/app").unwrap();
    let frame = h.render().unwrap();
    frame
        .save("../../target/app/test-weather-panel.png")
        .unwrap();

    assert!(h.state_mut().globe.undo());
    assert!(map_levels(&h.state().globe.map) == before);
    assert!(!h.state().globe.can_undo());
}

/// The elevation of a world with continents, in meters.
fn continents(d: V3) -> f64 {
    let wave = |a: f64, b: f64, c: f64, phase: f64| (a * d[0] + b * d[1] + c * d[2] + phase).sin();
    let broad = wave(2.1, 1.3, -0.7, 0.4) + 0.8 * wave(-1.2, 2.6, 1.9, 2.0);
    (1300.0 * broad + 1500.0 * hills(d, 6.0) - 300.0).max(-2500.0)
}

/// Writes images of both layouts with rivers, for a person to look at. The
/// last image is near a cube edge.
#[test]
#[ignore]
fn manual_screenshots_with_rivers() {
    use vale_app::ui::Layout;
    let _gpu = one_gpu_test();
    for (layout, size, zoom, name) in [
        (Layout::Plain, (1440.0, 900.0), 1.0, "rivers-desktop"),
        (Layout::Pad, (1194.0, 834.0), 1.0, "rivers-pad"),
        (Layout::Plain, (1440.0, 900.0), 6.0, "rivers-zoom"),
    ] {
        let mut state = state();
        state.set_layout(layout);
        state.globe.tool = Tool::Brush;
        state.globe.brush.mode = Mode::Carve;
        if zoom > 1.0 {
            state.globe.view = GlobeView::centered(45.0, 20.0);
            state.globe.view.zoom = zoom;
        }
        let map = &mut state.globe.map;
        let n = map.face_size();
        for face in 0..6 {
            for y in 0..n {
                for x in 0..n {
                    let meters = continents(map.texel_dir(face, x, y));
                    map.set(face, x, y, Elevation::default().level(meters));
                }
            }
        }
        let (img, state) = headless::ui_png(state, size, 1.0).unwrap();
        assert!(state.globe.channels().is_some_and(ChannelMap::has_rivers));
        save(&img, name);
    }
}

#[test]
#[ignore = "gpu"]
fn the_keyboard_shortcuts_undo_and_redo_a_stroke_of_each_mode() {
    use egui::{Key, Modifiers};
    use vale_terrain::{Elevation, Mode};
    let _gpu = one_gpu_test();
    let redo_keys = [
        (Modifiers::COMMAND | Modifiers::SHIFT, Key::Z),
        (Modifiers::COMMAND, Key::Y),
    ];
    let modes = [Mode::Raise, Mode::Lower, Mode::Smooth, Mode::Flatten];
    for (i, mode) in modes.into_iter().enumerate() {
        let mut h = gpu_harness();
        h.state_mut().globe.tool = Tool::Brush;
        h.state_mut().globe.brush.flatten_level = Some(Elevation::default().level(3000.0));
        h.run_steps(1);
        // A hill gives the smooth mode a slope.
        mouse_stroke(&mut h);
        settle(&mut h);
        h.state_mut().globe.brush.mode = mode;
        settle_canvas(&mut h);
        let under = place(&h, h.state().globe.rect.center());
        let before = (h.state().globe.map.sample(under), canvas_image(&mut h));
        mouse_stroke(&mut h);
        settle(&mut h);
        let after = (h.state().globe.map.sample(under), canvas_image(&mut h));
        assert_ne!(after.0, before.0, "{mode:?}");
        assert!(!h.state().globe.can_redo(), "{mode:?}");

        let check = |h: &mut Harness<'static, AppState>, want: &(u16, image::RgbaImage)| {
            assert_eq!(h.state().globe.map.sample(under), want.0, "{mode:?}");
            let image = canvas_image(h);
            assert!(image.as_raw() == want.1.as_raw(), "{mode:?}: the render");
        };
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.step();
        check(&mut h, &before);
        assert!(h.state().globe.can_undo() && h.state().globe.can_redo());
        let (modifiers, key) = redo_keys[i % 2];
        h.key_press_modifiers(modifiers, key);
        h.step();
        check(&mut h, &after);
        assert!(!h.state().globe.can_redo(), "{mode:?}");

        // Two steps go back to the empty world.
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.step();
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.step();
        assert!(!h.state().globe.can_undo(), "{mode:?}");
        assert_eq!(h.state().globe.map.allocated_tiles(), 0, "{mode:?}");
    }
}

#[test]
#[ignore = "gpu"]
fn a_shortcut_does_nothing_during_a_stroke() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    h.state_mut().globe.tool = Tool::Brush;
    let c = mouse_stroke(&mut h);
    settle(&mut h);
    let under = place(&h, c);
    let painted = h.state().globe.map.sample(under);
    button(&mut h, egui::PointerButton::Primary, c, true);
    h.step();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.step();
    assert!(h.state().globe.busy());
    button(&mut h, egui::PointerButton::Primary, c, false);
    settle(&mut h);
    assert!(h.state().globe.map.sample(under) >= painted);
    assert!(!h.state().globe.can_redo());
}

/// Puts an island with small hills at longitude 0 and latitude 0, in the
/// middle of face 0. The coast is about `radius` radians from the middle.
fn set_small_island(map: &mut vale_terrain::Heightmap, radius: f64) {
    let center = lonlat_to_dir(0.0, 0.0);
    let n = map.face_size();
    // The sea floor is at the base level from 1.4 times the radius.
    let half = ((1.4 * radius / std::f64::consts::FRAC_PI_2 * n as f64) as usize).min(n / 2);
    for y in n / 2 - half..n / 2 + half {
        for x in n / 2 - half..n / 2 + half {
            let d = map.texel_dir(0, x, y);
            let slope = 1.0 - angle(d, center) / radius;
            let cone = 2600.0 * slope * if slope < 0.0 { 4.0 } else { 1.0 };
            let meters = cone + 900.0 * hills(d, 5.0 / radius);
            if meters > -2500.0 {
                map.set(0, x, y, Elevation::default().level(meters));
            }
        }
    }
}

/// The part of the ground in the middle of the window that is nearer to a
/// river than one channel texel of the channel map. The first number is for
/// the rivers of the window, and the second number is for the rivers of the
/// channel map. Each part goes up with the length of the rivers on that
/// ground.
fn river_parts(globe: &vale_app::globe::Globe) -> (f64, f64) {
    let (window, channels) = (globe.window().unwrap(), globe.channels().unwrap());
    let w = window.window();
    // The size of a channel texel of the map in channel texels of the window.
    let scale = (2 * w.face_size) as f64 / (channels.size() * w.cell) as f64;
    let (mut fine, mut coarse, mut all) = (0, 0, 0);
    for v in (64..window.size() - 64).step_by(2) {
        for u in (64..window.size() - 64).step_by(2) {
            all += 1;
            let [distance, flow] = window.texel(u, v);
            fine += usize::from(flow > 0 && f64::from(distance) <= 32.0 * scale);
            let d = w.dir((u as f64 + 0.5) / 2.0, (v as f64 + 0.5) / 2.0);
            let (distance, flow) = channels.at(d);
            coarse += usize::from(flow > 0 && distance <= 1.0);
        }
    }
    (fine as f64 / all as f64, coarse as f64 / all as f64)
}

/// A harness with the small island in the middle of the view. With a face
/// size of 1024 at least, a near view has a window of small rivers.
fn island_harness(face_size: usize, radius: f64, zoom: f64) -> Harness<'static, AppState> {
    let mut state = state();
    state.globe.set_face_size(face_size);
    add_height(&mut state);
    let globe = &mut state.globe;
    globe.preview.graticule = false;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.view.zoom = zoom;
    set_small_island(&mut globe.map, radius);
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (640.0, 480.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(3);
    h
}

#[test]
#[ignore = "gpu"]
fn zooming_in_gives_finer_rivers() {
    let _gpu = one_gpu_test();
    let mut h = island_harness(1024, 0.35, 8.0);
    let globe = &h.state().globe;
    let window = globe.window().expect("a near view has a window");
    assert_eq!(window.window().cell, 1);
    assert!(window.has_rivers());
    // The window has more length of rivers on the same ground.
    let (fine, coarse) = river_parts(globe);
    assert!(coarse > 0.0 && fine > 1.5 * coarse, "{fine} and {coarse}");
    let img = canvas_image(&mut h);
    save(&img, "rivers-near");
    let count = river_pixels(&h, &img);
    assert!(count > 300, "{count}");
}

#[test]
#[ignore = "gpu"]
fn a_far_view_draws_the_global_rivers() {
    let _gpu = one_gpu_test();
    let mut h = island_harness(1024, 0.35, 1.0);
    assert!(h.state().globe.window().is_none());
    assert!(h.state().globe.channels().unwrap().has_rivers());
    let img = canvas_image(&mut h);
    let count = river_pixels(&h, &img);
    assert!(count > 50, "{count}");

    // The window goes away when the view goes back.
    h.state_mut().globe.view.zoom = 8.0;
    h.run_steps(2);
    assert!(h.state().globe.window().is_some());
    h.state_mut().globe.view.zoom = 1.0;
    h.run_steps(2);
    assert!(h.state().globe.window().is_none());
    let img = canvas_image(&mut h);
    assert_eq!(river_pixels(&h, &img), count);
}

/// The cut of the channels of the brush on the map of `h`, with a depth of 0.
fn channel_cut(h: &Harness<'static, AppState>) -> ChannelCut {
    let globe = &h.state().globe;
    ChannelCut {
        shape: globe.brush.channel_shape(6371.0),
        depth: 0.0,
        texel: std::f64::consts::FRAC_PI_2 / globe.map.face_size() as f64,
    }
}

/// The channel lines of the app at one time: the lines of the window and
/// its place, and the lines of the whole map.
struct Rivers {
    window: Option<(vale_terrain::Window, vale_terrain::ChannelLines)>,
    global: Option<vale_terrain::ChannelLines>,
}

impl Rivers {
    fn of(h: &Harness<'static, AppState>) -> Rivers {
        let globe = &h.state().globe;
        Rivers {
            window: globe.window().map(|w| (w.window(), w.lines().clone())),
            global: globe.channels().map(|c| c.lines().clone()),
        }
    }

    /// How far a texel is past the outer edge of the floodplain of the
    /// nearest channel, in texels. The channels of the window come first, as
    /// in the Carve mode. `None`: no channel is near.
    fn past_floodplain(
        &self,
        map: &vale_terrain::Heightmap,
        cut: &ChannelCut,
        (face, x, y): (usize, usize, usize),
    ) -> Option<f64> {
        let p = map.texel_dir(face, x, y);
        let past = |curves: &mut dyn Iterator<Item = &vale_terrain::ChannelCurve>| {
            curves
                .map(|curve| cut.past_edge(curve, p) / cut.texel)
                .reduce(f64::min)
        };
        let in_window = self.window.as_ref().and_then(|(window, lines)| {
            let (u, v) = if window.face == face {
                window.channel_of_texel(x as i64, y as i64)
            } else {
                window.channel_of_dir(p)?
            };
            if !window.covers(u, v) {
                return None;
            }
            let bin = lines.window_bin(0.5 * (u + 0.5), 0.5 * (v + 0.5))?;
            Some(past(&mut lines.near(bin)))
        });
        in_window.unwrap_or_else(|| {
            let lines = self.global.as_ref()?;
            let bin = lines.texel_bin(face, x, y, map.face_size())?;
            past(&mut lines.near(bin))
        })
    }
}

#[test]
#[ignore = "gpu"]
fn carve_in_a_near_view_changes_only_the_ground_near_the_rivers() {
    const N: usize = 2048;
    let _gpu = one_gpu_test();
    let mut h = island_harness(N, 0.2, 14.0);
    let globe = &mut h.state_mut().globe;
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Carve;
    globe.brush.size_points = 80.0;
    globe.brush.strength_m = 3000.0;
    h.run_steps(2);

    // The texels of face 0 around the stroke.
    let texels = || (N / 4..3 * N / 4).flat_map(|y| (N / 4..3 * N / 4).map(move |x| (x, y)));
    let levels = |map: &vale_terrain::Heightmap| -> Vec<u16> {
        texels()
            .map(|(x, y)| map.get(0, x as i64, y as i64))
            .collect()
    };
    let map = &h.state().globe.map;
    let before = levels(map);
    let w = h.state().globe.window().unwrap().window();
    assert_eq!(w.cell, 1);
    // The window of the app has the rivers of the heightmap.
    let flow = FlowMap::new(&CoarseHeights::new(map));
    let window = window_channels(&WindowHeights::new(map, w), &flow, 6371.0);
    assert!(window.bytes() == h.state().globe.window().unwrap().bytes());
    // The rivers of the cut. A stroke changes the rivers.
    let rivers = Rivers::of(&h);

    mouse_stroke(&mut h);
    settle(&mut h);
    let map = &h.state().globe.map;
    let after = levels(map);
    let cut = channel_cut(&h);
    let mut changed = 0;
    for (i, (x, y)) in texels().enumerate() {
        let (old, new) = (before[i], after[i]);
        if new == old {
            continue;
        }
        assert!(new < old, "{new} over {old}");
        // The cut changes nothing past one texel beyond the floodplain. The
        // GPU texel centers can differ a little from the CPU ones.
        let past = rivers.past_floodplain(map, &cut, (0, x, y));
        let past = past.expect("a channel is near");
        assert!(past <= 1.1, "{past} texels past the floodplain at {x} {y}");
        changed += 1;
    }
    assert!(changed > 100, "{changed}");
}

#[test]
#[ignore = "gpu"]
fn carve_in_a_far_view_changes_only_the_ground_near_the_rivers() {
    const N: usize = 1024;
    let _gpu = one_gpu_test();
    let mut h = island_harness(N, 0.35, 1.0);
    let globe = &mut h.state_mut().globe;
    // A far view has no window, so the brush cuts along the rivers of the
    // coarse copy.
    assert!(globe.window().is_none());
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Carve;
    globe.brush.size_points = 80.0;
    globe.brush.strength_m = 3000.0;
    h.run_steps(2);
    let before = all_levels(&h);
    let rivers = Rivers::of(&h);

    let c = mouse_stroke(&mut h);
    settle(&mut h);
    let after = all_levels(&h);
    let cut = channel_cut(&h);
    let (a, b) = (
        place(&h, c - Vec2::new(40.0, 0.0)),
        place(&h, c + Vec2::new(40.0, 0.0)),
    );
    let radius = h.state().globe.brush.radius(h.state().globe.radius());
    let map = &h.state().globe.map;
    let (mut changed, mut bed, mut kept) = (0, 0, 0);
    for (i, (&old, &new)) in before.iter().zip(&after).enumerate() {
        let (face, x, y) = (i / (N * N), i % N, i / N % N);
        if new == old {
            // The land under the middle of the brush and past the floodplains
            // stays.
            let d = map.texel_dir(face, x, y);
            let under = (0..=8).any(|k| angle(d, slerp(a, b, f64::from(k) / 8.0)) < 0.5 * radius);
            if under && old > Elevation::default().level(0.0) {
                let past = rivers.past_floodplain(map, &cut, (face, x, y));
                kept += usize::from(past.is_none_or(|past| past > 2.0));
            }
            continue;
        }
        let past = rivers.past_floodplain(map, &cut, (face, x, y));
        assert!(new < old, "{new} over {old}");
        let past = past.expect("a channel is near");
        assert!(
            past <= 1.1,
            "{past} texels past the floodplain at {face} {x} {y}"
        );
        changed += 1;
        bed += usize::from(new + 100 < old);
    }
    assert!(changed > 100 && bed > 20, "{changed} {bed}");
    assert!(kept > 1000, "{kept}");
}

/// A harness with the island in the middle of a far view, and the erode
/// brush.
fn erode_harness() -> Harness<'static, AppState> {
    let mut h = gpu_harness();
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.preview.graticule = false;
    set_island(&mut globe.map);
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Erode;
    globe.brush.size_points = 80.0;
    // The sediment raises cells, and most erode tests look for drops only.
    globe.brush.deposition = 0.0;
    h.run_steps(2);
    h
}

/// The level of each texel of the heightmap.
fn all_levels(h: &Harness<'static, AppState>) -> Vec<u16> {
    let map = &h.state().globe.map;
    let n = map.face_size();
    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    texels
        .map(|(face, x, y)| map.get(face, x as i64, y as i64))
        .collect()
}

/// The sum of the levels that the ground went down.
fn lowered(before: &[u16], after: &[u16]) -> u64 {
    let drops = before.iter().zip(after).map(|(&old, &new)| {
        assert!(new <= old, "{new} over {old}");
        u64::from(old - new)
    });
    drops.sum()
}

/// Holds the primary mouse button at one place for a number of frames. The
/// mouse does not move.
fn hold(h: &mut Harness<'static, AppState>, pos: Pos2, frames: usize) {
    button(h, egui::PointerButton::Primary, pos, true);
    h.run_steps(frames);
    button(h, egui::PointerButton::Primary, pos, false);
    h.step();
    settle(h);
}

#[test]
#[ignore = "gpu"]
fn a_held_erode_brush_repeats_the_step() {
    let _gpu = one_gpu_test();
    let mut h = erode_harness();
    let before = all_levels(&h);
    let pos = h.state().globe.rect.center() + Vec2::new(60.0, 20.0);

    hold(&mut h, pos, 5);
    let short = lowered(&before, &all_levels(&h));
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);

    hold(&mut h, pos, 20);
    let long = lowered(&before, &all_levels(&h));
    assert!(short > 0, "{short}");
    assert!(long > 2 * short, "{long} after {short}");
}

#[test]
#[ignore = "gpu"]
fn erode_in_a_far_view_lowers_the_land_and_the_sea_floor() {
    let _gpu = one_gpu_test();
    let mut h = erode_harness();
    save(&canvas_image(&mut h), "erode-before");
    let before = all_levels(&h);
    // A far view has no window, so the cells are the cells of the global map.
    assert!(h.state().globe.window().is_none());

    // The stroke goes from the land to the sea.
    let c = h.state().globe.rect.center();
    let reach = 0.88 * h.state().globe.radius() as f32;
    let (from, to) = (c, c + Vec2::new(reach, 0.0));
    assert!(h.state().globe.map.sample(place(&h, to)) < Elevation::default().level(0.0));
    button(&mut h, egui::PointerButton::Primary, from, true);
    h.step();
    for i in 1..=40 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 40.0)));
        h.step();
    }
    button(&mut h, egui::PointerButton::Primary, to, false);
    h.step();
    settle(&mut h);
    save(&canvas_image(&mut h), "erode-after");

    let after = all_levels(&h);
    let sea = Elevation::default().level(0.0);
    let map = &h.state().globe.map;
    let n = map.face_size();
    let radius = h.state().globe.brush.radius(h.state().globe.radius());
    let (a, b) = (place(&h, from), place(&h, to));
    let (mut cut, mut deep, mut drowned, mut sea_floor) = (0, 0, 0, 0);
    for (i, (&old, &new)) in before.iter().zip(&after).enumerate() {
        assert!(new <= old, "{new} over {old}");
        drowned += usize::from(old >= sea && new < sea);
        sea_floor += usize::from(old < sea && new < old);
        if new == old {
            continue;
        }
        // The texel is under the brush at one place of the stroke, or one
        // cell and a half from it.
        let d = map.texel_dir(i / (n * n), i % n, i / n % n);
        let near = (0..=40).any(|k| {
            let at = vale_app::globe::brush::slerp(a, b, f64::from(k) / 40.0);
            angle(d, at) < radius + 0.02
        });
        assert!(near, "far from the stroke");
        cut += 1;
        deep += usize::from(new + 100 < old);
    }
    assert!(cut > 5000, "{cut}");
    assert!(deep > 2000, "{deep}");
    // The coast moves, and the sea floor goes down.
    assert!(drowned > 100 && sea_floor > 1000, "{drowned} {sea_floor}");
    // Some land is left.
    let land = |levels: &[u16]| levels.iter().filter(|&&level| level > sea + 200).count();
    assert!(land(&after) * 10 > land(&before) * 9);
}

/// Paints an erode stroke from the land of the island to the sea.
fn erode_to_the_sea(h: &mut Harness<'static, AppState>) {
    let c = h.state().globe.rect.center();
    let reach = 0.88 * h.state().globe.radius() as f32;
    let (from, to) = (c, c + Vec2::new(reach, 0.0));
    button(h, egui::PointerButton::Primary, from, true);
    h.step();
    for i in 1..=40 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 40.0)));
        h.step();
    }
    button(h, egui::PointerButton::Primary, to, false);
    h.step();
    settle(h);
}

#[test]
#[ignore = "gpu"]
fn an_erode_stroke_with_a_floor_keeps_the_land_above_the_sea() {
    let _gpu = one_gpu_test();
    let mut h = erode_harness();
    let before = all_levels(&h);
    let sea = Elevation::default().level(0.0);

    // Without the floor, the stroke moves land below the sea and lowers
    // the sea floor.
    erode_to_the_sea(&mut h);
    let free = all_levels(&h);
    let pairs = || before.iter().zip(&free);
    let drowned = pairs().filter(|&(&old, &new)| old > sea && new < sea);
    let sea_floor = pairs().filter(|&(&old, &new)| old <= sea && new < old);
    let (drowned, sea_floor) = (drowned.count(), sea_floor.count());
    assert!(drowned > 100 && sea_floor > 1000, "{drowned} {sea_floor}");
    undo_stroke(&mut h, &before);

    let brush = &mut h.state_mut().globe.brush;
    (brush.floor_on, brush.floor_m) = (true, 0.0);
    assert_eq!(brush.limits().floor, sea);
    erode_to_the_sea(&mut h);
    let after = all_levels(&h);
    let (mut cut, mut at_floor) = (0, 0);
    for (&old, &new) in before.iter().zip(&after) {
        assert!(new <= old, "{new} over {old}");
        // Land stays at the floor or above it, and the sea floor stays.
        assert!(new >= old.min(sea), "{new} from {old}");
        cut += usize::from(new < old);
        at_floor += usize::from(old > sea && new == sea);
    }
    assert!(cut > 5000, "{cut}");
    assert!(at_floor > 20, "{at_floor}");
}

#[test]
#[ignore = "gpu"]
fn erode_in_a_near_view_works_on_the_cells_of_the_window() {
    const N: usize = 2048;
    let _gpu = one_gpu_test();
    let mut h = island_harness(N, 0.2, 14.0);
    let globe = &mut h.state_mut().globe;
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Erode;
    globe.brush.size_points = 80.0;
    globe.brush.strength_m = 3000.0;
    globe.brush.deposition = 0.0;
    h.run_steps(2);
    let w = h.state().globe.window().unwrap().window();
    assert_eq!(w.cell, 1);
    // A cell of the global map is this number of texels wide.
    let cell = N / CoarseHeights::size_for(N);
    assert_eq!(cell, 4);

    // The texels of face 0 around the stroke.
    let texels = || (N / 4..3 * N / 4).flat_map(|y| (N / 4..3 * N / 4).map(move |x| (x, y)));
    let levels = |map: &vale_terrain::Heightmap| -> Vec<i64> {
        texels()
            .map(|(x, y)| i64::from(map.get(0, x as i64, y as i64)))
            .collect()
    };
    let before = levels(&h.state().globe.map);
    let c = h.state().globe.rect.center();
    hold(&mut h, c, 20);
    let after = levels(&h.state().globe.map);

    let side = N / 2;
    let drop = |x: usize, y: usize| before[y * side + x] - after[y * side + x];
    let (mut cut, mut bends) = (0, 0);
    for (i, (x, y)) in texels().enumerate() {
        assert!(after[i] <= before[i]);
        cut += usize::from(after[i] < before[i]);
        // These 3 texels are between the centers of 2 cells of the global
        // map. The drops of the global cells give them drops on a straight
        // line.
        let (x, y) = (x - N / 4, y - N / 4);
        if x % cell == 3 && y % cell == 3 && x + 1 < side {
            let bend = drop(x - 1, y) - 2 * drop(x, y) + drop(x + 1, y);
            bends += usize::from(bend.abs() > 8);
        }
    }
    assert!(cut > 1000, "{cut}");
    assert!(bends > 50, "{bends}");
}

#[test]
#[ignore = "gpu"]
fn painting_does_not_wait_for_an_erode_step() {
    const N: usize = 2048;
    let _gpu = one_gpu_test();
    let mut h = island_harness(N, 0.35, 1.0);
    let globe = &mut h.state_mut().globe;
    globe.set_rivers_sync(false);
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Erode;
    h.step();
    settle_rivers(&mut h);
    let c = h.state().globe.rect.center() + Vec2::new(20.0, 0.0);
    let under = place(&h, c);
    let level = h.state().globe.map.sample(under);

    button(&mut h, egui::PointerButton::Primary, c, true);
    h.step();
    // The frame is complete, and the step of its pen sample is not.
    assert!(h.state().globe.erode_pending());
    button(&mut h, egui::PointerButton::Primary, c, false);
    // The stroke ends after its last step.
    let mut frames = 0;
    while h.state().globe.busy() {
        h.step();
        frames += 1;
        assert!(frames < 4000, "the stroke did not end");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(frames > 0, "{frames}");
    let globe = &h.state().globe;
    assert!(!globe.erode_pending());
    assert!(globe.map.sample(under) < level);
    assert!(globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn one_undo_puts_back_the_ground_from_before_an_erode_stroke() {
    let _gpu = one_gpu_test();
    let mut h = erode_harness();
    // The stroke drops sediment, and its water branches.
    let brush = &mut h.state_mut().globe.brush;
    (brush.deposition, brush.branching) = (0.5, 0.5);
    let before = (all_levels(&h), canvas_image(&mut h));
    let c = h.state().globe.rect.center();
    hold(&mut h, c + Vec2::new(40.0, 0.0), 30);
    let eroded = (all_levels(&h), canvas_image(&mut h));
    // Each of the 30 frames made one step. The sediment raises some cells.
    let moved = before.0.iter().zip(&eroded.0);
    let moved: u64 = moved.map(|(&a, &b)| u64::from(a.abs_diff(b))).sum();
    assert!(moved > 100_000, "{moved}");
    assert_eq!(h.state().globe.stats.last().unwrap().mode, Mode::Erode);
    assert!(eroded.1.as_raw() != before.1.as_raw());

    assert!(h.state_mut().globe.undo());
    assert!(all_levels(&h) == before.0);
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == before.1.as_raw(), "the render");

    assert!(h.state_mut().globe.redo());
    assert!(all_levels(&h) == eroded.0);
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == eroded.1.as_raw(), "the render");
}

/// Holds the erode brush of this size at the middle of the view for 3
/// frames. Returns the cell of the window of the brush of the stroke, in
/// texels, or `None` for a stroke on the cells of the view.
fn erode_cell(h: &mut Harness<'static, AppState>, size_points: f32) -> Option<usize> {
    h.state_mut().globe.brush.size_points = size_points;
    h.step();
    let globe = &h.state().globe;
    let c = globe.rect.center();
    let (view, n) = (globe.window().map(|w| w.window()), globe.map.face_size());
    let radius = globe.brush.radius(globe.radius());
    let rule = vale_app::globe::erode::erode_window(view, place(h, c), radius, n);
    let before = h.state().globe.map.sample(place(h, c));

    button(h, egui::PointerButton::Primary, c, true);
    h.run_steps(3);
    let window = h.state().globe.erode_window();
    button(h, egui::PointerButton::Primary, c, false);
    h.step();
    settle(h);
    assert!(h.state().globe.erode_window().is_none());
    assert!(h.state().globe.map.sample(place(h, c)) < before);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);

    let cell = window.map(|window| window.cell);
    assert_eq!(cell, rule.map(|window| window.cell));
    if let Some(window) = window {
        // The pen is at the middle of the window.
        let (u, v) = window.place(place(h, c)).unwrap();
        let half = window.cells as f64 / 2.0;
        assert!((u - half).abs() < 1.0 && (v - half).abs() < 1.0, "{u} {v}");
    }
    cell
}

#[test]
#[ignore = "gpu"]
fn a_small_erode_brush_works_on_the_cells_of_the_window_of_the_brush() {
    const N: usize = 2048;
    let _gpu = one_gpu_test();
    // A cell of the global map is 4 texels wide.
    assert_eq!(N / CoarseHeights::size_for(N), 4);
    for (zoom, view_cell) in [(1.0, 4), (7.0, 2)] {
        let mut h = island_harness(N, 0.35, zoom);
        let globe = &mut h.state_mut().globe;
        globe.tool = Tool::Brush;
        choose_mode(&mut h, Mode::Erode);
        h.state_mut().globe.brush.strength_m = 3000.0;
        h.run_steps(2);
        let globe = &h.state().globe;
        let view = globe.window().map(|w| w.window());
        assert_eq!(view.map_or(4, |view| view.cell), view_cell);
        // The radius of a brush of one point, in cells of the view.
        let texel = std::f64::consts::FRAC_PI_2 / N as f64;
        let cells = |size_points: f32| {
            let globe = &h.state().globe;
            let mut brush = globe.brush;
            brush.size_points = size_points;
            brush.radius(globe.radius()) / (texel * view_cell as f64)
        };
        // The window of the brush has 32 of its cells in the radius.
        let (small, large) = ((24.0 / cells(1.0)) as f32, (40.0 / cells(1.0)) as f32);
        assert!(cells(small) < 32.0 && cells(large) > 32.0);

        let cell = erode_cell(&mut h, small).expect("the window of the brush");
        assert!(cell < view_cell, "{cell}");
        assert_eq!(erode_cell(&mut h, large), None);
    }
}

#[test]
#[ignore = "gpu"]
fn one_undo_puts_back_the_ground_from_before_a_stroke_on_the_window_of_the_brush() {
    const N: usize = 2048;
    let _gpu = one_gpu_test();
    let mut h = island_harness(N, 0.35, 1.0);
    let globe = &mut h.state_mut().globe;
    globe.tool = Tool::Brush;
    choose_mode(&mut h, Mode::Erode);
    let brush = &mut h.state_mut().globe.brush;
    brush.size_points = 6.0;
    brush.strength_m = 3000.0;
    h.run_steps(2);
    let rivers =
        |h: &Harness<'static, AppState>| h.state().globe.channels().unwrap().bytes().to_vec();
    let before = (all_levels(&h), rivers(&h));

    // The stroke goes over the land of the island.
    let c = h.state().globe.rect.center();
    let (from, to) = (c - Vec2::new(30.0, 10.0), c + Vec2::new(30.0, 10.0));
    button(&mut h, egui::PointerButton::Primary, from, true);
    h.step();
    for i in 1..=30 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 30.0)));
        h.step();
        let window = h
            .state()
            .globe
            .erode_window()
            .expect("the window of the brush");
        assert!(window.cell < 4);
    }
    button(&mut h, egui::PointerButton::Primary, to, false);
    h.step();
    settle(&mut h);
    let eroded = (all_levels(&h), rivers(&h));
    assert!(lowered(&before.0, &eroded.0) > 10_000);
    // The rivers of the view follow the new ground.
    assert!(eroded.1 != before.1);

    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before.0);
    assert!(rivers(&h) == before.1);
    assert!(!h.state().globe.can_undo());

    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == eroded.0);
    assert!(rivers(&h) == eroded.1);
}

#[test]
#[ignore = "gpu"]
fn the_river_width_slider_changes_the_lines() {
    let _gpu = one_gpu_test();
    let mut h = island_harness(1024, 0.35, 8.0);
    h.state_mut().globe.preview.panel = true;
    h.run_steps(2);
    assert!(h.query_all_by_label("River width").next().is_some());
    let state_of = |h: &Harness<'static, AppState>| {
        let globe = &h.state().globe;
        let n = globe.map.face_size() as i64;
        let levels: Vec<u16> = (0..n * n).map(|i| globe.map.get(0, i % n, i / n)).collect();
        let channels = globe.channels().unwrap().bytes().to_vec();
        (levels, channels, globe.window().unwrap().bytes().to_vec())
    };
    let before = state_of(&h);
    let img = canvas_image(&mut h);
    let thin = river_pixels(&h, &img);
    h.state_mut().globe.preview.river_width = 3.0;
    let img = canvas_image(&mut h);
    let wide = river_pixels(&h, &img);
    assert!(thin > 100 && wide > thin * 3 / 2, "{thin} and {wide}");
    assert!(state_of(&h) == before);
}

#[test]
#[ignore = "gpu"]
fn the_river_sliders_make_thin_and_clear_lines() {
    let _gpu = one_gpu_test();
    let mut h = island_harness(1024, 0.35, 8.0);
    h.state_mut().globe.preview.panel = true;
    h.run_steps(2);
    assert!(h.query_all_by_label("River opacity").next().is_some());
    let img = canvas_image(&mut h);
    let normal = river_pixels(&h, &img);
    h.state_mut().globe.preview.river_width = 0.05;
    let img = canvas_image(&mut h);
    let thin = river_pixels(&h, &img);
    assert!(normal > 100 && thin * 3 / 2 < normal, "{thin} and {normal}");
    h.state_mut().globe.preview.river_opacity = 0.0;
    let img = canvas_image(&mut h);
    assert_eq!(river_pixels(&h, &img), 0);
}

/// A drag of the primary mouse button from one place to another.
fn mouse_drag(h: &mut Harness<'static, AppState>, from: Pos2, to: Pos2) {
    button(h, egui::PointerButton::Primary, from, true);
    h.step();
    for i in 1..=8 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 8.0)));
        h.step();
    }
    button(h, egui::PointerButton::Primary, to, false);
    h.step();
    settle(h);
}

/// Writes images of a near view with the window of small rivers, for a
/// person to look at.
#[test]
#[ignore]
fn manual_screenshots_with_a_river_window() {
    let _gpu = one_gpu_test();
    let mut state = state();
    let globe = &mut state.globe;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.view.zoom = 7.0;
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Carve;
    globe.brush.strength_m = 3000.0;
    globe.debug = true;
    set_small_island(&mut globe.map, 0.6);
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (1440.0, 900.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(3);
    assert!(h.state().globe.window().is_some());
    let shot = |h: &mut Harness<'static, AppState>, name: &str| {
        h.remove_cursor();
        h.run_steps(2);
        save(&h.render().unwrap(), name);
    };
    shot(&mut h, "rivers-window");
    h.state_mut().globe.preview.river_width = 3.0;
    shot(&mut h, "rivers-window-wide");
    h.state_mut().globe.preview.river_width = 1.0;

    let c = h.state().globe.rect.center();
    for (from, to) in [
        (Vec2::new(-300.0, -200.0), Vec2::new(250.0, -120.0)),
        (Vec2::new(-250.0, 0.0), Vec2::new(300.0, 60.0)),
        (Vec2::new(-200.0, 220.0), Vec2::new(200.0, 150.0)),
    ] {
        mouse_drag(&mut h, c + from, c + to);
    }
    shot(&mut h, "rivers-window-carved");

    // The view moves, and the frame comes before the next window. The frame
    // shows the window of the view before, and the channel map around it.
    h.state_mut().globe.set_rivers_sync(false);
    h.state_mut().globe.view = GlobeView::centered(22.0, 0.0);
    h.state_mut().globe.view.zoom = 7.0;
    h.step();
    assert!(h.state().globe.rivers_pending());
    save(&h.render().unwrap(), "rivers-window-replaced");
}

#[test]
fn the_brush_panel_has_the_uplift_mode_and_its_two_sliders() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert_eq!(h.query_all_by_label("Uplift").count(), 1);
    assert!(h.query_all_by_label("Erosion").next().is_none());
    assert!(h.query_all_by_label("Strength").next().is_some());
    h.get_by_label("Uplift").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Uplift);
    // The mode and the slider of the rate of the uplift.
    assert!(h.query_all_by_label("Uplift").count() > 1);
    assert!(h.query_all_by_label("Strength").next().is_none());
    assert!(h.query_all_by_label("Erosion").next().is_some());
    assert_eq!(h.state().globe.brush.erosion, 0.5);
}

/// Sets the slider or the stepper with this label to `value`, as a screen
/// reader does.
fn set_slider(h: &mut Harness<'static, AppState>, label: &str, value: f64) {
    use egui::accesskit::{Action, ActionData, ActionRequest, Role};
    let node = match h.query_by_role_and_label(Role::Slider, label) {
        Some(node) => node,
        None => h.get_by_role_and_label(Role::SpinButton, label),
    };
    let (target_node, target_tree) = node.accesskit_node().locate();
    h.event(egui::Event::AccessKitActionRequest(ActionRequest {
        action: Action::SetValue,
        target_node,
        target_tree,
        data: Some(ActionData::NumericValue(value)),
    }));
    h.run_steps(2);
}

#[test]
fn the_brush_panel_has_the_branching_of_the_erode_and_uplift_modes() {
    for mode in ["Raise", "Erode", "Uplift", "Range", "Basin", "Margin"] {
        let mut h = harness();
        h.state_mut().globe.tool = Tool::Brush;
        h.run_steps(2);
        h.get_by_label(mode).click();
        h.run_steps(2);
        let shown = matches!(mode, "Erode" | "Uplift" | "Basin" | "Margin");
        let found = h.query_all_by_label("Branching").next().is_some();
        assert_eq!(found, shown, "{mode}");
        if mode == "Basin" {
            // The Basin mode has its own branching.
            assert_eq!(h.state().globe.brush.basin_branching, 0.0);
            set_slider(&mut h, "Branching", 20.0);
            let brush = &h.state().globe.brush;
            assert!((brush.basin_branching - 0.2).abs() < 1e-9);
            assert_eq!(brush.branching, 0.5);
        } else if shown {
            assert_eq!(h.state().globe.brush.branching, 0.5, "{mode}");
            set_slider(&mut h, "Branching", 20.0);
            assert!(
                (h.state().globe.brush.branching - 0.2).abs() < 1e-9,
                "{mode}"
            );
        }
    }
}

#[test]
fn the_brush_panel_has_the_deposition_of_the_erode_mode() {
    for mode in ["Raise", "Erode", "Uplift", "Range", "Margin"] {
        let mut h = harness();
        h.state_mut().globe.tool = Tool::Brush;
        h.run_steps(2);
        h.get_by_label(mode).click();
        h.run_steps(2);
        let shown = mode == "Erode";
        let found = h.query_all_by_label("Deposition").next().is_some();
        assert_eq!(found, shown, "{mode}");
        if shown {
            assert_eq!(h.state().globe.brush.deposition, 0.0, "{mode}");
            set_slider(&mut h, "Deposition", 0.2);
            let brush = &h.state().globe.brush;
            assert!((brush.deposition - 0.2).abs() < 1e-9, "{mode}");
            assert_eq!(brush.basin_deposition, 1.0, "{mode}");
        }
    }
}

#[test]
fn the_brush_panel_has_the_wind_and_the_rain_shadow_of_the_erode_and_uplift_modes() {
    for mode in ["Raise", "Erode", "Uplift", "Warp"] {
        let mut h = harness();
        h.state_mut().globe.tool = Tool::Brush;
        h.run_steps(2);
        h.get_by_label(mode).click();
        h.run_steps(2);
        let shown = matches!(mode, "Erode" | "Uplift");
        for label in ["Wind", "Rain shadow"] {
            let found = h.query_all_by_label(label).next().is_some();
            assert_eq!(found, shown, "{mode} {label}");
        }
        if !shown {
            continue;
        }
        // The sliders set the wind and the rain shadow of the world.
        let rain = Rain {
            wind: 270.0,
            shadow: 0.0,
        };
        assert_eq!(h.state().globe.world_rain, rain, "{mode}");
        set_slider(&mut h, "Wind", 45.0);
        set_slider(&mut h, "Rain shadow", 60.0);
        let world = &h.state().doc.project.world;
        assert_eq!((world.wind_deg, world.rain_shadow), (45.0, 0.6), "{mode}");
        let rain = Rain {
            wind: 45.0,
            shadow: 0.6,
        };
        assert_eq!(h.state().globe.world_rain, rain, "{mode}");
    }
}

/// A harness with the empty world in a far view, and the uplift brush.
fn uplift_harness() -> Harness<'static, AppState> {
    let mut h = gpu_harness();
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.preview.graticule = false;
    globe.tool = Tool::Brush;
    choose_mode(&mut h, Mode::Uplift);
    let brush = &mut h.state_mut().globe.brush;
    brush.size_points = 40.0;
    brush.strength_m = 3000.0;
    brush.deposition = 0.0;
    h.run_steps(2);
    h
}

/// The two ends of the stroke of the uplift tests.
fn uplift_ends(h: &Harness<'static, AppState>) -> (Pos2, Pos2) {
    let c = h.state().globe.rect.center();
    (c - Vec2::new(90.0, 20.0), c + Vec2::new(90.0, 20.0))
}

/// Presses the primary mouse button and moves it along the first part of the
/// stroke of the uplift tests. The button stays down.
fn uplift_part(h: &mut Harness<'static, AppState>, moves: usize) {
    // The width of the brush panel follows the mode, and the canvas follows
    // the panel.
    h.run_steps(2);
    let (from, to) = uplift_ends(h);
    button(h, egui::PointerButton::Primary, from, true);
    h.step();
    for i in 1..=moves {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 24.0)));
        h.step();
    }
}

/// The frame with the pointer, cut to the canvas of the globe. The pointer
/// stays where it is, so a stroke continues.
fn canvas_with_pointer(h: &mut Harness<'static, AppState>) -> image::RgbaImage {
    let rect = h.state().globe.rect;
    let (x, y) = (rect.min.x.ceil() as u32, rect.min.y.ceil() as u32);
    let (w, h_) = (rect.width().floor() as u32, rect.height().floor() as u32);
    let frame = h.render().unwrap();
    image::imageops::crop_imm(&frame, x, y, w - 1, h_ - 1).to_image()
}

/// Paints the stroke of the uplift tests. Returns the levels after it.
fn uplift_stroke(h: &mut Harness<'static, AppState>) -> Vec<u16> {
    uplift_part(h, 24);
    let (_, to) = uplift_ends(h);
    button(h, egui::PointerButton::Primary, to, false);
    h.step();
    settle(h);
    all_levels(h)
}

/// Takes the last stroke away.
fn undo_stroke(h: &mut Harness<'static, AppState>, before: &[u16]) {
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(h) == before);
    assert!(!h.state().globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn uplift_raises_the_land_and_erodes_it_during_the_stroke() {
    let _gpu = one_gpu_test();
    let mut h = uplift_harness();
    let before = all_levels(&h);

    // Without erosion, the stroke raises the land as the raise mode does.
    h.state_mut().globe.brush.erosion = 0.0;
    uplift_part(&mut h, 12);
    let raise_part = canvas_with_pointer(&mut h);
    let raised = uplift_stroke_end(&mut h);
    undo_stroke(&mut h, &before);

    // The angle of 20 degrees is steeper than each slope of the range, so
    // the weather stamps change nothing.
    h.state_mut().globe.brush.erosion = 0.5;
    h.state_mut().globe.brush.talus_deg = 20.0;
    uplift_part(&mut h, 12);
    // The pen is down, and the ground on the screen has valleys.
    assert!(h.state().globe.busy());
    let eroded_part = canvas_with_pointer(&mut h);
    assert_eq!(eroded_part.dimensions(), raise_part.dimensions());
    assert!(eroded_part.as_raw() != raise_part.as_raw());
    let eroded = uplift_stroke_end(&mut h);
    save(&canvas_image(&mut h), "uplift-after");
    assert_eq!(h.state().globe.stats.last().unwrap().mode, Mode::Uplift);
    undo_stroke(&mut h, &before);

    let (mut up, mut cut, mut deep) = (0, 0, 0);
    for ((&old, &flat), &new) in before.iter().zip(&raised).zip(&eroded) {
        // The uplift at this erosion is 1.5 times the rise of the raise
        // mode. The erosion takes ground away from the raised land only.
        // Each stamp rounds its rise to a whole level.
        let most = old + (flat - old) / 2 * 3 + 40;
        assert!(old <= new && new <= most, "{old} {new} {most}");
        up += usize::from(new > old + 1000);
        cut += usize::from(new + 80 < most);
        deep += usize::from(new + 1000 < most);
    }
    assert!(up > 2000, "{up}");
    assert!(cut > 2000 && deep > 100, "{cut} {deep}");

    // With a small angle, the weather stamps move ground down the slopes.
    h.state_mut().globe.brush.talus_deg = 0.05;
    let weathered = uplift_stroke(&mut h);
    let pairs = eroded.iter().zip(&weathered);
    let (down, up) = pairs.fold((0, 0), |(down, up), (a, b)| {
        (down + usize::from(b < a), up + usize::from(b > a))
    });
    assert!(down > 500 && up > 500, "{down} down, {up} up");
}

#[test]
#[ignore = "gpu"]
fn an_uplift_stroke_with_a_ceiling_gives_a_plateau() {
    let _gpu = one_gpu_test();
    let mut h = uplift_harness();
    let before = all_levels(&h);
    let start = *before.iter().max().unwrap();

    // Without the ceiling, the range is much higher than the ceiling.
    let free = uplift_stroke(&mut h);
    let top = *free.iter().max().unwrap();
    assert!(top > start + 2000, "{top} from {start}");
    undo_stroke(&mut h, &before);

    let brush = &mut h.state_mut().globe.brush;
    brush.ceiling_on = true;
    brush.ceiling_m = Elevation::default()
        .meters(start + (top - start) / 3)
        .round();
    let ceiling = brush.limits().ceiling;
    assert!(start + 500 < ceiling && ceiling + 500 < top, "{ceiling}");
    assert!(free.iter().filter(|&&level| level > ceiling).count() > 1000);

    let after = uplift_stroke(&mut h);
    let (mut up, mut plateau) = (0, 0);
    for (&old, &new) in before.iter().zip(&after) {
        assert!(old < ceiling);
        assert!(new <= ceiling, "{new} over the ceiling {ceiling}");
        up += usize::from(new > old);
        plateau += usize::from(new == ceiling);
    }
    assert!(up > 2000, "{up}");
    assert!(plateau > 500, "{plateau}");
}

#[test]
#[ignore = "gpu"]
fn an_uplift_stroke_with_full_erosion_gives_about_the_height_of_a_raise_stroke() {
    let _gpu = one_gpu_test();
    let mut h = uplift_harness();
    let before = all_levels(&h);
    let floor = *before.iter().max().unwrap();
    let rise = |levels: &[u16]| f64::from(*levels.iter().max().unwrap() - floor);

    h.state_mut().globe.brush.erosion = 0.0;
    let raise = rise(&uplift_stroke(&mut h));
    undo_stroke(&mut h, &before);

    h.state_mut().globe.brush.erosion = 1.0;
    let once = rise(&uplift_stroke(&mut h));
    assert!(once > 0.6 * raise && once < 1.4 * raise, "{once} {raise}");
    // More strokes on the range do not add their heights.
    uplift_stroke(&mut h);
    let third = rise(&uplift_stroke(&mut h));
    eprintln!("raise {raise}, once {once}, third {third}");
    assert!(
        third > 0.6 * raise && third < 1.4 * raise,
        "{third} {raise}"
    );
}

/// Writes images of ranges of three sizes on a world of the size of the
/// Earth, for a person to look at. The views are 3,500 km, 1,000 km, and
/// 350 km high.
#[test]
#[ignore]
fn manual_screenshots_of_uplift_ranges() {
    let _gpu = one_gpu_test();
    for (name, zoom, radius_km) in [
        ("continent", 4.0, 150.0),
        ("region", 14.0, 40.0),
        ("near", 40.0, 12.0),
    ] {
        for erosion in [0, 50, 100] {
            let mut state = state();
            state.globe.set_face_size(vale_app::globe::WINDOW_FACE_SIZE);
            let setup = egui_kittest::wgpu::default_wgpu_setup();
            let mut h = headless::ui_harness(state, (1100.0, 800.0), 1.0, setup);
            h.set_render_every_step(true);
            let globe = &mut h.state_mut().globe;
            globe.view = GlobeView::centered(0.0, 0.0);
            globe.view.zoom = zoom;
            globe.preview.graticule = false;
            globe.tool = Tool::Brush;
            globe.brush.mode = Mode::Uplift;
            globe.brush.erosion = f64::from(erosion) / 100.0;
            globe.brush.strength_m = 6000.0;
            h.run_steps(4);
            let globe = &mut h.state_mut().globe;
            let (radius, world) = (globe.radius(), globe.world_km);
            globe.brush.set_radius_km(radius_km, radius, world);
            h.run_steps(2);
            let rect = h.state().globe.rect;
            let (c, half) = (rect.center(), 0.36 * rect.width());
            let at =
                |t: f32| c + Vec2::new(half * t, 0.2 * half * (2.5 * t).sin() + 0.1 * half * t);
            let start = std::time::Instant::now();
            button(&mut h, egui::PointerButton::Primary, at(-1.0), true);
            h.step();
            for i in 1..=120 {
                h.event(egui::Event::PointerMoved(at(-1.0 + i as f32 / 60.0)));
                h.step();
            }
            button(&mut h, egui::PointerButton::Primary, at(1.0), false);
            h.step();
            settle(&mut h);
            let globe = &h.state().globe;
            let km = globe.brush.radius_km(globe.radius(), globe.world_km);
            let high = f64::from(rect.height()) / globe.radius() * globe.world_km;
            eprintln!(
                "{name} {erosion}: radius {km:.0} km, view {high:.0} km, {:?}",
                start.elapsed()
            );
            save(&canvas_image(&mut h), &format!("range-{name}-{erosion}"));
        }
    }
}

/// Lifts the button at the end of the stroke that `uplift_part` began, after
/// the rest of its moves. Returns the levels after the stroke.
fn uplift_stroke_end(h: &mut Harness<'static, AppState>) -> Vec<u16> {
    let (from, to) = uplift_ends(h);
    for i in 13..=24 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 24.0)));
        h.step();
    }
    button(h, egui::PointerButton::Primary, to, false);
    h.step();
    settle(h);
    all_levels(h)
}

/// Paints a stroke along the equator with the pen of the globe. The places
/// of the stroke do not follow the layout of the window. Returns the levels
/// after it.
fn pen_stroke_on_the_equator(h: &mut Harness<'static, AppState>) -> Vec<u16> {
    h.state_mut().globe.pen_down();
    for i in 0..=24 {
        let sample = vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(f64::from(i) - 12.0, 0.0)),
            flow: 0.5,
            radius: 0.06,
        };
        let globe = &mut h.state_mut().globe;
        globe.pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    h.step();
    settle(h);
    all_levels(h)
}

#[test]
#[ignore = "gpu"]
fn with_the_erosion_at_zero_uplift_gives_the_result_of_raise() {
    let _gpu = one_gpu_test();
    let mut h = uplift_harness();
    let before = all_levels(&h);
    // Raise has the strength of the uplift.
    choose_mode(&mut h, Mode::Raise);
    h.state_mut().globe.brush.strength_m = 3000.0;
    let raised = pen_stroke_on_the_equator(&mut h);
    assert!(raised != before);
    undo_stroke(&mut h, &before);

    choose_mode(&mut h, Mode::Uplift);
    let brush = &mut h.state_mut().globe.brush;
    assert_eq!(brush.strength_m, 3000.0);
    brush.erosion = 0.0;
    brush.talus_deg = 0.02;
    assert!(pen_stroke_on_the_equator(&mut h) == raised);
    undo_stroke(&mut h, &before);

    h.state_mut().globe.brush.erosion = 0.5;
    assert!(pen_stroke_on_the_equator(&mut h) != raised);
}

#[test]
#[ignore = "gpu"]
fn two_equal_uplift_strokes_on_equal_ground_give_equal_results() {
    let _gpu = one_gpu_test();
    let mut h = uplift_harness();
    let before = all_levels(&h);
    let first = uplift_stroke(&mut h);
    assert!(first != before);
    undo_stroke(&mut h, &before);
    assert!(uplift_stroke(&mut h) == first);

    // A second harness starts from the same ground.
    drop(h);
    let mut h = uplift_harness();
    assert!(all_levels(&h) == before);
    assert!(uplift_stroke(&mut h) == first);
}

#[test]
#[ignore = "gpu"]
fn painting_does_not_wait_for_an_uplift_erosion_step() {
    const N: usize = 2048;
    let _gpu = one_gpu_test();
    let mut h = island_harness(N, 0.35, 1.0);
    let globe = &mut h.state_mut().globe;
    globe.set_rivers_sync(false);
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Uplift;
    h.step();
    settle_rivers(&mut h);
    let c = h.state().globe.rect.center() + Vec2::new(20.0, 0.0);
    let under = place(&h, c);
    let level = h.state().globe.map.sample(under);

    button(&mut h, egui::PointerButton::Primary, c, true);
    h.step();
    // The frame is complete, and the step of its stamp is not.
    assert!(h.state().globe.erode_pending());
    button(&mut h, egui::PointerButton::Primary, c, false);
    // The stroke ends after its last step.
    let mut frames = 0;
    while h.state().globe.busy() {
        h.step();
        frames += 1;
        assert!(frames < 4000, "the stroke did not end");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(frames > 0, "{frames}");
    let globe = &h.state().globe;
    assert!(!globe.erode_pending());
    assert!(globe.map.sample(under) != level);
    assert!(globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn one_undo_puts_back_the_ground_from_before_an_uplift_stroke() {
    let _gpu = one_gpu_test();
    let mut h = uplift_harness();
    let before = (all_levels(&h), canvas_image(&mut h));
    let lifted = (uplift_stroke(&mut h), canvas_image(&mut h));
    assert!(lifted.0 != before.0);
    assert!(lifted.1.as_raw() != before.1.as_raw());
    // The stamps, the erode steps, and the weather stamps are one stroke.
    assert_eq!(h.state().globe.stats.last().unwrap().id, 1);

    assert!(h.state_mut().globe.undo());
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == before.1.as_raw(), "the render");

    assert!(h.state_mut().globe.redo());
    assert!(all_levels(&h) == lifted.0);
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == lifted.1.as_raw(), "the render");
}

/// A harness with a ridge from a raise stroke, in the warp mode.
fn warp_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    h.state_mut().globe.brush.mode = Mode::Raise;
    uplift_stroke(&mut h);
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    state.globe.brush.mode = Mode::Warp;
    state.globe.brush.warp_km = 300.0;
    state.globe.brush.scale_km = 300.0;
    h.run_steps(2);
    h
}

#[test]
#[ignore = "gpu"]
fn two_equal_warp_strokes_with_the_same_seed_give_equal_results() {
    let _gpu = one_gpu_test();
    let mut h = warp_harness(7);
    assert_eq!(h.state().globe.world_seed, 7);
    let before = all_levels(&h);
    let first = uplift_stroke(&mut h);
    assert!(first != before);
    // The stroke moves the ground, and it adds no height.
    let (lo, hi) = (before.iter().min(), before.iter().max());
    assert!(first.iter().min() >= lo && first.iter().max() <= hi);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(uplift_stroke(&mut h) == first);

    // A second harness starts from the same ground.
    drop(h);
    let mut h = warp_harness(7);
    assert!(all_levels(&h) == before);
    assert!(uplift_stroke(&mut h) == first);

    // Another seed gives another result.
    drop(h);
    let mut h = warp_harness(8);
    assert!(all_levels(&h) == before);
    let other = uplift_stroke(&mut h);
    assert!(other != before && other != first);
}

/// The middle of the ground above the lowest level of `base`, as a
/// direction.
fn ground_middle(h: &Harness<'static, AppState>, levels: &[u16], base: &[u16]) -> V3 {
    let map = &h.state().globe.map;
    let n = map.face_size();
    let low = *base.iter().min().unwrap();
    let mut sum = [0.0; 3];
    for (i, &level) in levels.iter().enumerate() {
        let w = f64::from(level.saturating_sub(low));
        sum = add(
            sum,
            scale_v(map.texel_dir(i / (n * n), i % n, i / n % n), w),
        );
    }
    normalize(sum)
}

#[test]
#[ignore = "gpu"]
fn a_push_stroke_moves_the_ground_with_the_pen_and_one_undo_puts_it_back() {
    let _gpu = one_gpu_test();
    let mut h = uplift_harness();
    h.state_mut().globe.brush.mode = Mode::Raise;
    uplift_stroke(&mut h);
    h.state_mut().globe.brush.mode = Mode::Push;
    h.run_steps(2);
    let before = (all_levels(&h), canvas_image(&mut h));
    let pushed = (uplift_stroke(&mut h), canvas_image(&mut h));
    assert!(pushed.0 != before.0);
    assert!(pushed.1.as_raw() != before.1.as_raw());
    // The stroke moves the ground, and it adds no height.
    let (lo, hi) = (before.0.iter().min(), before.0.iter().max());
    assert!(pushed.0.iter().min() >= lo && pushed.0.iter().max() <= hi);
    // The stroke goes east, and the ground goes east with it.
    let (old, new) = (
        ground_middle(&h, &before.0, &before.0),
        ground_middle(&h, &pushed.0, &before.0),
    );
    assert!(new[1] > old[1] + 0.002, "{old:?} {new:?}");

    assert!(h.state_mut().globe.undo());
    assert!(all_levels(&h) == before.0);
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == before.1.as_raw(), "the render");
}

#[test]
#[ignore = "gpu"]
fn one_undo_puts_back_the_ground_from_before_a_warp_stroke() {
    let _gpu = one_gpu_test();
    let mut h = warp_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    let warped = (uplift_stroke(&mut h), canvas_image(&mut h));
    assert!(warped.0 != before.0);
    assert!(warped.1.as_raw() != before.1.as_raw());

    assert!(h.state_mut().globe.undo());
    assert!(all_levels(&h) == before.0);
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == before.1.as_raw(), "the render");

    assert!(h.state_mut().globe.redo());
    assert!(all_levels(&h) == warped.0);
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == warped.1.as_raw(), "the render");
}

/// A harness in the ocean ridge mode on the empty world, with a crest above
/// the ground.
fn ridge_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    let brush = &mut state.globe.brush;
    brush.mode = Mode::OceanRidge;
    brush.ridge_crest_m = -500.0;
    h.run_steps(2);
    h
}

#[test]
#[ignore = "gpu"]
fn an_ocean_ridge_shows_on_the_globe_after_the_pen_goes_up() {
    let _gpu = one_gpu_test();
    let mut h = ridge_harness(7);
    let before = all_levels(&h);
    // The same part of a stroke with a crest below the ground, which
    // changes nothing.
    h.state_mut().globe.brush.ridge_crest_m = vale_terrain::DEFAULT_ELEV_MIN;
    uplift_part(&mut h, 12);
    let flat = canvas_with_pointer(&mut h);
    assert!(uplift_stroke_end(&mut h) == before);

    // While the button is down, only the center line shows.
    h.state_mut().globe.brush.ridge_crest_m = -500.0;
    uplift_part(&mut h, 12);
    assert!(h.state().globe.busy());
    assert!(h.state().globe.ridge_preview().is_some());
    let part = canvas_with_pointer(&mut h);
    assert!(part.as_raw() == flat.as_raw());
    // After the button goes up, the ridge shows, and the heightmap of the
    // document waits for Apply.
    let (from, to) = uplift_ends(&h);
    for i in 13..=24 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 24.0)));
        h.step();
    }
    button(&mut h, egui::PointerButton::Primary, to, false);
    wait_held(&mut h);
    assert!(all_levels(&h) == before);
    let held = canvas_with_pointer(&mut h);
    let changed = held.pixels().zip(flat.pixels()).filter(|(a, b)| a != b);
    let changed = changed.count();
    assert!(changed > 1000, "{changed}");
    settle(&mut h);
    assert!(all_levels(&h) != before);
    assert_eq!(h.state().globe.stats.last().unwrap().id, 2);
}

/// A harness in the seamounts mode on the empty world.
fn seamounts_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    let brush = &mut state.globe.brush;
    brush.mode = Mode::Seamounts;
    brush.seamount_height_m = 1500.0;
    h.run_steps(2);
    h
}

#[test]
#[ignore = "gpu"]
fn seamounts_show_while_you_paint_and_one_undo_puts_back_the_ground() {
    let _gpu = one_gpu_test();
    let mut h = seamounts_harness(7);
    let before = all_levels(&h);
    // The same part of a stroke with a ceiling below the ground, which
    // changes nothing.
    let brush = &mut h.state_mut().globe.brush;
    (brush.ceiling_on, brush.ceiling_m) = (true, vale_terrain::DEFAULT_ELEV_MIN);
    uplift_part(&mut h, 12);
    let flat = canvas_with_pointer(&mut h);
    assert!(uplift_stroke_end(&mut h) == before);
    assert!(!h.state().globe.can_undo());
    let before_image = canvas_image(&mut h);

    // While the button is down, the volcanoes show.
    h.state_mut().globe.brush.ceiling_on = false;
    uplift_part(&mut h, 12);
    assert!(h.state().globe.busy());
    let part = canvas_with_pointer(&mut h);
    let changed = part.pixels().zip(flat.pixels()).filter(|(a, b)| a != b);
    let changed = changed.count();
    assert!(changed > 100, "{changed}");
    let after = uplift_stroke_end(&mut h);
    let raised = after.iter().zip(&before).filter(|(a, b)| a > b).count();
    assert!(raised > 100, "{raised}");
    let after_image = canvas_image(&mut h);
    assert!(after_image.as_raw() != before_image.as_raw());

    // One undo step puts back the ground from before the stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == before_image.as_raw(), "the render");
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == after);
    assert!(
        canvas_image(&mut h).as_raw() == after_image.as_raw(),
        "the render"
    );
}

#[test]
#[ignore = "gpu"]
fn a_seamounts_stroke_gives_the_levels_of_the_cpu_stroke() {
    use vale_app::globe::brush::Stroke;
    use vale_terrain::{Heightmap, SeamountStroke};
    let _gpu = one_gpu_test();
    let mut h = seamounts_harness(7);
    let before = all_levels(&h);
    let samples = ridge_samples_of(0.08);
    h.state_mut().globe.pen_down();
    for &sample in &samples {
        let globe = &mut h.state_mut().globe;
        globe.pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    h.step();
    settle(&mut h);
    let app = all_levels(&h);

    // The same stroke on the CPU.
    let globe = &h.state().globe;
    let (brush, n) = (globe.brush, globe.map.face_size());
    let mut stamps = Vec::new();
    let mut stroke = Stroke::default();
    for &sample in &samples {
        stroke.add_sample(&brush, n, sample, |_| 0, &mut stamps);
    }
    stroke.finish(&brush, n, &mut stamps);
    let spec = brush.seamount_spec(globe.world_km, globe.world_seed);
    assert_eq!(spec.seed, 7);
    let mut cpu = Heightmap::new(n, globe.map.base());
    let start = Heightmap::new(n, globe.map.base());
    let mut seamounts = SeamountStroke::new(spec, n);
    cpu.begin_stroke();
    for s in &stamps {
        let plan = seamounts.stamp(&start, s.center, s.radius, s.hardness, s.flow);
        cpu.seamounts(&plan);
    }
    cpu.end_stroke();

    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    let cpu: Vec<u16> = texels
        .map(|(face, x, y)| cpu.get(face, x as i64, y as i64))
        .collect();
    let raised = cpu.iter().zip(&before).filter(|(a, b)| a > b).count();
    assert!(raised > 100, "{raised}");
    let worst = app.iter().zip(&cpu).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
}

/// A harness in the plateau mode on the empty world.
fn plateau_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    state.globe.brush.mode = Mode::Plateau;
    h.run_steps(2);
    h
}

#[test]
fn the_brush_panel_has_the_plateau_mode_and_its_settings() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_all_by_label("Age").next().is_none());
    h.get_by_label(vale_app::ui::panels::PLATEAU).click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(brush.mode, Mode::Plateau);
    assert_eq!(
        (brush.plateau_height_m, brush.plateau_age_myr),
        (4000.0, 120.0)
    );
    for name in ["Radius", "Hardness", "Flow", "Height", "Age", "Seed"] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    for name in ["Strength", "Density", "Erosion", "Apply", "Discard"] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
}

#[test]
#[ignore = "gpu"]
fn a_plateau_shows_while_you_paint_and_one_undo_puts_back_the_ground() {
    let _gpu = one_gpu_test();
    let mut h = plateau_harness(7);
    let before = all_levels(&h);
    // The same part of a stroke with a ceiling below the ground, which
    // changes nothing.
    let brush = &mut h.state_mut().globe.brush;
    (brush.ceiling_on, brush.ceiling_m) = (true, vale_terrain::DEFAULT_ELEV_MIN);
    uplift_part(&mut h, 12);
    let flat = canvas_with_pointer(&mut h);
    assert!(uplift_stroke_end(&mut h) == before);
    assert!(!h.state().globe.can_undo());
    let before_image = canvas_image(&mut h);

    // While the button is down, the plateau shows.
    h.state_mut().globe.brush.ceiling_on = false;
    uplift_part(&mut h, 12);
    assert!(h.state().globe.busy());
    let part = canvas_with_pointer(&mut h);
    let changed = part.pixels().zip(flat.pixels()).filter(|(a, b)| a != b);
    let changed = changed.count();
    assert!(changed > 100, "{changed}");
    let after = uplift_stroke_end(&mut h);
    let raised = after.iter().zip(&before).filter(|(a, b)| a > b).count();
    assert!(raised > 100, "{raised}");
    // The plateau does not lower the ground.
    assert!(after.iter().zip(&before).all(|(a, b)| a >= b));
    let after_image = canvas_image(&mut h);
    assert!(after_image.as_raw() != before_image.as_raw());

    // One undo step puts back the ground from before the stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == before_image.as_raw(), "the render");
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == after);
    assert!(
        canvas_image(&mut h).as_raw() == after_image.as_raw(),
        "the render"
    );
}

#[test]
#[ignore = "gpu"]
fn a_plateau_stroke_gives_the_levels_of_the_cpu_stroke() {
    use vale_app::globe::brush::Stroke;
    use vale_terrain::{Heightmap, PlateauStroke};
    let _gpu = one_gpu_test();
    let mut h = plateau_harness(7);
    let before = all_levels(&h);
    let samples = ridge_samples_of(0.08);
    h.state_mut().globe.pen_down();
    for &sample in &samples {
        let globe = &mut h.state_mut().globe;
        globe.pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    h.step();
    settle(&mut h);
    let app = all_levels(&h);

    // The same stroke on the CPU.
    let globe = &h.state().globe;
    let (brush, n) = (globe.brush, globe.map.face_size());
    let mut stamps = Vec::new();
    let mut stroke = Stroke::default();
    for &sample in &samples {
        stroke.add_sample(&brush, n, sample, |_| 0, &mut stamps);
    }
    stroke.finish(&brush, n, &mut stamps);
    let spec = brush.plateau_spec(globe.world_km, globe.world_seed);
    assert_eq!(spec.seed, 7);
    let mut cpu = Heightmap::new(n, globe.map.base());
    let start = Heightmap::new(n, globe.map.base());
    let mut plateau = PlateauStroke::new(spec, n);
    cpu.begin_stroke();
    for s in &stamps {
        let plan = plateau.stamp(&start, s.center, s.radius, s.hardness, s.flow);
        cpu.plateau(&plan);
    }
    cpu.end_stroke();

    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    let cpu: Vec<u16> = texels
        .map(|(face, x, y)| cpu.get(face, x as i64, y as i64))
        .collect();
    let raised = cpu.iter().zip(&before).filter(|(a, b)| a > b).count();
    assert!(raised > 100, "{raised}");
    let worst = app.iter().zip(&cpu).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
}

/// A harness in the scarp mode on the empty world. The hillshade shows
/// the scarp, which the colors of the deep floor do not show.
fn scarp_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let id = brush_layer(&h);
    set_hillshade(&mut h, id, true, 1.0);
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    state.globe.brush.mode = Mode::Scarp;
    h.run_steps(2);
    h
}

#[test]
fn the_brush_panel_has_the_scarp_mode_and_its_settings() {
    use vale_app::ui::panels::{SCARP, SCARP_HINT, SLIDE_SCARS};
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_all_by_label(SLIDE_SCARS).next().is_none());
    h.get_by_label(SCARP).click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(brush.mode, Mode::Scarp);
    assert_eq!((brush.scarp_drop_m, brush.scarp_width_km), (2000.0, 20.0));
    assert_eq!((brush.scarp_steps, brush.scarp_scars), (1, false));
    for name in [
        SCARP_HINT,
        "Radius",
        "Hardness",
        "Flow",
        "Drop",
        "Width",
        "Steps",
        SLIDE_SCARS,
        "Seed",
    ] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    for name in ["Strength", "Height", "Age", "Erosion", "Apply", "Discard"] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    h.get_by_label(SLIDE_SCARS).click();
    h.run_steps(2);
    assert!(h.state().globe.brush.scarp_scars);
}

#[test]
#[ignore = "gpu"]
fn a_scarp_shows_while_you_paint_and_one_undo_puts_back_the_ground() {
    let _gpu = one_gpu_test();
    let mut h = scarp_harness(7);
    let before = all_levels(&h);
    // The same part of a stroke with a ceiling below the ground, which
    // changes nothing.
    let brush = &mut h.state_mut().globe.brush;
    (brush.ceiling_on, brush.ceiling_m) = (true, vale_terrain::DEFAULT_ELEV_MIN);
    uplift_part(&mut h, 12);
    let flat = canvas_with_pointer(&mut h);
    assert!(uplift_stroke_end(&mut h) == before);
    assert!(!h.state().globe.can_undo());
    let before_image = canvas_image(&mut h);

    // While the button is down, the scarp shows.
    h.state_mut().globe.brush.ceiling_on = false;
    uplift_part(&mut h, 12);
    assert!(h.state().globe.busy());
    let part = canvas_with_pointer(&mut h);
    let changed = part.pixels().zip(flat.pixels()).filter(|(a, b)| a != b);
    let changed = changed.count();
    assert!(changed > 100, "{changed}");
    let after = uplift_stroke_end(&mut h);
    let lowered = after.iter().zip(&before).filter(|(a, b)| a < b).count();
    assert!(lowered > 100, "{lowered}");
    // With no slide scars, the scarp does not raise the ground.
    assert!(after.iter().zip(&before).all(|(a, b)| a <= b));
    let after_image = canvas_image(&mut h);
    assert!(after_image.as_raw() != before_image.as_raw());

    // One undo step puts back the ground from before the stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == before_image.as_raw(), "the render");
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == after);
    assert!(
        canvas_image(&mut h).as_raw() == after_image.as_raw(),
        "the render"
    );
}

#[test]
#[ignore = "gpu"]
fn a_scarp_stroke_gives_the_levels_of_the_cpu_stroke() {
    use vale_app::globe::brush::Stroke;
    use vale_terrain::{Heightmap, ScarpStroke};
    let _gpu = one_gpu_test();
    let mut h = scarp_harness(7);
    let brush = &mut h.state_mut().globe.brush;
    (brush.scarp_steps, brush.scarp_scars) = (3, true);
    let before = all_levels(&h);
    let samples = ridge_samples_of(0.08);
    h.state_mut().globe.pen_down();
    for &sample in &samples {
        let globe = &mut h.state_mut().globe;
        globe.pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    h.step();
    settle(&mut h);
    let app = all_levels(&h);

    // The same stroke on the CPU.
    let globe = &h.state().globe;
    let (brush, n) = (globe.brush, globe.map.face_size());
    let mut stamps = Vec::new();
    let mut stroke = Stroke::default();
    for &sample in &samples {
        stroke.add_sample(&brush, n, sample, |_| 0, &mut stamps);
    }
    stroke.finish(&brush, n, &mut stamps);
    let spec = brush.scarp_spec(globe.world_km, globe.world_seed);
    assert_eq!((spec.seed, spec.steps, spec.scars), (7, 3, true));
    let mut cpu = Heightmap::new(n, globe.map.base());
    let mut scarp = ScarpStroke::new(spec, n, cpu.elevation());
    cpu.begin_stroke();
    for s in &stamps {
        let plan = scarp.stamp(&cpu, s.center, s.radius, s.hardness, s.flow);
        cpu.scarp(&plan);
    }
    cpu.end_stroke();

    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    let cpu: Vec<u16> = texels
        .map(|(face, x, y)| cpu.get(face, x as i64, y as i64))
        .collect();
    let lowered = cpu.iter().zip(&before).filter(|(a, b)| a < b).count();
    assert!(lowered > 100, "{lowered}");
    let worst = app.iter().zip(&cpu).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
}

/// A harness in the abyssal hills mode on the empty world. The hillshade
/// shows the hills, which are too low for the colors.
fn abyssal_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let id = brush_layer(&h);
    set_hillshade(&mut h, id, true, 1.0);
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    state.globe.brush.mode = Mode::AbyssalHills;
    h.run_steps(2);
    h
}

#[test]
#[ignore = "gpu"]
fn abyssal_hills_show_while_you_paint_and_one_undo_puts_back_the_ground() {
    let _gpu = one_gpu_test();
    let mut h = abyssal_harness(7);
    let before = all_levels(&h);
    // The same part of a stroke with a ceiling below the ground, which
    // changes nothing.
    let brush = &mut h.state_mut().globe.brush;
    (brush.ceiling_on, brush.ceiling_m) = (true, vale_terrain::DEFAULT_ELEV_MIN);
    uplift_part(&mut h, 12);
    let flat = canvas_with_pointer(&mut h);
    assert!(uplift_stroke_end(&mut h) == before);
    assert!(!h.state().globe.can_undo());
    let before_image = canvas_image(&mut h);

    // While the button is down, the hills show.
    h.state_mut().globe.brush.ceiling_on = false;
    uplift_part(&mut h, 12);
    assert!(h.state().globe.busy());
    let part = canvas_with_pointer(&mut h);
    let changed = part.pixels().zip(flat.pixels()).filter(|(a, b)| a != b);
    let changed = changed.count();
    assert!(changed > 100, "{changed}");
    let after = uplift_stroke_end(&mut h);
    // The hills go above and below the floor.
    let raised = after.iter().zip(&before).filter(|(a, b)| a > b).count();
    let lowered = after.iter().zip(&before).filter(|(a, b)| a < b).count();
    assert!(raised > 100 && lowered > 100, "{raised} {lowered}");
    let after_image = canvas_image(&mut h);
    assert!(after_image.as_raw() != before_image.as_raw());

    // One undo step puts back the ground from before the stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == before_image.as_raw(), "the render");
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == after);
    assert!(
        canvas_image(&mut h).as_raw() == after_image.as_raw(),
        "the render"
    );
}

#[test]
#[ignore = "gpu"]
fn an_abyssal_hills_stroke_gives_the_levels_of_the_cpu_stroke() {
    use vale_app::globe::brush::Stroke;
    use vale_terrain::{AbyssalStroke, Heightmap};
    let _gpu = one_gpu_test();
    let mut h = abyssal_harness(7);
    let before = all_levels(&h);
    let samples = ridge_samples_of(0.08);
    h.state_mut().globe.pen_down();
    for &sample in &samples {
        let globe = &mut h.state_mut().globe;
        globe.pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    h.step();
    settle(&mut h);
    let app = all_levels(&h);

    // The same stroke on the CPU.
    let globe = &h.state().globe;
    let (brush, n) = (globe.brush, globe.map.face_size());
    let mut stamps = Vec::new();
    let mut stroke = Stroke::default();
    for &sample in &samples {
        stroke.add_sample(&brush, n, sample, |_| 0, &mut stamps);
    }
    stroke.finish(&brush, n, &mut stamps);
    let spec = brush.abyssal_spec(globe.world_km, globe.world_seed);
    assert_eq!((spec.seed, spec.rate, spec.hills), (7, 60.0, 1.0));
    let mut cpu = Heightmap::new(n, globe.map.base());
    let mut abyssal = AbyssalStroke::new(spec, n, cpu.elevation());
    cpu.begin_stroke();
    for s in &stamps {
        let plan = abyssal.stamp(s.center, s.radius, s.hardness, s.flow);
        cpu.abyssal(&plan);
    }
    cpu.end_stroke();

    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    let cpu: Vec<u16> = texels
        .map(|(face, x, y)| cpu.get(face, x as i64, y as i64))
        .collect();
    let changed = cpu.iter().zip(&before).filter(|(a, b)| a != b).count();
    assert!(changed > 1000, "{changed}");
    let worst = app.iter().zip(&cpu).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
}

/// The samples of the ocean ridge stroke of the pen: a line with a bend
/// across a face edge.
fn ridge_samples() -> Vec<vale_app::globe::brush::Sample> {
    ridge_samples_of(0.1)
}

/// The samples of `ridge_samples` with a brush of this radius, in radians.
fn ridge_samples_of(radius: f64) -> Vec<vale_app::globe::brush::Sample> {
    let places = (0..=30).map(|i| {
        let t = f64::from(i);
        (20.0 + 2.0 * t, (t - 15.0).abs() * 1.2 - 9.0)
    });
    places
        .map(|(lon, lat)| vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(lon, lat)),
            flow: 0.5,
            radius,
        })
        .collect()
}

#[test]
#[ignore = "gpu"]
fn an_ocean_ridge_stroke_gives_the_levels_of_the_cpu_ridge() {
    use vale_app::globe::brush::Stroke;
    use vale_terrain::{Heightmap, RidgeLine};
    let _gpu = one_gpu_test();
    let mut h = ridge_harness(7);
    let before = all_levels(&h);
    h.state_mut().globe.pen_down();
    for sample in ridge_samples() {
        let globe = &mut h.state_mut().globe;
        globe.pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    h.step();
    settle(&mut h);
    let app = all_levels(&h);

    // The same line on the CPU.
    let globe = &h.state().globe;
    let (brush, n) = (globe.brush, globe.map.face_size());
    let mut stamps = Vec::new();
    let mut stroke = Stroke::default();
    for sample in ridge_samples() {
        stroke.add_sample(&brush, n, sample, |_| 0, &mut stamps);
    }
    stroke.finish(&brush, n, &mut stamps);
    let spec = brush.ridge_spec(0.1, globe.world_km, globe.world_seed);
    assert_eq!(spec.seed, 7);
    let mut line = RidgeLine::new(spec, n, Elevation::default());
    for stamp in &stamps {
        // The flow of a mouse gives the full height.
        assert_eq!(stamp.flow, 1.0);
        line.push(stamp.center, stamp.flow);
    }
    assert!(line.len() > 20, "{}", line.len());
    let mut cpu = Heightmap::new(n, globe.map.base());
    cpu.begin_stroke();
    let mut from = 0;
    while from < line.len() {
        let plan = line.plan(from);
        cpu.ridge(&plan);
        from = plan.end;
    }
    cpu.end_stroke();

    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    let cpu: Vec<u16> = texels
        .map(|(face, x, y)| cpu.get(face, x as i64, y as i64))
        .collect();
    let changed = cpu.iter().zip(&before).filter(|(a, b)| a != b).count();
    assert!(changed > 2000, "{changed}");
    // The line is on two faces.
    let on_face = |face: usize| cpu[face * n * n..][..n * n] != before[face * n * n..][..n * n];
    assert!((0..6).filter(|face| on_face(*face)).count() >= 2);
    let worst = app.iter().zip(&cpu).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
    // The top is near the Crest setting. The rift mountains and the axial
    // high go above it by 800 m at most.
    let crest = Elevation::default().level(-500.0);
    let rim = Elevation::default().level(300.0) - crest + 2;
    let top = *app.iter().max().unwrap();
    let lift = crest - Elevation::default().level(-2500.0);
    assert!(
        top <= crest + rim && top + lift / 4 > crest,
        "{top} of {crest}"
    );
}

#[test]
#[ignore = "gpu"]
fn two_equal_ocean_ridge_strokes_with_the_same_seed_give_equal_results() {
    let _gpu = one_gpu_test();
    let mut h = ridge_harness(7);
    assert_eq!(h.state().globe.world_seed, 7);
    let before = all_levels(&h);
    let first = uplift_stroke(&mut h);
    assert!(first != before);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(uplift_stroke(&mut h) == first);

    // A second harness starts from the same ground.
    drop(h);
    let mut h = ridge_harness(7);
    assert!(all_levels(&h) == before);
    assert!(uplift_stroke(&mut h) == first);

    // Another seed gives another result.
    drop(h);
    let mut h = ridge_harness(8);
    assert!(all_levels(&h) == before);
    let other = uplift_stroke(&mut h);
    assert!(other != before && other != first);
}

#[test]
#[ignore = "gpu"]
fn one_undo_puts_back_the_ground_from_before_an_ocean_ridge_stroke() {
    let _gpu = one_gpu_test();
    let mut h = ridge_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    let ridge = (uplift_stroke(&mut h), canvas_image(&mut h));
    assert!(ridge.0 != before.0);
    assert!(ridge.1.as_raw() != before.1.as_raw());
    assert_eq!(h.state().globe.stats.last().unwrap().id, 1);

    assert!(h.state_mut().globe.undo());
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == before.1.as_raw(), "the render");

    assert!(h.state_mut().globe.redo());
    assert!(all_levels(&h) == ridge.0);
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == ridge.1.as_raw(), "the render");
}

/// Runs frames until the held stroke shows on the GPU.
fn wait_held(h: &mut Harness<'static, AppState>) {
    // A change of the settings waits for them to hold still.
    for _ in 0..1000 {
        std::thread::sleep(std::time::Duration::from_millis(2));
        h.step();
        if h.state().globe.held_idle() {
            h.run_steps(2);
            return;
        }
    }
    panic!("the stroke is not held");
}

/// Runs frames until the stroke ends. A held stroke stays held.
fn run_until_idle(h: &mut Harness<'static, AppState>) {
    for _ in 0..400 {
        h.step();
        if !h.state().globe.busy() {
            return;
        }
    }
    panic!("the stroke did not end");
}

#[test]
#[ignore = "gpu"]
fn a_held_ocean_ridge_follows_the_settings_until_it_is_applied() {
    let _gpu = one_gpu_test();
    // The ridge of a stroke with the second settings.
    let mut h = ridge_harness(7);
    h.state_mut().globe.brush.ridge_crest_m = -1500.0;
    h.state_mut().globe.brush.flow = 0.5;
    pen_line(&mut h, |_| {});
    settle(&mut h);
    let direct = all_levels(&h);
    drop(h);

    let mut h = ridge_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    pen_line(&mut h, |_| {});
    wait_held(&mut h);
    let globe = &h.state().globe;
    assert_eq!(globe.holding(), Some(Mode::OceanRidge));
    assert!(globe.ridge_preview().is_some_and(|line| line.len() > 10));
    // The ridge shows, and the heightmap of the document waits for it.
    assert!(all_levels(&h) == before.0);
    assert!(canvas_image(&mut h).as_raw() != before.1.as_raw());
    // Apply waits for the ridge of the new settings.
    let globe = &mut h.state_mut().globe;
    globe.brush.ridge_crest_m = -1500.0;
    globe.brush.flow = 0.5;
    globe.apply_held();
    run_until_idle(&mut h);
    let globe = &h.state().globe;
    assert!(globe.holding().is_none() && globe.ridge_preview().is_none());
    let applied = all_levels(&h);
    let worst = applied
        .iter()
        .zip(&direct)
        .map(|(a, b)| a.abs_diff(*b))
        .max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
    // One undo puts back the ground from before the stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn a_held_ocean_ridge_waits_for_the_settings_to_hold_still() {
    let _gpu = one_gpu_test();
    let mut h = ridge_harness(7);
    pen_line(&mut h, |_| {});
    wait_held(&mut h);
    assert!(!h.state().globe.held_updating());
    // The plans that went to the GPU.
    let plans = |h: &Harness<'static, AppState>| h.state().globe.stats.last().unwrap().stamps.count;
    let first = plans(&h);
    // A slider drag changes the setting in each frame.
    let start = std::time::Instant::now();
    for crest in [-1200.0, -1400.0, -1600.0] {
        h.state_mut().globe.brush.ridge_crest_m = crest;
        h.step();
        assert!(h.state().globe.held_updating());
    }
    if start.elapsed() < std::time::Duration::from_millis(200) {
        assert_eq!(plans(&h), first);
    }
    wait_held(&mut h);
    assert!(!h.state().globe.held_updating());
    // One redraw follows the last setting.
    assert_eq!(plans(&h), 2 * first);
}

#[test]
#[ignore = "gpu"]
fn a_held_ocean_ridge_follows_the_size_of_the_brush() {
    let _gpu = one_gpu_test();
    let mut h = ridge_harness(7);
    pen_line(&mut h, |_| {});
    settle(&mut h);
    let direct = all_levels(&h);
    drop(h);

    // A larger ridge covers the old one, and a smaller one puts back the
    // ground first. Thus a size and back gives the ridge of the stroke.
    for radius in [0.07, 0.13] {
        let mut h = ridge_harness(7);
        pen_line(&mut h, |_| {});
        wait_held(&mut h);
        let first = canvas_image(&mut h);
        // A locked size sets the radius on the sphere.
        h.state_mut().globe.brush.lock = Some(radius);
        wait_held(&mut h);
        assert!(canvas_image(&mut h).as_raw() != first.as_raw(), "{radius}");
        h.state_mut().globe.brush.lock = Some(0.1);
        wait_held(&mut h);
        settle(&mut h);
        let applied = all_levels(&h);
        let worst = applied
            .iter()
            .zip(&direct)
            .map(|(a, b)| a.abs_diff(*b))
            .max();
        assert!(worst.unwrap() <= 2, "{radius}: {worst:?}");
    }
}

#[test]
#[ignore = "gpu"]
fn discarding_a_held_ocean_ridge_puts_back_the_ground() {
    let _gpu = one_gpu_test();
    for undo in [false, true] {
        let mut h = ridge_harness(7);
        let before = (all_levels(&h), canvas_image(&mut h));
        pen_line(&mut h, |_| {});
        wait_held(&mut h);
        // An undo discards the held stroke.
        let globe = &mut h.state_mut().globe;
        assert!(globe.can_undo());
        if undo {
            assert!(globe.undo());
        } else {
            globe.discard_held();
        }
        run_until_idle(&mut h);
        h.run_steps(2);
        let globe = &h.state().globe;
        assert!(globe.holding().is_none() && !globe.can_undo(), "{undo}");
        assert!(all_levels(&h) == before.0, "{undo}");
        let image = canvas_image(&mut h);
        assert!(image.as_raw() == before.1.as_raw(), "{undo}");
    }
}

#[test]
#[ignore = "gpu"]
fn a_new_stroke_or_another_mode_applies_a_held_ocean_ridge() {
    let _gpu = one_gpu_test();
    let mut h = ridge_harness(7);
    let before = all_levels(&h);
    pen_line(&mut h, |_| {});
    wait_held(&mut h);
    h.state_mut().globe.brush.mode = Mode::Raise;
    run_until_idle(&mut h);
    let ridge = all_levels(&h);
    assert!(ridge != before);

    // The second stroke applies the first one, so one undo takes away the
    // second stroke only.
    // The second stroke starts far from the line of the first one.
    h.state_mut().globe.brush.mode = Mode::OceanRidge;
    h.state_mut().globe.brush.ridge_crest_m = -1500.0;
    pen_line(&mut h, |_| {});
    wait_held(&mut h);
    let far = ridge_samples().into_iter().map(|mut sample| {
        let [x, y, z] = sample.dir.unwrap();
        sample.dir = Some(lonlat_to_dir(
            y.atan2(x).to_degrees(),
            z.asin().to_degrees() + 40.0,
        ));
        sample
    });
    pen_line_of(&mut h, far.collect(), |_| {});
    settle(&mut h);
    assert!(all_levels(&h) != ridge);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == ridge);
}

/// The samples of a stroke across the line of `ridge_samples`, which
/// starts and ends within 1.5 brush radii of it.
fn fracture_samples() -> Vec<vale_app::globe::brush::Sample> {
    let places = (0..=28).map(|i| (40.0, -10.0 + 0.5 * f64::from(i)));
    places
        .map(|(lon, lat)| vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(lon, lat)),
            flow: 0.5,
            radius: 0.1,
        })
        .collect()
}

/// The lowest level near each place of `fracture_samples` moved to the
/// longitude `lon`, within 1 degree of longitude.
fn trough_levels(h: &Harness<'static, AppState>, lon: f64) -> Vec<u16> {
    let map = &h.state().globe.map;
    let places = (0..=28).map(|i| -10.0 + 0.5 * f64::from(i));
    places
        .map(|lat| {
            let lons = (-20..=20).map(|k| lon + 0.05 * f64::from(k));
            lons.map(|lon| map.sample(lonlat_to_dir(lon, lat)))
                .min()
                .unwrap()
        })
        .collect()
}

/// The largest difference between two lists of levels.
fn worst_difference(a: &[u16], b: &[u16]) -> u16 {
    a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap()
}

/// The levels of the ridge of `pen_line` with this crest, applied, with the
/// fracture zone of `fracture_samples` or without it.
fn fracture_levels(crest_m: f64, fracture: bool) -> Vec<u16> {
    let mut h = ridge_harness(7);
    h.state_mut().globe.brush.ridge_crest_m = crest_m;
    pen_line(&mut h, |_| {});
    wait_held(&mut h);
    if fracture {
        pen_line_of(&mut h, fracture_samples(), |_| {});
        wait_held(&mut h);
    }
    settle(&mut h);
    all_levels(&h)
}

#[test]
#[ignore = "gpu"]
fn a_fracture_zone_across_a_held_ocean_ridge_deepens_the_ground_along_it() {
    let _gpu = one_gpu_test();
    let mut h = ridge_harness(7);
    pen_line(&mut h, |_| {});
    settle(&mut h);
    let plain = band_levels(&h);
    drop(h);

    let mut h = ridge_harness(7);
    pen_line(&mut h, |_| {});
    wait_held(&mut h);
    let held = canvas_image(&mut h);
    pen_line_of(&mut h, fracture_samples(), |_| {});
    wait_held(&mut h);
    // The ridge stays held, with the new fracture zone.
    let globe = &h.state().globe;
    assert_eq!(globe.holding(), Some(Mode::OceanRidge));
    assert_eq!(globe.fracture_preview().len(), 1);
    assert!(canvas_image(&mut h).as_raw() != held.as_raw());
    settle(&mut h);
    let along = band_levels(&h);
    // The trough of the transform fault follows the boundary that the drawn
    // line snaps to, so it runs along the band near the line. A seeded
    // fracture zone only crosses the band, so the band has more deep places
    // with the drawn line. The trough breaks into pieces, so the count is of
    // places, not a mean.
    let deep = |levels: &[u16]| {
        let mut sorted = levels.to_vec();
        sorted.sort_unstable();
        let median = sorted[sorted.len() / 2];
        levels.iter().filter(|&&l| l + 2500 < median).count()
    };
    assert!(
        deep(&along) > deep(&plain),
        "{} {}",
        deep(&along),
        deep(&plain)
    );
}

/// The levels of `trough_levels` in a band from 38 to 44 degrees of
/// longitude around the line of `fracture_samples`.
fn band_levels(h: &Harness<'static, AppState>) -> Vec<u16> {
    [39.0, 41.0, 43.0]
        .into_iter()
        .flat_map(|lon| trough_levels(h, lon))
        .collect()
}

#[test]
#[ignore = "gpu"]
fn a_fracture_zone_of_a_held_ocean_ridge_stays_after_a_settings_change() {
    let _gpu = one_gpu_test();
    let direct = fracture_levels(-1500.0, true);
    let mut h = ridge_harness(7);
    pen_line(&mut h, |_| {});
    wait_held(&mut h);
    pen_line_of(&mut h, fracture_samples(), |_| {});
    wait_held(&mut h);
    h.state_mut().globe.brush.ridge_crest_m = -1500.0;
    wait_held(&mut h);
    assert_eq!(h.state().globe.fracture_preview().len(), 1);
    settle(&mut h);
    let applied = all_levels(&h);
    let worst = worst_difference(&applied, &direct);
    assert!(worst <= 2, "{worst}");
}

#[test]
#[ignore = "gpu"]
fn undo_takes_away_the_last_fracture_zone_of_a_held_ocean_ridge() {
    let _gpu = one_gpu_test();
    let plain = fracture_levels(-500.0, false);
    let mut h = ridge_harness(7);
    pen_line(&mut h, |_| {});
    wait_held(&mut h);
    pen_line_of(&mut h, fracture_samples(), |_| {});
    wait_held(&mut h);
    assert!(h.state().globe.can_undo());
    assert!(h.state_mut().globe.undo());
    wait_held(&mut h);
    let globe = &h.state().globe;
    assert_eq!(globe.holding(), Some(Mode::OceanRidge));
    assert!(globe.fracture_preview().is_empty());
    settle(&mut h);
    let worst = worst_difference(&all_levels(&h), &plain);
    assert!(worst <= 2, "{worst}");
}

#[test]
#[ignore = "gpu"]
fn a_short_stroke_far_from_a_held_ocean_ridge_applies_it() {
    let _gpu = one_gpu_test();
    let plain = fracture_levels(-500.0, false);
    let mut h = ridge_harness(7);
    pen_line(&mut h, |_| {});
    wait_held(&mut h);
    let far = (0..5).map(|i| vale_app::globe::brush::Sample {
        dir: Some(lonlat_to_dir(50.0 + 0.5 * f64::from(i), 40.0)),
        flow: 0.5,
        radius: 0.1,
    });
    pen_line_of(&mut h, far.collect(), |_| {});
    // The new stroke is held or changed nothing. Without it, the levels
    // are those of the first ridge.
    for _ in 0..400 {
        let globe = &h.state().globe;
        if globe.holding().is_some() || !globe.busy() {
            break;
        }
        h.step();
    }
    assert!(h.state().globe.fracture_preview().is_empty());
    h.state_mut().globe.discard_held();
    run_until_idle(&mut h);
    assert!(all_levels(&h) == plain);
}

/// A harness in the range mode on the empty world, with this seed and this
/// erosion.
fn range_harness(seed: u32, erosion: f64) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    let brush = &mut state.globe.brush;
    brush.mode = Mode::Range;
    brush.erosion = erosion;
    h.run_steps(2);
    h
}

/// Paints the stroke of `ridge_samples` with the pen API, one sample in each
/// frame. `each` runs after each frame of the stroke.
fn pen_line(h: &mut Harness<'static, AppState>, each: impl FnMut(&Harness<'static, AppState>)) {
    pen_line_of(h, ridge_samples(), each);
}

/// Paints the stroke of these samples with the pen API, as `pen_line` does.
fn pen_line_of(
    h: &mut Harness<'static, AppState>,
    samples: Vec<vale_app::globe::brush::Sample>,
    mut each: impl FnMut(&Harness<'static, AppState>),
) {
    h.state_mut().globe.pen_down();
    for sample in samples {
        let globe = &mut h.state_mut().globe;
        globe.pen_sample(sample, std::time::Instant::now());
        h.step();
        each(h);
    }
    h.state_mut().globe.pen_up();
    h.step();
}

/// Puts land north of 8° of latitude, 500 m high, and a rough shelf at
/// 150 m from 8° to 6.5° of latitude, on the sea floor of the heightmap.
fn set_coast(map: &mut vale_terrain::Heightmap) {
    let north = lonlat_to_dir(0.0, 90.0);
    let n = map.face_size();
    let (land, shelf) = (
        Elevation::default().level(500.0),
        Elevation::default().level(-150.0),
    );
    for face in 0..6 {
        for y in 0..n {
            for x in 0..n {
                match angle(map.texel_dir(face, x, y), north).to_degrees() {
                    a if a < 82.0 => map.set(face, x, y, land),
                    a if a < 83.5 => map.set(face, x, y, shelf),
                    _ => {}
                }
            }
        }
    }
}

/// A harness in the margin mode on the empty world, which is deep sea, with
/// the land of `set_coast`.
fn margin_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    let globe = &mut state.globe;
    globe.brush.mode = Mode::Margin;
    let mut map = vale_terrain::Heightmap::new(globe.map.face_size(), globe.map.base());
    set_coast(&mut map);
    globe.set_map(map);
    h.run_steps(2);
    h
}

/// The levels after the stroke of `pen_line`.
fn margin_stroke(h: &mut Harness<'static, AppState>) -> Vec<u16> {
    pen_line(h, |_| {});
    settle(h);
    all_levels(h)
}

#[test]
#[ignore = "gpu"]
fn a_margin_stroke_shows_while_you_paint_and_one_undo_puts_back_the_ground() {
    let _gpu = one_gpu_test();
    let mut h = margin_harness(7);
    let before = all_levels(&h);
    // The same part of a stroke with a ceiling below the ground, which
    // changes nothing.
    let brush = &mut h.state_mut().globe.brush;
    (brush.ceiling_on, brush.ceiling_m) = (true, vale_terrain::DEFAULT_ELEV_MIN);
    uplift_part(&mut h, 12);
    let flat = canvas_with_pointer(&mut h);
    assert!(uplift_stroke_end(&mut h) == before);
    assert!(!h.state().globe.can_undo());
    let before_image = canvas_image(&mut h);

    // While the button is down, the margin shows.
    h.state_mut().globe.brush.ceiling_on = false;
    uplift_part(&mut h, 12);
    assert!(h.state().globe.busy());
    assert!(h.state().globe.holding().is_none());
    let part = canvas_with_pointer(&mut h);
    let changed = part.pixels().zip(flat.pixels()).filter(|(a, b)| a != b);
    let changed = changed.count();
    assert!(changed > 100, "{changed}");
    let after = uplift_stroke_end(&mut h);
    let raised = after.iter().zip(&before).filter(|(a, b)| a > b).count();
    assert!(raised > 100, "{raised}");
    let after_image = canvas_image(&mut h);
    assert!(after_image.as_raw() != before_image.as_raw());

    // One undo step puts back the ground from before the stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == before_image.as_raw(), "the render");
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == after);
    assert!(
        canvas_image(&mut h).as_raw() == after_image.as_raw(),
        "the render"
    );
}

#[test]
#[ignore = "gpu"]
fn a_margin_stroke_gives_the_levels_of_the_cpu_stroke() {
    use vale_app::globe::brush::Stroke;
    use vale_terrain::{Heightmap, MarginStroke};
    let _gpu = one_gpu_test();
    let mut h = margin_harness(7);
    // `a_margin_stroke_erodes_its_slope_after_the_last_stamp` tests the
    // erosion.
    h.state_mut().globe.brush.erosion = 0.0;
    let before = all_levels(&h);
    let app = margin_stroke(&mut h);

    // The same stroke on the CPU.
    let globe = &h.state().globe;
    let (brush, n) = (globe.brush, globe.map.face_size());
    let mut stamps = Vec::new();
    let mut stroke = Stroke::default();
    for sample in ridge_samples() {
        stroke.add_sample(&brush, n, sample, |_| 0, &mut stamps);
    }
    stroke.finish(&brush, n, &mut stamps);
    let spec = brush.margin_spec(globe.world_km, globe.world_seed);
    assert_eq!(spec.seed, 7);
    let mut cpu = Heightmap::new(n, globe.map.base());
    set_coast(&mut cpu);
    let mut start = Heightmap::new(n, globe.map.base());
    set_coast(&mut start);
    let mut margin = MarginStroke::new(spec, n);
    cpu.begin_stroke();
    for s in &stamps {
        let plan = margin.stamp(&start, s.center, s.radius, s.hardness, s.flow);
        cpu.margin(&plan);
    }
    cpu.end_stroke();

    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    let cpu: Vec<u16> = texels
        .map(|(face, x, y)| cpu.get(face, x as i64, y as i64))
        .collect();
    let changed = cpu.iter().zip(&before).filter(|(a, b)| a != b).count();
    assert!(changed > 500, "{changed}");
    let worst = app.iter().zip(&cpu).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
}

/// The plans of the stroke of `margin_stroke` on the ground of
/// `margin_harness`, and that ground.
fn margin_plans(
    h: &Harness<'static, AppState>,
) -> (Vec<vale_terrain::MarginPlan>, vale_terrain::Heightmap) {
    use vale_app::globe::brush::Stroke;
    use vale_terrain::{Heightmap, MarginStroke};
    let globe = &h.state().globe;
    let (brush, n) = (globe.brush, globe.map.face_size());
    let mut stamps = Vec::new();
    let mut stroke = Stroke::default();
    for sample in ridge_samples() {
        stroke.add_sample(&brush, n, sample, |_| 0, &mut stamps);
    }
    stroke.finish(&brush, n, &mut stamps);
    let spec = brush.margin_spec(globe.world_km, globe.world_seed);
    let mut start = Heightmap::new(n, globe.map.base());
    set_coast(&mut start);
    let mut margin = MarginStroke::new(spec, n);
    let plans = stamps
        .iter()
        .map(|s| margin.stamp(&start, s.center, s.radius, s.hardness, s.flow))
        .filter(|plan| !plan.is_empty())
        .collect();
    (plans, start)
}

/// The levels of each texel of a heightmap, in the order of `all_levels`.
fn levels_of_map(map: &vale_terrain::Heightmap) -> Vec<u16> {
    let n = map.face_size();
    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    texels
        .map(|(face, x, y)| map.get(face, x as i64, y as i64))
        .collect()
}

#[test]
#[ignore = "gpu"]
fn a_margin_stroke_erodes_its_slope_after_the_last_stamp() {
    use vale_terrain::{Erosion, erode_margin, margin_window};
    let _gpu = one_gpu_test();
    let mut h = margin_harness(7);
    assert_eq!(h.state().globe.brush.erosion, 0.5);
    let before = all_levels(&h);
    let app = margin_stroke(&mut h);
    assert!(h.state().globe.can_undo());

    // The same stroke on the CPU, with the settings of the erosion of the
    // app.
    let (plans, start) = margin_plans(&h);
    let globe = &h.state().globe;
    let brush = globe.brush;
    let mut margin = start.snapshot();
    margin.begin_stroke();
    for plan in &plans {
        margin.margin(plan);
    }
    margin.end_stroke();
    let window = margin_window(&plans, start.face_size());
    let mut erosion = Erosion::window_alone(&WindowHeights::new(&start, window));
    erosion.set_limits(brush.limits());
    erosion.set_rain(globe.world_rain);
    erosion.set_channel(brush.channel_shape(globe.world_km));
    erosion.set_branching(globe.world_seed, brush.branching);
    let step = erode_margin(&mut erosion, &plans, 0.5);
    assert!(!step.is_empty());
    let mut cpu = margin.snapshot();
    cpu.begin_stroke();
    cpu.erode(&step);
    cpu.end_stroke();
    let (margin, cpu) = (levels_of_map(&margin), levels_of_map(&cpu));

    let changed = cpu.iter().zip(&before).filter(|(a, b)| a != b).count();
    assert!(changed > 500, "{changed}");
    let worst = app.iter().zip(&cpu).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
    // The erosion lowers the slope of the margin and does not raise it.
    let lowered = app.iter().zip(&margin).filter(|(a, m)| a < m).count();
    let deep = app
        .iter()
        .zip(&margin)
        .map(|(a, m)| m.saturating_sub(*a))
        .max();
    assert!(lowered > 50, "{lowered}");
    assert!(deep.unwrap() > 10, "{deep:?}");
    let raised = app
        .iter()
        .zip(&margin)
        .filter(|(a, m)| **a > *m + 2)
        .count();
    assert_eq!(raised, 0);
}

#[test]
#[ignore = "gpu"]
fn one_undo_puts_back_the_ground_from_before_an_eroded_margin_stroke() {
    let _gpu = one_gpu_test();
    let mut h = margin_harness(7);
    let before = all_levels(&h);
    let after = margin_stroke(&mut h);
    assert!(after != before);
    // The eroded stroke differs from the stroke without erosion.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
    h.state_mut().globe.brush.erosion = 0.0;
    let plain = margin_stroke(&mut h);
    assert!(plain != after);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);

    // One undo step holds the whole eroded stroke.
    h.state_mut().globe.brush.erosion = 0.5;
    assert!(margin_stroke(&mut h) == after);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == after);
}

#[test]
#[ignore = "gpu"]
fn a_margin_stroke_does_not_change_the_land() {
    let _gpu = one_gpu_test();
    let mut h = margin_harness(7);
    let before = all_levels(&h);
    let after = margin_stroke(&mut h);
    let sea = Elevation::default().level(0.0);
    let land = before.iter().filter(|&&level| level > sea).count();
    assert!(land > 1000, "{land}");
    let pairs = before.iter().zip(&after);
    let moved = pairs.clone().filter(|(a, b)| **a > sea && a != b).count();
    assert_eq!(moved, 0);
    // The stroke changes the sea floor, and the sea stays sea.
    let changed = pairs.clone().filter(|(a, b)| **a <= sea && a != b).count();
    assert!(changed > 500, "{changed}");
    assert!(pairs.filter(|(a, _)| **a <= sea).all(|(_, b)| *b <= sea));
}

#[test]
#[ignore = "gpu"]
fn two_equal_margin_strokes_with_the_same_seed_give_equal_results() {
    let _gpu = one_gpu_test();
    let mut h = margin_harness(7);
    let before = all_levels(&h);
    let first = margin_stroke(&mut h);
    assert!(first != before);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(margin_stroke(&mut h) == first);

    // A second harness starts from the same ground.
    drop(h);
    let mut h = margin_harness(7);
    assert!(margin_stroke(&mut h) == first);

    // Another seed gives another result.
    drop(h);
    let mut h = margin_harness(8);
    let other = margin_stroke(&mut h);
    assert!(other != before && other != first);
}

/// A harness in the hotspot track mode on the empty world.
fn hotspot_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    state.globe.brush.mode = Mode::Hotspot;
    h.run_steps(2);
    h
}

/// The levels after the stroke of `pen_line`, with the track applied.
fn hotspot_stroke(h: &mut Harness<'static, AppState>) -> Vec<u16> {
    pen_line(h, |_| {});
    settle(h);
    all_levels(h)
}

/// The levels of the stroke of `pen_line` with the settings of the brush,
/// on the CPU: the track, and the track after its erosion.
fn cpu_hotspot(h: &Harness<'static, AppState>) -> (Vec<u16>, Vec<u16>) {
    use vale_app::globe::brush::Stroke;
    use vale_terrain::{Erosion, Heightmap, HotspotLine, erode_hotspot, hotspot_window};
    let globe = &h.state().globe;
    let (brush, n) = (globe.brush, globe.map.face_size());
    let mut stamps = Vec::new();
    let mut stroke = Stroke::default();
    for sample in ridge_samples() {
        stroke.add_sample(&brush, n, sample, |_| 0, &mut stamps);
    }
    stroke.finish(&brush, n, &mut stamps);
    let spec = brush.hotspot_spec(0.1, globe.world_km, globe.world_seed);
    let mut line = HotspotLine::new(spec, n);
    for stamp in &stamps {
        line.push(stamp.center, stamp.flow);
    }
    let start = Heightmap::new(n, globe.map.base());
    line.finish(&start);
    assert!(!line.volcanoes().is_empty());
    let mut track = start.snapshot();
    track.begin_stroke();
    let mut from = 0;
    while from < line.len() {
        let plan = line.plan(from);
        track.hotspot(&plan);
        from = plan.end;
    }
    track.end_stroke();
    let window = hotspot_window(&line, n);
    let mut erosion = Erosion::window_alone(&WindowHeights::new(&start, window));
    erosion.set_limits(brush.limits());
    erosion.set_rain(globe.world_rain);
    erosion.set_channel(brush.channel_shape(globe.world_km));
    erosion.set_branching(globe.world_seed, brush.branching);
    let step = erode_hotspot(&mut erosion, &line, brush.erosion);
    let mut eroded = track.snapshot();
    eroded.begin_stroke();
    eroded.erode(&step);
    eroded.end_stroke();
    (levels_of_map(&track), levels_of_map(&eroded))
}

#[test]
#[ignore = "gpu"]
fn a_hotspot_track_goes_into_the_heightmap_at_pen_up_as_one_undo_step() {
    let _gpu = one_gpu_test();
    let mut h = hotspot_harness(7);
    assert_eq!(h.state().globe.brush.erosion, 0.5);
    let before = (all_levels(&h), canvas_image(&mut h));
    // While the pen draws, only the line shows.
    pen_line(&mut h, |h| {
        let globe = &h.state().globe;
        assert!(globe.holding().is_none());
        assert!(globe.ridge_preview().is_some());
    });
    let globe = &h.state().globe;
    assert!(globe.holding().is_none() && globe.ridge_preview().is_none());
    run_until_idle(&mut h);
    // No card asks for Apply.
    assert!(h.query_all_by_label("Apply").next().is_none());
    assert!(h.query_all_by_label("Discard").next().is_none());
    let after = (all_levels(&h), canvas_image(&mut h));
    assert!(after.1.as_raw() != before.1.as_raw());

    // The track of the CPU, with the erosion of its islands.
    let (track, cpu) = cpu_hotspot(&h);
    let changed = cpu.iter().zip(&before.0).filter(|(a, b)| a != b).count();
    assert!(changed > 2000, "{changed}");
    let worst = after.0.iter().zip(&cpu).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
    let eroded = track.iter().zip(&cpu).filter(|(t, c)| c < t).count();
    assert!(eroded > 10, "{eroded}");

    // One undo puts back the ground from before the stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == after.0);
    assert!(canvas_image(&mut h).as_raw() == after.1.as_raw());
}

#[test]
#[ignore = "gpu"]
fn two_equal_hotspot_strokes_give_equal_results() {
    let _gpu = one_gpu_test();
    let mut h = hotspot_harness(7);
    let before = all_levels(&h);
    let first = hotspot_stroke(&mut h);
    assert!(first != before);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(hotspot_stroke(&mut h) == first);
    // Without erosion, the stroke differs.
    assert!(h.state_mut().globe.undo());
    h.state_mut().globe.brush.erosion = 0.0;
    let plain = hotspot_stroke(&mut h);
    assert!(plain != first && plain != before);

    // A second harness starts from the same ground.
    drop(h);
    let mut h = hotspot_harness(7);
    assert!(hotspot_stroke(&mut h) == first);

    // Another seed gives another result.
    drop(h);
    let mut h = hotspot_harness(8);
    let other = hotspot_stroke(&mut h);
    assert!(other != before && other != first);
}

/// Writes an image of the globe after a hotspot track stroke in the iPad
/// layout, near the islands, for a person to look at.
#[test]
#[ignore]
fn manual_screenshots_of_a_hotspot_track() {
    use vale_app::ui::Layout;
    let _gpu = one_gpu_test();
    let mut state = state();
    state.globe.set_face_size(BRUSH_FACE_SIZE);
    add_height(&mut state);
    state.set_layout(Layout::Pad);
    state.globe.tool = Tool::Brush;
    state.globe.brush.mode = Mode::Hotspot;
    state.globe.preview.graticule = false;
    let size = (1194.0, 834.0);
    let mut h = headless::ui_harness_on(state, size, 1.0, render_state());
    h.set_render_every_step(true);
    h.run_steps(3);
    pen_line(&mut h, |_| {});
    settle(&mut h);
    // The end of the line is the hotspot, at 80° east.
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(77.0, 3.0);
    globe.view.zoom = 9.0;
    h.run_steps(3);
    save(&h.render().unwrap(), "hotspot-pad-islands");
}

#[test]
fn the_brush_panel_has_the_hotspot_track_mode_and_its_settings() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_all_by_label("Plate speed").next().is_none());
    h.get_by_label("Hotspot track").click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(brush.mode, Mode::Hotspot);
    assert!(brush.size_is_fixed());
    assert_eq!(
        (
            brush.hotspot_height_m,
            brush.hotspot_speed_mm,
            brush.hotspot_reefs
        ),
        (4000.0, 90.0, false)
    );
    for name in [
        "Draw the track toward the hotspot.",
        "Radius",
        "Flow",
        "Height",
        "Spacing",
        "Age progression",
        "Plate speed",
        "11 Myr for each 1,000 km",
        "Reefs",
        "Seed",
        "Erosion",
        "Branching",
    ] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    for name in [
        "Hardness",
        "Strength",
        "Lock size",
        "Crest",
        "Apply",
        "Discard",
        "Wind",
        "Rain shadow",
        "Age",
    ] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    // With no age progression, the age of the chain takes the place of the
    // plate speed.
    h.state_mut().globe.brush.hotspot_age_progression = false;
    h.run_steps(2);
    assert!(h.query_all_by_label("Age").next().is_some());
    for name in ["Plate speed", "11 Myr for each 1,000 km"] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
}

/// A harness in the island chain mode on the empty world.
fn island_chain_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    state.globe.brush.mode = Mode::IslandChain;
    h.run_steps(2);
    h
}

/// The levels after the stroke of `pen_line`.
fn island_chain_stroke(h: &mut Harness<'static, AppState>) -> Vec<u16> {
    pen_line(h, |_| {});
    settle(h);
    all_levels(h)
}

#[test]
#[ignore = "gpu"]
fn an_island_chain_goes_into_the_heightmap_at_pen_up_as_one_undo_step() {
    let _gpu = one_gpu_test();
    let mut h = island_chain_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    // While the pen draws, only the line shows.
    pen_line(&mut h, |h| {
        let globe = &h.state().globe;
        assert!(globe.holding().is_none());
        assert!(globe.ridge_preview().is_some());
    });
    let globe = &h.state().globe;
    assert!(globe.holding().is_none() && globe.ridge_preview().is_none());
    run_until_idle(&mut h);
    assert!(h.query_all_by_label("Apply").next().is_none());
    let after = (all_levels(&h), canvas_image(&mut h));
    let changed = after
        .0
        .iter()
        .zip(&before.0)
        .filter(|(a, b)| a != b)
        .count();
    assert!(changed > 2000, "{changed}");
    assert!(after.1.as_raw() != before.1.as_raw());

    // One undo puts back the ground from before the stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == after.0);
    assert!(canvas_image(&mut h).as_raw() == after.1.as_raw());
}

/// The canvas above the card at its bottom.
fn canvas_top(h: &mut Harness<'static, AppState>) -> Vec<u8> {
    let image = canvas_image(h);
    let rows = image.height().saturating_sub(100);
    image::imageops::crop_imm(&image, 0, 0, image.width(), rows)
        .to_image()
        .into_raw()
}

#[test]
#[ignore = "gpu"]
fn cancel_stops_an_island_chain_with_no_change() {
    use vale_app::globe::Finish;
    use vale_app::ui::panels::CANCEL_FINISH;
    let _gpu = one_gpu_test();
    let mut h = island_chain_harness(7);
    let globe = &mut h.state_mut().globe;
    globe.finish_show = std::time::Duration::ZERO;
    globe.set_rivers_sync(true);
    globe.hold_island_erosion(true);
    let before = (
        all_levels(&h),
        canvas_image(&mut h),
        h.state().globe.edits(),
    );
    pen_line(&mut h, |_| {});
    h.run_steps(2);
    // The laid chain shows, and its erosion waits.
    let globe = &h.state().globe;
    assert_eq!(globe.finishing(), Some(Finish::Eroding));
    assert!(globe.can_cancel_finish());
    let top = canvas_top(&mut h);
    let rows = before.1.height().saturating_sub(100);
    let old_top = image::imageops::crop_imm(&before.1, 0, 0, before.1.width(), rows);
    assert!(top != old_top.to_image().into_raw());

    h.get_by_label(CANCEL_FINISH).click();
    h.step();
    h.state_mut().globe.hold_island_erosion(false);
    run_until_idle(&mut h);
    let globe = &h.state().globe;
    assert!(globe.finishing().is_none() && !globe.can_cancel_finish());
    assert!(!globe.can_undo());
    assert_eq!(globe.edits(), before.2);
    assert!(all_levels(&h) == before.0);
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
    assert!(h.query_by_label(CANCEL_FINISH).is_none());
}

#[test]
#[ignore = "gpu"]
fn two_equal_island_chain_strokes_give_equal_results() {
    let _gpu = one_gpu_test();
    let mut h = island_chain_harness(7);
    let before = all_levels(&h);
    let first = island_chain_stroke(&mut h);
    assert!(first != before);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(island_chain_stroke(&mut h) == first);

    // A second harness starts from the same ground.
    drop(h);
    let mut h = island_chain_harness(7);
    assert!(island_chain_stroke(&mut h) == first);

    // Another seed gives another result.
    drop(h);
    let mut h = island_chain_harness(8);
    let other = island_chain_stroke(&mut h);
    assert!(other != before && other != first);
}

#[test]
fn the_brush_panel_has_the_island_chain_mode_and_its_settings() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_all_by_label("Land").next().is_none());
    h.get_by_label("Island chain").click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(brush.mode, Mode::IslandChain);
    assert!(brush.size_is_fixed());
    assert_eq!(
        (brush.islands_height_m, brush.islands_land),
        (vale_terrain::ISLANDS_HEIGHT_M, vale_terrain::ISLANDS_LAND)
    );
    for name in [
        "Draw the line of the chain.",
        "Radius",
        "Flow",
        "Height",
        "Land",
        "Seed",
        "Erosion",
        "Branching",
    ] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    for name in [
        "Hardness",
        "Strength",
        "Lock size",
        "Plate speed",
        "Apply",
        "Discard",
        "Wind",
        "Rain shadow",
    ] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
}

#[test]
#[ignore = "gpu"]
fn a_range_stroke_gives_the_levels_of_the_cpu_range() {
    use vale_app::globe::brush::Stroke;
    use vale_terrain::{Heightmap, RangeLine};
    let _gpu = one_gpu_test();
    let mut h = range_harness(7, 0.0);
    let before = all_levels(&h);
    pen_line(&mut h, |_| {});
    settle(&mut h);
    let app = all_levels(&h);

    // The same line on the CPU.
    let globe = &h.state().globe;
    let (brush, n) = (globe.brush, globe.map.face_size());
    let mut stamps = Vec::new();
    let mut stroke = Stroke::default();
    for sample in ridge_samples() {
        stroke.add_sample(&brush, n, sample, |_| 0, &mut stamps);
    }
    stroke.finish(&brush, n, &mut stamps);
    let spec = brush.range_spec(0.1, globe.world_km, globe.world_seed);
    assert_eq!(spec.seed, 7);
    let mut line = RangeLine::new(spec, n);
    for stamp in &stamps {
        // The flow of a mouse gives the full height.
        assert_eq!(stamp.flow, 1.0);
        line.push(stamp.center, stamp.flow);
    }
    assert!(line.len() > 20, "{}", line.len());
    let mut cpu = Heightmap::new(n, globe.map.base());
    cpu.begin_stroke();
    let mut from = 0;
    while from < line.len() {
        let plan = line.plan(from);
        cpu.range(&plan);
        from = plan.end;
    }
    cpu.end_stroke();

    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    let cpu: Vec<u16> = texels
        .map(|(face, x, y)| cpu.get(face, x as i64, y as i64))
        .collect();
    let changed = cpu.iter().zip(&before).filter(|(a, b)| a != b).count();
    assert!(changed > 2000, "{changed}");
    // The belt is on two faces.
    let on_face = |face: usize| cpu[face * n * n..][..n * n] != before[face * n * n..][..n * n];
    assert!((0..6).filter(|face| on_face(*face)).count() >= 2);
    let worst = app.iter().zip(&cpu).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
    // The top is near the height of the brush above the ground.
    let base = globe.map.base();
    let height = Elevation::default().level(brush.strength_m) - Elevation::default().level(0.0);
    let top = *app.iter().max().unwrap();
    assert!(top > base + height / 2 && top <= base + height, "{top}");
}

#[test]
#[ignore = "gpu"]
fn painting_does_not_wait_for_the_erode_steps_of_a_range() {
    const N: usize = 2048;
    let _gpu = one_gpu_test();
    // The steps of a large heightmap take more than one frame.
    let mut h = island_harness(N, 0.35, 1.0);
    let state = h.state_mut();
    state.doc.project.world.seed = 7;
    let globe = &mut state.globe;
    globe.set_rivers_sync(false);
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Range;
    globe.brush.erosion = 1.0;
    h.step();
    settle_rivers(&mut h);
    let before = all_levels(&h);
    // The frames in which a step was in work from start to end, and the
    // GPU still got new plans of the line.
    let (mut busy, mut painted) = (0, 0);
    let mut last = (false, 0);
    pen_line(&mut h, |h| {
        let globe = &h.state().globe;
        let pending = globe.erode_pending();
        let plans = globe.stats.last().unwrap().stamps.count;
        if last.0 && pending {
            busy += 1;
            if plans > last.1 {
                painted += 1;
            }
        }
        last = (pending, plans);
    });
    assert!(busy > 0 && painted > 0, "{busy} {painted}");
    // The stroke ends after its last step.
    let mut frames = 0;
    while h.state().globe.busy() {
        h.step();
        frames += 1;
        assert!(frames < 4000, "the stroke did not end");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let globe = &h.state().globe;
    assert!(!globe.erode_pending());
    assert!(globe.can_undo());
    assert!(all_levels(&h) != before);
    assert_eq!(h.state().globe.stats.last().unwrap().id, 1);
}

#[test]
#[ignore = "gpu"]
fn one_undo_puts_back_the_ground_from_before_a_range_stroke() {
    let _gpu = one_gpu_test();
    let raised = uplift_stroke(&mut range_harness(7, 0.0));
    let mut h = range_harness(7, 0.5);
    let before = (all_levels(&h), canvas_image(&mut h));
    let range = (uplift_stroke(&mut h), canvas_image(&mut h));
    assert!(range.0 != before.0);
    assert!(range.1.as_raw() != before.1.as_raw());
    // The plans and the erode steps are one stroke, and the steps lower the
    // range.
    assert_eq!(h.state().globe.stats.last().unwrap().id, 1);
    let sum = |levels: &[u16]| levels.iter().map(|&l| u64::from(l)).sum::<u64>();
    assert!(sum(&range.0) < sum(&raised));

    assert!(h.state_mut().globe.undo());
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == before.1.as_raw(), "the render");

    assert!(h.state_mut().globe.redo());
    assert!(all_levels(&h) == range.0);
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == range.1.as_raw(), "the render");
}

#[test]
#[ignore = "gpu"]
fn two_equal_range_strokes_with_the_same_seed_give_equal_results() {
    let _gpu = one_gpu_test();
    let mut h = range_harness(7, 0.5);
    assert_eq!(h.state().globe.world_seed, 7);
    let before = all_levels(&h);
    let first = uplift_stroke(&mut h);
    assert!(first != before);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(uplift_stroke(&mut h) == first);

    // A second harness starts from the same ground.
    drop(h);
    let mut h = range_harness(7, 0.5);
    assert!(all_levels(&h) == before);
    assert!(uplift_stroke(&mut h) == first);

    // Another seed gives another result.
    drop(h);
    let mut h = range_harness(8, 0.5);
    assert!(all_levels(&h) == before);
    let other = uplift_stroke(&mut h);
    assert!(other != before && other != first);
}

#[test]
fn the_brush_panel_has_the_range_mode_and_its_sliders() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    for name in ["Height", "Spacing", "Seed", "Erosion"] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    h.get_by_label("Range").click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(brush.mode, Mode::Range);
    assert_eq!(brush.range_spacing_km, 30.0);
    for name in [
        "Radius",
        "Flow",
        "Height",
        "Spacing",
        "Seed",
        "Erosion",
        "Wind",
        "Rain shadow",
        "Floor",
        "Ceiling",
    ] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    for name in ["Hardness", "Strength", "Angle", "Crest", "Scale"] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    // The sliders set the spacing and the seed of the world.
    set_slider(&mut h, "Spacing", 120.0);
    set_slider(&mut h, "Seed", 42.0);
    let s = h.state();
    assert_eq!(s.globe.brush.range_spacing_km, 120.0);
    assert_eq!(s.doc.project.world.seed, 42);
}

/// A harness in the basin mode on the empty world, with this seed.
fn basin_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let state = h.state_mut();
    // The sea is outside a basin, so the basin tests are on land. The fill
    // is not an undo step of the tests.
    state.globe.map.fill(Elevation::default().level(300.0));
    state.globe.map.set_undo_steps(false);
    state.globe.map.set_undo_steps(true);
    state.doc.project.world.seed = seed;
    state.globe.brush.mode = Mode::Basin;
    h.run_steps(2);
    h
}

/// The radius of the brush of the basin tests, in radians.
const BASIN_RADIUS: f64 = 0.2;

/// The samples of a stroke of the basin tests along a line of latitude
/// `lat`, from `from` to `to` degrees of longitude, with a brush of
/// `radius` radians.
fn basin_samples(from: f64, to: f64, lat: f64, radius: f64) -> Vec<vale_app::globe::brush::Sample> {
    let steps = (to - from).abs().ceil() as usize;
    (0..=steps)
        .map(|k| vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(
                from + (to - from) * k as f64 / steps as f64,
                lat,
            )),
            flow: 0.5,
            radius,
        })
        .collect()
}

/// The samples of the area of the basin tests, around the line of
/// `ridge_samples`.
fn basin_area_samples() -> Vec<vale_app::globe::brush::Sample> {
    basin_samples(15.0, 85.0, 0.0, BASIN_RADIUS)
}

/// Paints a stroke of these samples with `paint` in the basin mode, and
/// runs frames until the basin is held and follows its strokes, or until
/// the stroke ends.
fn basin_stroke(
    h: &mut Harness<'static, AppState>,
    paint: AreaPaint,
    samples: Vec<vale_app::globe::brush::Sample>,
) {
    h.state_mut().globe.brush.area_paint = paint;
    pen_line_of(h, samples, |_| {});
    for _ in 0..1000 {
        std::thread::sleep(std::time::Duration::from_millis(2));
        h.step();
        let globe = &h.state().globe;
        if globe.held_idle() || !globe.busy() {
            h.run_steps(2);
            return;
        }
    }
    panic!("the basin stroke did not end");
}

/// Paints the area of the basin tests, and waits for its held basin.
fn basin_area(h: &mut Harness<'static, AppState>) {
    basin_stroke(h, AreaPaint::Add, basin_area_samples());
    assert_eq!(h.state().globe.holding(), Some(Mode::Basin));
}

/// Paints the area of the basin tests and the river of `ridge_samples` in
/// it, and waits for the held basin.
fn basin_with_river(h: &mut Harness<'static, AppState>) {
    basin_area(h);
    basin_stroke(h, AreaPaint::River, ridge_samples());
    assert_eq!(h.state().globe.basin_rivers(), 1);
}

/// The places and the pressures of the points of a basin stroke of these
/// samples with `paint`, on the CPU.
fn basin_points(
    h: &Harness<'static, AppState>,
    paint: AreaPaint,
    samples: Vec<vale_app::globe::brush::Sample>,
) -> Vec<(V3, f64)> {
    use vale_app::globe::brush::{BrushSettings, Stroke};
    let globe = &h.state().globe;
    let brush = BrushSettings {
        area_paint: paint,
        ..globe.brush
    };
    let n = globe.map.face_size();
    let mut stamps = Vec::new();
    let mut stroke = Stroke::default();
    for sample in samples {
        stroke.add_sample(&brush, n, sample, |_| 0, &mut stamps);
    }
    stroke.finish(&brush, n, &mut stamps);
    stamps
        .iter()
        .map(|stamp| (stamp.center, stamp.flow))
        .collect()
}

/// The levels of the CPU basin on `ground` of the area of these strokes and
/// the rivers of these samples.
fn cpu_basin(
    h: &Harness<'static, AppState>,
    ground: &vale_terrain::Heightmap,
    strokes: &[(AreaPaint, Vec<vale_app::globe::brush::Sample>)],
    rivers: &[Vec<vale_app::globe::brush::Sample>],
) -> Vec<u16> {
    use vale_app::globe::area::{band, combine, ring_dirs};
    use vale_terrain::BasinLine;
    let mut area = Vec::new();
    let mut anchor = None;
    for (paint, samples) in strokes {
        let points = basin_points(h, *paint, samples.clone());
        let anchor = *anchor.get_or_insert(points[0].0);
        let radius = samples[0].radius;
        let band = band(&points, radius);
        let subtract = *paint == AreaPaint::Subtract;
        area = combine(&area, (&band, radius), subtract, anchor);
    }
    let globe = &h.state().globe;
    let (brush, n, km) = (globe.brush, globe.map.face_size(), globe.world_km);
    let spec = brush.basin_spec(km, globe.world_seed, globe.world_rain);
    assert_eq!(spec.seed, 7);
    let mut line = BasinLine::new(spec, &ring_dirs(&area), n);
    for samples in rivers {
        line.begin_river();
        for (dir, _) in basin_points(h, AreaPaint::River, samples.clone()) {
            line.push(dir);
        }
    }
    let mut cpu = ground.snapshot();
    cpu.basin(&vale_terrain::basin(ground, &line));
    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    texels
        .map(|(face, x, y)| cpu.get(face, x as i64, y as i64))
        .collect()
}

#[test]
#[ignore = "gpu"]
fn an_area_stroke_makes_a_held_basin_with_a_main_river() {
    let _gpu = one_gpu_test();
    let mut h = basin_harness(7);
    let ground = h.state().globe.map.snapshot();
    let before = (all_levels(&h), canvas_image(&mut h));
    // The band shows while the pen paints.
    let mut band = false;
    pen_line_of(&mut h, basin_area_samples(), |h| {
        std::thread::sleep(std::time::Duration::from_millis(5));
        let preview = h.state().globe.area_preview().expect("the band");
        band |= !preview.band.is_empty();
    });
    assert!(band);
    wait_held(&mut h);
    let globe = &h.state().globe;
    assert_eq!(globe.holding(), Some(Mode::Basin));
    assert_eq!(globe.basin_rivers(), 0);
    let preview = globe.area_preview().expect("the area");
    assert!(!preview.outline.is_empty() && preview.band.is_empty());
    assert!(preview.rivers.is_empty());
    // The held basin shows on the GPU only.
    assert!(all_levels(&h) == before.0);
    assert!(canvas_image(&mut h).as_raw() != before.1.as_raw());

    h.state_mut().globe.apply_held();
    run_until_idle(&mut h);
    let globe = &h.state().globe;
    assert!(globe.holding().is_none() && globe.area_preview().is_none());
    // The area with no drawn river gets a main river.
    let cpu = cpu_basin(&h, &ground, &[(AreaPaint::Add, basin_area_samples())], &[]);
    assert!(cpu != before.0);
    assert!(all_levels(&h) == cpu);
    // The basin is one undo step.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn a_river_stroke_adds_a_river_and_makes_the_basin_again() {
    let _gpu = one_gpu_test();
    let mut h = basin_harness(7);
    let ground = h.state().globe.map.snapshot();
    let before = all_levels(&h);
    basin_area(&mut h);
    let area = canvas_image(&mut h);
    // The river shows while the pen draws it, and a tap draws no river.
    h.state_mut().globe.brush.area_paint = AreaPaint::River;
    pen_line_of(&mut h, ridge_samples(), |h| {
        let preview = h.state().globe.area_preview().expect("the basin");
        assert_eq!(preview.rivers.len(), 1);
    });
    wait_held(&mut h);
    basin_stroke(&mut h, AreaPaint::River, ridge_samples()[..1].to_vec());
    let globe = &h.state().globe;
    assert_eq!(globe.holding(), Some(Mode::Basin));
    assert_eq!(globe.basin_rivers(), 1);
    let preview = globe.area_preview().expect("the basin");
    assert!(preview.rivers.len() == 1 && preview.rivers[0].len() > 5);
    assert!(all_levels(&h) == before);
    assert!(canvas_image(&mut h).as_raw() != area.as_raw());

    h.state_mut().globe.apply_held();
    run_until_idle(&mut h);
    let strokes = [(AreaPaint::Add, basin_area_samples())];
    let cpu = cpu_basin(&h, &ground, &strokes, &[ridge_samples()]);
    assert!(cpu != cpu_basin(&h, &ground, &strokes, &[]));
    assert!(all_levels(&h) == cpu);
    // The area and the river are one stroke and one undo step.
    assert_eq!(h.state().globe.stats.last().unwrap().id, 1);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn a_subtract_stroke_cuts_the_basin_area_and_an_empty_area_puts_back_the_ground() {
    let _gpu = one_gpu_test();
    let mut h = basin_harness(7);
    let ground = h.state().globe.map.snapshot();
    let before = all_levels(&h);
    let cut = basin_samples(65.0, 95.0, 0.0, BASIN_RADIUS);
    basin_area(&mut h);
    // While the pen is down, the cut shows in the outline of the area, and
    // the band does not show.
    let held = h.state().globe.area_preview().expect("the area").outline;
    let mut cut_shown = false;
    h.state_mut().globe.brush.area_paint = AreaPaint::Subtract;
    pen_line_of(&mut h, cut.clone(), |h| {
        std::thread::sleep(std::time::Duration::from_millis(5));
        let preview = h.state().globe.area_preview().expect("the area");
        assert!(preview.band.is_empty());
        cut_shown |= preview.outline != held;
    });
    assert!(cut_shown);
    wait_held(&mut h);
    assert_eq!(h.state().globe.holding(), Some(Mode::Basin));
    h.state_mut().globe.apply_held();
    run_until_idle(&mut h);
    let area = (AreaPaint::Add, basin_area_samples());
    let strokes = [area.clone(), (AreaPaint::Subtract, cut)];
    let cpu = cpu_basin(&h, &ground, &strokes, &[]);
    assert!(cpu != cpu_basin(&h, &ground, &[area], &[]));
    assert!(all_levels(&h) == cpu);
    drop(h);

    // A stroke that takes away the whole area puts back the ground, and
    // the basin stays held.
    let mut h = basin_harness(7);
    basin_area(&mut h);
    let all = basin_samples(0.0, 100.0, 0.0, 1.5 * BASIN_RADIUS);
    basin_stroke(&mut h, AreaPaint::Subtract, all);
    let globe = &h.state().globe;
    assert_eq!(globe.holding(), Some(Mode::Basin));
    assert!(globe.area_preview().unwrap().outline.is_empty());
    // Apply reads the texels of the GPU back.
    h.state_mut().globe.apply_held();
    run_until_idle(&mut h);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn a_river_or_subtract_stroke_with_no_basin_area_changes_nothing() {
    let _gpu = one_gpu_test();
    let mut h = basin_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    for paint in [AreaPaint::River, AreaPaint::Subtract] {
        basin_stroke(&mut h, paint, ridge_samples());
        run_until_idle(&mut h);
        let globe = &h.state().globe;
        assert!(globe.holding().is_none(), "{paint:?}");
        assert!(globe.area_preview().is_none(), "{paint:?}");
        assert!(!globe.can_undo(), "{paint:?}");
        assert!(all_levels(&h) == before.0, "{paint:?}");
        assert!(
            canvas_image(&mut h).as_raw() == before.1.as_raw(),
            "{paint:?}"
        );
    }
}

/// An undo or a redo of the held basin, and the frames until its basin
/// arrives.
fn basin_step(h: &mut Harness<'static, AppState>, redo: bool) {
    let globe = &mut h.state_mut().globe;
    assert!(if redo { globe.redo() } else { globe.undo() });
    wait_held(h);
    assert_eq!(h.state().globe.holding(), Some(Mode::Basin));
}

/// The samples of the rivers of the undo tests.
fn basin_river(lat: f64) -> Vec<vale_app::globe::brush::Sample> {
    basin_samples(20.0, 55.0, lat, BASIN_RADIUS)
}

#[test]
#[ignore = "gpu"]
fn undo_and_redo_take_back_and_paint_again_the_strokes_of_a_held_basin() {
    let _gpu = one_gpu_test();
    let mut h = basin_harness(7);
    let ground = h.state().globe.map.snapshot();
    let before = all_levels(&h);
    let cut = basin_samples(70.0, 95.0, 0.0, BASIN_RADIUS);
    basin_area(&mut h);
    basin_stroke(&mut h, AreaPaint::Subtract, cut.clone());
    basin_stroke(&mut h, AreaPaint::River, basin_river(-3.0));
    assert_eq!(h.state().globe.basin_rivers(), 1);
    assert!(!h.state().globe.can_redo());
    // An undo takes back the last stroke, a river or a change of the area,
    // and a redo paints it again. The heightmap does not change.
    basin_step(&mut h, false);
    assert_eq!(h.state().globe.basin_rivers(), 0);
    basin_step(&mut h, false);
    let globe = &h.state().globe;
    assert!(globe.can_undo() && globe.can_redo());
    basin_step(&mut h, true);
    let globe = &h.state().globe;
    assert!(globe.can_redo() && globe.basin_rivers() == 0);
    assert!(all_levels(&h) == before && !globe.map.can_undo());
    // Apply puts the basin of the strokes before the undo into the
    // heightmap, as one undo step.
    h.state_mut().globe.apply_held();
    run_until_idle(&mut h);
    let strokes = [
        (AreaPaint::Add, basin_area_samples()),
        (AreaPaint::Subtract, cut),
    ];
    assert!(all_levels(&h) == cpu_basin(&h, &ground, &strokes, &[]));
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before && !h.state().globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn an_undo_of_the_first_basin_stroke_puts_back_the_ground_and_ends_the_basin() {
    let _gpu = one_gpu_test();
    let mut h = basin_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    basin_area(&mut h);
    assert!(h.state_mut().globe.undo());
    run_until_idle(&mut h);
    let globe = &h.state().globe;
    assert!(globe.holding().is_none() && globe.area_preview().is_none());
    assert!(!globe.can_undo() && !globe.can_redo());
    assert!(all_levels(&h) == before.0);
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
}

#[test]
#[ignore = "gpu"]
fn a_new_basin_stroke_after_an_undo_drops_the_redo() {
    let _gpu = one_gpu_test();
    let mut h = basin_harness(7);
    let ground = h.state().globe.map.snapshot();
    basin_area(&mut h);
    basin_stroke(&mut h, AreaPaint::River, basin_river(-3.0));
    basin_step(&mut h, false);
    assert!(h.state().globe.can_redo());
    basin_stroke(&mut h, AreaPaint::River, basin_river(3.0));
    let globe = &h.state().globe;
    assert!(!globe.can_redo() && globe.basin_rivers() == 1);
    h.state_mut().globe.apply_held();
    run_until_idle(&mut h);
    let strokes = [(AreaPaint::Add, basin_area_samples())];
    let cpu = cpu_basin(&h, &ground, &strokes, &[basin_river(3.0)]);
    assert!(all_levels(&h) == cpu);
}

#[test]
#[ignore = "gpu"]
fn a_held_basin_follows_the_settings_until_it_is_applied() {
    let _gpu = one_gpu_test();
    // The basin of a stroke with the second height.
    let mut h = basin_harness(7);
    let height = 0.5 * h.state().globe.brush.strength_m;
    h.state_mut().globe.brush.strength_m = height;
    basin_with_river(&mut h);
    settle(&mut h);
    let direct = all_levels(&h);
    drop(h);

    let mut h = basin_harness(7);
    let before = all_levels(&h);
    basin_with_river(&mut h);
    let globe = &h.state().globe;
    assert_eq!(globe.holding(), Some(Mode::Basin));
    // The lines stay on the canvas while the basin is held.
    assert!(globe.area_preview().is_some());
    assert!(all_levels(&h) == before);
    let first = canvas_image(&mut h);
    h.state_mut().globe.brush.strength_m = height;
    wait_held(&mut h);
    assert!(all_levels(&h) == before);
    assert!(canvas_image(&mut h).as_raw() != first.as_raw());

    h.state_mut().globe.apply_held();
    run_until_idle(&mut h);
    assert!(h.state().globe.area_preview().is_none());
    assert!(all_levels(&h) == direct);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
}

#[test]
#[ignore = "gpu"]
fn another_mode_or_tool_applies_a_held_basin() {
    let _gpu = one_gpu_test();
    for change in [
        (|g: &mut vale_app::globe::Globe| g.brush.mode = Mode::Range) as fn(&mut _),
        |g| g.tool = Tool::Pan,
    ] {
        let mut h = basin_harness(7);
        let ground = h.state().globe.map.snapshot();
        let before = all_levels(&h);
        basin_with_river(&mut h);
        let strokes = [(AreaPaint::Add, basin_area_samples())];
        let cpu = cpu_basin(&h, &ground, &strokes, &[ridge_samples()]);
        change(&mut h.state_mut().globe);
        run_until_idle(&mut h);
        let globe = &h.state().globe;
        assert!(globe.holding().is_none());
        assert!(globe.area_preview().is_none());
        let app = all_levels(&h);
        assert!(app != before);
        assert!(app == cpu);
        // The basin is one undo step.
        assert!(h.state_mut().globe.undo());
        h.run_steps(2);
        assert!(all_levels(&h) == before);
    }
}

#[test]
#[ignore = "gpu"]
fn painting_does_not_wait_for_the_basin() {
    let _gpu = one_gpu_test();
    let mut h = basin_harness(7);
    h.state_mut().globe.set_rivers_sync(false);
    let before = all_levels(&h);
    pen_line_of(&mut h, basin_area_samples(), |_| {});
    // The river stroke starts while the worker makes the basin of the
    // area.
    h.state_mut().globe.brush.area_paint = AreaPaint::River;
    pen_line(&mut h, |_| {});
    assert_eq!(h.state().globe.basin_rivers(), 1);
    // The frames that run while the worker makes the basin.
    let mut waited = 0;
    let mut frames = 0;
    while h.state().globe.busy() {
        if h.state().globe.basin_pending() {
            waited += 1;
        }
        if h.state().globe.held_idle() {
            h.state_mut().globe.apply_held();
        }
        h.step();
        frames += 1;
        assert!(frames < 4000, "the stroke did not end");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(waited > 0, "{waited}");
    let globe = &h.state().globe;
    assert!(!globe.basin_pending());
    assert!(globe.can_undo());
    assert!(all_levels(&h) != before);
    assert_eq!(globe.stats.last().unwrap().id, 1);
}

#[test]
#[ignore = "gpu"]
fn one_undo_puts_back_the_ground_from_before_a_basin_stroke() {
    let _gpu = one_gpu_test();
    let mut h = basin_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    // A mouse stroke paints the area, and then the basin is applied.
    let basin = (uplift_stroke(&mut h), canvas_image(&mut h));
    assert!(basin.0 != before.0);
    assert!(basin.1.as_raw() != before.1.as_raw());
    assert_eq!(h.state().globe.stats.last().unwrap().id, 1);

    assert!(h.state_mut().globe.undo());
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == before.1.as_raw(), "the render");

    assert!(h.state_mut().globe.redo());
    assert!(all_levels(&h) == basin.0);
    let image = canvas_image(&mut h);
    assert!(image.as_raw() == basin.1.as_raw(), "the render");
}

#[test]
fn the_brush_panel_has_the_basin_mode_and_its_sliders() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_all_by_label("Density").next().is_none());
    h.get_by_label("Basin").click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(brush.mode, Mode::Basin);
    assert_eq!(brush.basin_density_km, 20.0);
    for name in [
        "Radius",
        "Height",
        "Density",
        "Age",
        "Lakes",
        "River cut",
        "Deposition",
        "Uplift",
        "Erosion",
        "Branching",
        "Seed",
        "Wind",
        "Rain shadow",
        "Floor",
        "Ceiling",
    ] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    // The pressure sets the radius of the band, so the mode has no flow.
    for name in [
        "Hardness",
        "Flow",
        "Spacing",
        "Channel width",
        "Floodplain",
        "Strength",
        "Apply",
    ] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    // The sliders set the density and the seed of the world.
    set_slider(&mut h, "Density", 120.0);
    set_slider(&mut h, "Seed", 42.0);
    let s = h.state();
    assert_eq!(s.globe.brush.basin_density_km, 120.0);
    assert_eq!(s.doc.project.world.seed, 42);
}

#[test]
fn the_brush_panel_has_the_compress_mode_and_its_sliders() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_all_by_label("Feather").next().is_none());
    h.get_by_label("Compress").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Compress);
    for name in [
        "Radius", "Target", "Curve", "Feather", "Add", "Subtract", "Floor", "Ceiling",
    ] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    // The pressure sets the radius of the band, so the mode has no flow.
    for name in [
        "Hardness",
        "Flow",
        "Strength",
        "Seed",
        "Erosion",
        "Deposition",
        "Apply",
    ] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    set_slider(&mut h, "Feather", 120.0);
    assert_eq!(h.state().globe.brush.compress_feather_km, 120.0);
}

/// A harness with an ocean ridge on the empty world, for the screenshots.
/// The stroke is 8,000 km long with a bend, and the brush radius is 1,000
/// km. `edit` changes the default brush.
fn ridge_shot(
    seed: u32,
    edit: impl Fn(&mut vale_app::globe::brush::BrushSettings),
) -> Harness<'static, AppState> {
    let mut state = state();
    state.globe.set_face_size(2048);
    state.doc.project.world.seed = seed;
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (1400.0, 1000.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(3);
    let globe = &mut h.state_mut().globe;
    globe.preview.graticule = false;
    globe.brush.mode = Mode::OceanRidge;
    edit(&mut globe.brush);
    h.run_steps(2);
    let world_km = h.state().globe.world_km;
    h.state_mut().globe.pen_down();
    for i in 0..=72 {
        let (lon, lat) = ridge_shot_place(f64::from(i) / 72.0);
        let sample = vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(lon, lat)),
            flow: 0.5,
            radius: 1000.0 / world_km,
        };
        let globe = &mut h.state_mut().globe;
        globe.pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    h.step();
    settle(&mut h);
    h
}

/// Saves the canvas with the full stroke and with the bend of the stroke,
/// each in the stepped tints and in grey.
fn save_ridge_shots(h: &mut Harness<'static, AppState>, name: &str) {
    let views = [("", (0.0, 0.0), 1.6), ("-near", (-16.0, -9.0), 4.0)];
    for (view, (lon, lat), zoom) in views {
        for (grey, tail) in [(false, ""), (true, "-grey")] {
            let globe = &mut h.state_mut().globe;
            globe.view = GlobeView::centered(lon, lat);
            globe.view.zoom = zoom;
            globe.preview.display = if grey {
                vale_store::RasterDisplay::Grey
            } else {
                vale_store::RasterDisplay::Bands
            };
            save(&canvas_image(h), &format!("{name}{view}{tail}"));
        }
    }
}

/// Writes images of an ocean ridge on the empty world, for a person to look
/// at: one ridge with the default settings, and one with a crest above the
/// sea.
#[test]
#[ignore]
fn manual_screenshots_of_an_ocean_ridge() {
    let _gpu = one_gpu_test();
    let mut h = ridge_shot(7, |_| {});
    save_ridge_shots(&mut h, "ocean-ridge-default");
    drop(h);
    let mut h = ridge_shot(7, |brush| brush.ridge_crest_m = RIDGE_SHOT_CREST_M);
    save_ridge_shots(&mut h, "ocean-ridge");
}

/// The place of the stroke of the ridge pictures at `t` from 0 to 1, in
/// degrees of longitude and latitude. The stroke is 8,000 km long on a world
/// of 6,371 km, and it has a bend.
fn ridge_shot_place(t: f64) -> (f64, f64) {
    let lat = 14.0 * (std::f64::consts::PI * (t - 0.5)).sin();
    (-36.0 + 72.0 * t, lat)
}

/// A picture of a part of a heightmap in the equirectangular projection.
/// `window` is the west, south, east, and north limit in degrees. `color`
/// gives the color of a pixel from the elevation in meters and from the
/// shade of the ground, from 0 to 1, with the light from the north-west.
fn map_picture(
    map: &vale_terrain::Heightmap,
    window: [f64; 4],
    width: u32,
    color: impl Fn(f64, f64) -> [u8; 3],
) -> image::RgbaImage {
    let [west, south, east, north] = window;
    let step = (east - west) / f64::from(width);
    let height = ((north - south) / step) as u32;
    let meters = |x: i64, y: i64| {
        let (lon, lat) = (
            west + (x as f64 + 0.5) * step,
            north - (y as f64 + 0.5) * step,
        );
        // The mean of 4 places in the pixel.
        let places = [(-0.25, -0.25), (0.25, -0.25), (-0.25, 0.25), (0.25, 0.25)];
        let levels = places.map(|(dx, dy)| {
            let dir = lonlat_to_dir(lon + dx * step, lat + dy * step);
            Elevation::default().meters(map.sample(dir))
        });
        levels.iter().sum::<f64>() / 4.0
    };
    // The heights are 40 times higher for the shade.
    let km = step.to_radians() * 6371.0;
    let slope = |a: f64, b: f64| 40.0 * (a - b) / (2000.0 * km);
    image::RgbaImage::from_fn(width, height, |x, y| {
        let (x, y) = (i64::from(x), i64::from(y));
        let east = slope(meters(x + 1, y), meters(x - 1, y));
        let south = slope(meters(x, y + 1), meters(x, y - 1));
        let shade = 0.55 * (1.0 + east + south) / (1.0 + east * east + south * south).sqrt();
        let [r, g, b] = color(meters(x, y), shade.clamp(0.0, 1.0));
        image::Rgba([r, g, b, 255])
    })
}

/// Writes pictures of an ocean ridge that the CPU lays on the empty world,
/// for a person to look at: the stepped tints, the elevation in grey, the
/// shade of the ground, and smooth tints with the shade. `edit` changes the
/// default brush.
fn cpu_ridge_pictures(
    name: &str,
    n: usize,
    radius_km: f64,
    seed: u32,
    window: [f64; 4],
    edit: impl Fn(&mut vale_app::globe::brush::BrushSettings),
) {
    use vale_terrain::{Bands, Heightmap, LINE_SPACING, RidgeLine};
    let world_km = 6371.0;
    let mut brush = vale_app::globe::brush::BrushSettings::default();
    edit(&mut brush);
    let spec = brush.ridge_spec(radius_km / world_km, world_km, seed);
    let mut line = RidgeLine::new(spec, n, Elevation::default());
    let steps = (72f64.to_radians() / (LINE_SPACING * spec.radius)).ceil() as u32;
    for i in 0..=steps {
        let (lon, lat) = ridge_shot_place(f64::from(i) / f64::from(steps));
        line.push(lonlat_to_dir(lon, lat), 1.0);
    }
    let base = -2500.0;
    let mut map = Heightmap::new(n, Elevation::default().level(base));
    map.begin_stroke();
    let mut from = 0;
    while from < line.len() {
        let plan = line.plan(from);
        map.ridge(&plan);
        from = plan.end;
    }
    map.end_stroke();
    // `RIDGE_DUMP` names a folder for the elevations of two patches of the
    // ridge, as lines of latitude, longitude, and meters.
    if let Ok(folder) = std::env::var("RIDGE_DUMP") {
        let step = (90.0 / n as f64) * 0.75;
        let patches = [
            ("axis", [-12.0, -7.5, -8.0, -4.5]),
            ("flank", [-12.0, -11.0, -8.0, -8.0]),
        ];
        for (patch, [west, south, east, north]) in patches {
            let mut text = String::new();
            let (cols, rows) = (
                ((east - west) / step) as i32,
                ((north - south) / step) as i32,
            );
            for y in 0..rows {
                for x in 0..cols {
                    let (lon, lat) = (west + f64::from(x) * step, south + f64::from(y) * step);
                    let meters = Elevation::default().meters(map.sample(lonlat_to_dir(lon, lat)));
                    text += &format!("{lat},{lon},{meters}\n");
                }
            }
            std::fs::write(format!("{folder}/{name}-{patch}.csv"), text).unwrap();
        }
    }
    let bands = Bands::default().bands();
    let tints = map_picture(&map, window, 1400, |meters, _| {
        let band = bands.iter().find(|band| meters < band.max);
        band.unwrap_or(&bands[bands.len() - 1]).color
    });
    save(&tints, &format!("{name}-tints"));
    let top = brush.ridge_crest_m.max(base + 1.0);
    let grey = map_picture(&map, window, 1400, |meters, _| {
        let t = (meters - (base - 600.0)) / (top + 200.0 - (base - 600.0));
        [(255.0 * t.clamp(0.0, 1.0)) as u8; 3]
    });
    save(&grey, &format!("{name}-grey"));
    let shade = map_picture(&map, window, 1400, |_, shade| [(255.0 * shade) as u8; 3]);
    save(&shade, &format!("{name}-shade"));
    // Tints that change smoothly with the depth, with the shade on them.
    let relief = map_picture(&map, window, 1400, |meters, shade| {
        let t = ((meters - (base - 600.0)) / (top + 200.0 - (base - 600.0))).clamp(0.0, 1.0);
        let (deep, high) = ([25.0, 60.0, 150.0], [90.0, 215.0, 235.0]);
        let light = 0.35 + 1.2 * shade;
        std::array::from_fn(|c| ((deep[c] + (high[c] - deep[c]) * t) * light).min(255.0) as u8)
    });
    save(&relief, &format!("{name}-relief"));
}

/// The window of the ridge pictures with the full stroke, and the window
/// with the bend of the stroke.
const RIDGE_FAR: [f64; 4] = [-46.0, -27.0, 46.0, 27.0];
const RIDGE_NEAR: [f64; 4] = [-24.0, -20.0, 10.0, 0.0];
const RIDGE_SMALL: [f64; 4] = [-14.0, -12.0, 0.0, -3.8];

/// Set `RIDGE_PICTURES` to a part of a name to write only the pictures with
/// that part in their names.
#[test]
#[ignore]
fn manual_pictures_of_a_cpu_ocean_ridge() {
    type Edit = fn(&mut vale_app::globe::brush::BrushSettings);
    let which = std::env::var("RIDGE_PICTURES").unwrap_or_default();
    let raised: Edit = |brush| brush.ridge_crest_m = RIDGE_SHOT_CREST_M;
    let default: Edit = |_| {};
    let short: Edit = |brush| brush.ridge_segment_km = 100.0;
    let pictures = [
        ("short-near", 2048, 1000.0, 7, RIDGE_NEAR, short),
        ("short-small", 4096, 1000.0, 7, RIDGE_SMALL, short),
        ("raised-near", 2048, 1000.0, 7, RIDGE_NEAR, raised),
        ("raised-far", 2048, 1000.0, 7, RIDGE_FAR, raised),
        ("default-near", 2048, 1000.0, 7, RIDGE_NEAR, default),
        ("default-far", 2048, 1000.0, 7, RIDGE_FAR, default),
        ("seed-8-near", 2048, 1000.0, 8, RIDGE_NEAR, default),
        ("300-km-near", 2048, 300.0, 7, RIDGE_SMALL, default),
        ("coarse-near", 1024, 1000.0, 7, RIDGE_NEAR, default),
        ("fine-near", 4096, 1000.0, 7, RIDGE_NEAR, default),
        ("coarse-300-km-near", 1024, 300.0, 8, RIDGE_SMALL, default),
    ];
    for (name, n, radius_km, seed, window, edit) in pictures {
        if name.contains(&which) {
            cpu_ridge_pictures(
                &format!("cpu-ridge-{name}"),
                n,
                radius_km,
                seed,
                window,
                edit,
            );
        }
    }
}

/// The crest of the ridge of the screenshot, in meters.
const RIDGE_SHOT_CREST_M: f64 = 500.0;

#[test]
fn the_brush_panel_has_the_ocean_ridge_mode_and_its_sliders() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    const SLIDERS: [&str; 5] = ["Crest", "Spreading", "Magma", "Segment", "Offset"];
    for name in SLIDERS.into_iter().chain(["Roughness", "Valley"]) {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    h.get_by_label("Ocean ridge").click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(brush.mode, Mode::OceanRidge);
    let values = [
        brush.ridge_crest_m,
        brush.ridge_spread_mm,
        brush.ridge_magma,
        brush.ridge_segment_km,
        brush.ridge_offset_km,
    ];
    assert_eq!(values, [-1500.0, 25.0, 0.0, 400.0, 100.0]);
    // The crest of the start is above the empty world, so the first stroke
    // makes a ridge.
    assert!(Elevation::default().level(brush.ridge_crest_m) > h.state().globe.map.base());
    for name in SLIDERS
        .into_iter()
        .chain(["Radius", "Flow", "Floor", "Ceiling"])
    {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    for name in ["Hardness", "Strength", "Seed", "Roughness", "Valley"] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    // The line below the sliders gives the age of the crust at the edge of
    // the brush: the radius over the half spreading rate.
    let s = h.state();
    let km = s
        .globe
        .brush
        .radius_km(s.globe.radius(), s.doc.project.world.radius_km);
    let age = km / 12.5;
    assert!(age >= 10.0, "{age}");
    let line = format!("Edge age {age:.0} Myr");
    assert!(h.query_by_label(&line).is_some(), "{line}");
}

#[test]
fn the_brush_panel_has_the_trench_mode_and_its_settings() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_all_by_label("Accretionary").next().is_none());
    h.get_by_label("Trench").click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(brush.mode, Mode::Trench);
    // The size is the width of the trench, so the zoom does not change it.
    assert!(brush.size_is_fixed());
    assert_eq!(brush.trench_depth_m, 2000.0);
    assert_eq!(brush.trench_age_myr, 100.0);
    let rise = format!("Outer rise {:.0} km", vale_terrain::outer_rise_km(100.0));
    assert_eq!(rise, "Outer rise 118 km");
    for name in [
        "Draw the axis of the trench.",
        "Age",
        "Bend",
        &rise,
        "Radius",
        "Flow",
        "Depth",
        "Flip side",
        "Accretionary",
        "Eroding",
        "Seed",
        "Floor",
        "Ceiling",
    ] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    for name in [
        "Hardness",
        "Strength",
        "Erosion",
        "Shelf depth",
        "Dip",
        "Back-arc",
        "Far side",
        "Gap",
        "Continent",
    ] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    h.get_by_label("Flip side").click();
    h.get_by_label("Eroding").click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(
        (brush.trench_side, brush.trench_margin),
        (TrenchSide::Right, TrenchMargin::Eroding)
    );
    assert!(!brush.trench_arc && !brush.trench_back_arc);
    assert_eq!(brush.trench_dip_deg, 30.0);
    // The arc shows the dip and the back-arc.
    h.get_by_label("Arc").click();
    h.run_steps(2);
    assert!(h.state().globe.brush.trench_arc);
    assert!(h.query_all_by_label("Dip").next().is_some());
    h.get_by_label("Back-arc").click();
    h.run_steps(2);
    assert!(h.state().globe.brush.trench_back_arc);
    // The back-arc shows the far side and the gap.
    assert_eq!(h.state().globe.brush.trench_far_side, FarSide::RemnantArc);
    assert!(h.query_all_by_label("Remnant arc").next().is_some());
    assert!(h.query_all_by_label("Gap").next().is_some());
    h.get_by_label("Continent").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.trench_far_side, FarSide::Continent);
}

/// A harness in the trench mode on the empty world.
fn trench_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    state.globe.brush.mode = Mode::Trench;
    h.run_steps(2);
    h
}

#[test]
#[ignore = "gpu"]
fn a_trench_stroke_gives_the_levels_of_the_cpu_trench() {
    use vale_app::globe::brush::Stroke;
    use vale_terrain::{Heightmap, TrenchLine};
    let _gpu = one_gpu_test();
    let mut h = trench_harness(7);
    let before = all_levels(&h);
    pen_line(&mut h, |_| {});
    settle(&mut h);
    let app = all_levels(&h);

    // The same line on the CPU.
    let globe = &h.state().globe;
    let (brush, n) = (globe.brush, globe.map.face_size());
    let mut stamps = Vec::new();
    let mut stroke = Stroke::default();
    for sample in ridge_samples() {
        stroke.add_sample(&brush, n, sample, |_| 0, &mut stamps);
    }
    stroke.finish(&brush, n, &mut stamps);
    let mut cpu = Heightmap::new(n, globe.map.base());
    let spec = brush.trench_spec(0.1, globe.world_km, globe.world_seed);
    assert_eq!(spec.age_myr, 100.0);
    let mut line = TrenchLine::new(spec, n, brush.elevation);
    for stamp in &stamps {
        line.push(stamp.center, stamp.flow);
    }
    cpu.begin_stroke();
    let mut from = 0;
    while from < line.len() {
        let plan = line.plan(from);
        cpu.trench(&plan);
        from = plan.end;
    }
    cpu.end_stroke();

    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    let cpu: Vec<u16> = texels
        .map(|(face, x, y)| cpu.get(face, x as i64, y as i64))
        .collect();
    let changed = cpu.iter().zip(&before).filter(|(a, b)| a != b).count();
    assert!(changed > 2000, "{changed}");
    let worst = app.iter().zip(&cpu).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
    // The trench goes below the ground.
    assert!(app.iter().min() < before.iter().min());
}

/// The levels of the trench stroke of `pen_line` with the settings of the
/// brush, on the CPU: the trench, and the trench after the erosion of its
/// arc.
fn cpu_trench(h: &Harness<'static, AppState>) -> (Vec<u16>, Vec<u16>) {
    use vale_app::globe::brush::Stroke;
    use vale_terrain::{Erosion, Heightmap, TrenchLine, erode_trench, trench_window};
    let globe = &h.state().globe;
    let (brush, n) = (globe.brush, globe.map.face_size());
    let mut stamps = Vec::new();
    let mut stroke = Stroke::default();
    for sample in ridge_samples() {
        stroke.add_sample(&brush, n, sample, |_| 0, &mut stamps);
    }
    stroke.finish(&brush, n, &mut stamps);
    let spec = brush.trench_spec(0.1, globe.world_km, globe.world_seed);
    let mut line = TrenchLine::new(spec, n, brush.elevation);
    for stamp in &stamps {
        line.push(stamp.center, stamp.flow);
    }
    let start = Heightmap::new(n, globe.map.base());
    let mut trench = start.snapshot();
    trench.begin_stroke();
    let mut from = 0;
    while from < line.len() {
        let plan = line.plan(from);
        trench.trench(&plan);
        from = plan.end;
    }
    trench.end_stroke();
    let window = trench_window(&line, n);
    let mut erosion = Erosion::window_alone(&WindowHeights::new(&start, window));
    erosion.set_limits(brush.limits());
    erosion.set_rain(globe.world_rain);
    erosion.set_channel(brush.channel_shape(globe.world_km));
    erosion.set_branching(globe.world_seed, brush.branching);
    let step = erode_trench(&mut erosion, &line, brush.erosion);
    let mut eroded = trench.snapshot();
    eroded.begin_stroke();
    eroded.erode(&step);
    eroded.end_stroke();
    (levels_of_map(&trench), levels_of_map(&eroded))
}

#[test]
#[ignore = "gpu"]
fn a_trench_stroke_with_an_arc_erodes_the_volcanoes_above_the_sea() {
    let _gpu = one_gpu_test();
    let mut h = trench_harness(7);
    h.state_mut().globe.brush.trench_arc = true;
    assert_eq!(h.state().globe.brush.erosion, 0.5);
    let before = all_levels(&h);
    pen_line(&mut h, |_| {});
    settle(&mut h);
    let app = all_levels(&h);

    let (raw, cpu) = cpu_trench(&h);
    let worst = app.iter().zip(&cpu).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
    // The volcanoes above the sea are lower than the arc of the line, and
    // the sea floor does not change.
    let elevation = h.state().globe.brush.elevation;
    let sea = (-elevation.min / elevation.meters_per_level()).ceil() as u16;
    let (mut above, mut eroded) = (0, 0);
    for (&a, &r) in app.iter().zip(&raw) {
        if r < sea {
            assert!(a.abs_diff(r) <= 2, "the sea floor changed: {r} to {a}");
        } else {
            above += 1;
            eroded += usize::from(a + 2 < r);
        }
    }
    assert!(above > 50, "{above} texels above the sea");
    assert!(eroded > 10, "{eroded} texels eroded");

    // One undo puts back the ground from before the stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn two_equal_trench_strokes_with_the_same_seed_give_equal_results() {
    let _gpu = one_gpu_test();
    let mut h = trench_harness(7);
    let before = all_levels(&h);
    let first = uplift_stroke(&mut h);
    assert!(first != before);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(uplift_stroke(&mut h) == first);

    // A second harness starts from the same ground.
    drop(h);
    let mut h = trench_harness(7);
    assert!(all_levels(&h) == before);
    assert!(uplift_stroke(&mut h) == first);

    // Another seed gives another result.
    drop(h);
    let mut h = trench_harness(8);
    let other = uplift_stroke(&mut h);
    assert!(other != before && other != first);
}

#[test]
#[ignore = "gpu"]
fn a_held_trench_follows_the_settings_until_it_is_applied() {
    let _gpu = one_gpu_test();
    let second = |h: &mut Harness<'static, AppState>| {
        let brush = &mut h.state_mut().globe.brush;
        brush.trench_depth_m = 3500.0;
        brush.trench_age_myr = 40.0;
        brush.trench_side = TrenchSide::Right;
        brush.trench_margin = TrenchMargin::Eroding;
        brush.trench_arc = true;
        brush.trench_dip_deg = 45.0;
        brush.trench_back_arc = true;
        brush.trench_far_side = FarSide::Continent;
        brush.flow = 0.5;
    };
    // The trench of a stroke with the second settings.
    let mut h = trench_harness(7);
    second(&mut h);
    pen_line(&mut h, |_| {});
    settle(&mut h);
    let direct = all_levels(&h);
    drop(h);

    let mut h = trench_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    pen_line(&mut h, |_| {});
    wait_held(&mut h);
    let globe = &h.state().globe;
    assert_eq!(globe.holding(), Some(Mode::Trench));
    assert!(globe.ridge_preview().is_some_and(|line| line.len() > 10));
    // The trench shows, and the heightmap of the document waits for it.
    assert!(all_levels(&h) == before.0);
    assert!(canvas_image(&mut h).as_raw() != before.1.as_raw());
    // A change of the settings lays the trench again. The sea has one
    // color, so the levels below show the change.
    second(&mut h);
    h.step();
    assert!(h.state().globe.held_updating());
    wait_held(&mut h);
    assert!(!h.state().globe.held_updating());
    // Apply puts the trench of the new settings into the heightmap.
    h.state_mut().globe.apply_held();
    run_until_idle(&mut h);
    assert!(h.state().globe.holding().is_none());
    let applied = all_levels(&h);
    let worst = applied
        .iter()
        .zip(&direct)
        .map(|(a, b)| a.abs_diff(*b))
        .max();
    assert!(worst.unwrap() <= 2, "{worst:?}");
    // One undo puts back the ground from before the stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn the_axis_of_a_trench_has_teeth_on_the_side_of_the_overriding_plate() {
    let _gpu = one_gpu_test();
    let mut h = trench_harness(7);
    assert!(h.state().globe.trench_teeth().is_empty());
    // The line goes east, and the overriding plate is on its left: north,
    // which is up on the screen.
    let from = h.state().globe.project(lonlat_to_dir(-10.0, 0.0)).unwrap();
    let to = h.state().globe.project(lonlat_to_dir(10.0, 0.0)).unwrap();
    assert!(to.x > from.x);
    h.state_mut().globe.pen_down();
    for i in 0..=20 {
        let lon = -10.0 + f64::from(i);
        let sample = vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(lon, 0.0)),
            flow: 0.5,
            radius: 0.05,
        };
        h.state_mut()
            .globe
            .pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    // The teeth show while the pen draws.
    assert!(!h.state().globe.trench_teeth().is_empty());
    h.state_mut().globe.pen_up();
    wait_held(&mut h);
    let up = |h: &Harness<'static, AppState>| {
        let teeth = h.state().globe.trench_teeth();
        assert!(!teeth.is_empty());
        teeth.iter().all(|t| t[2].y < t[0].y.min(t[1].y))
    };
    assert!(up(&h));
    // Flip side moves the teeth and the overriding plate to the south.
    tap_flip(&mut h);
    assert_eq!(h.state().globe.brush.trench_side, TrenchSide::Right);
    let teeth = h.state().globe.trench_teeth();
    assert!(teeth.iter().all(|t| t[2].y > t[0].y.max(t[1].y)));
    wait_held(&mut h);
    assert!(!up(&h));
    h.state_mut().globe.apply_held();
    run_until_idle(&mut h);
    assert!(h.state().globe.trench_teeth().is_empty());
}

/// Clicks a Flip side button. The brush panel and the card of a held
/// trench each have one.
fn tap_flip(h: &mut Harness<'static, AppState>) {
    let buttons = h.query_all_by_label("Flip side").count();
    assert_eq!(buttons, 2);
    h.query_all_by_label("Flip side").next().unwrap().click();
    h.run_steps(2);
}

#[test]
#[ignore = "gpu"]
fn discarding_a_held_trench_puts_back_the_ground() {
    let _gpu = one_gpu_test();
    let mut h = trench_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    pen_line(&mut h, |_| {});
    wait_held(&mut h);
    assert!(canvas_image(&mut h).as_raw() != before.1.as_raw());
    h.state_mut().globe.discard_held();
    run_until_idle(&mut h);
    h.run_steps(2);
    let globe = &h.state().globe;
    assert!(globe.holding().is_none() && !globe.can_undo());
    assert!(all_levels(&h) == before.0);
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
}

#[test]
fn the_brush_panel_has_the_margin_mode_and_its_settings() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_all_by_label("Shelf depth").next().is_none());
    h.get_by_label("Margin").click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(brush.mode, Mode::Margin);
    assert!(!brush.size_is_fixed());
    assert_eq!(brush.margin_shelf_m, -130.0);
    for name in [
        "Paint over a rough shelf.",
        "Radius",
        "Hardness",
        "Flow",
        "Shelf depth",
        "Seed",
        "Erosion",
        "Branching",
        "Floor",
        "Ceiling",
    ] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    // Only the sea floor gives the flow water, so the margin has no rain.
    for name in [
        "Strength",
        "Crest",
        "Magma",
        "Side",
        "Apply",
        "Discard",
        "Draw the shelf break.",
        "Wind",
        "Rain shadow",
    ] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
}

/// Writes an image of a ridge after warp strokes, for a person to look at.
#[test]
#[ignore]
fn manual_screenshots_of_warp() {
    let _gpu = one_gpu_test();
    let mut h = warp_harness(7);
    save(&canvas_image(&mut h), "warp-before");
    for _ in 0..3 {
        uplift_stroke(&mut h);
    }
    save(&canvas_image(&mut h), "warp-after");
}

/// Writes images of a range from uplift strokes, for a person to look at.
#[test]
#[ignore]
fn manual_screenshots_of_uplift() {
    let _gpu = one_gpu_test();
    for (name, erosion) in [("none", 0.0), ("half", 0.5), ("full", 1.0)] {
        let mut h = uplift_harness();
        let globe = &mut h.state_mut().globe;
        globe.brush.erosion = erosion;
        globe.brush.strength_m = 6000.0;
        globe.view.zoom = 2.0;
        for _ in 0..3 {
            uplift_stroke(&mut h);
        }
        save(&canvas_image(&mut h), &format!("uplift-{name}"));
    }
}

/// The face size of the raster layers of the tests of the layer order.
const LAYER_FACE_SIZE: usize = 256;

/// A raster layer with no unit and a range from 0 to 100, in the Grey
/// display.
fn plain_layer(state: &mut AppState, name: &str, face_size: usize) -> RasterId {
    let spec = RasterSpec {
        name: name.to_string(),
        unit: String::new(),
        min: 0.0,
        max: 100.0,
        face_size,
    };
    let id = state.add_raster(spec).unwrap();
    state.set_raster_display(id, RasterDisplay::Grey);
    id
}

/// The grey of a level in the greyscale preview, at the middle of the
/// globe.
fn grey_of(level: u16) -> u8 {
    (f32::from(level) / 65535.0 * 255.0).round() as u8
}

/// A GPU harness of a world with one flat raster layer for each level, from
/// the bottom. The preview is greyscale with no graticule, the vector layers
/// are hidden, and the last layer is selected.
fn layers_harness(levels: &[u16]) -> (Harness<'static, AppState>, Vec<RasterId>) {
    let mut state = state();
    let globe = &mut state.globe;
    globe.preview.graticule = false;
    globe.view = GlobeView::centered(0.0, 0.0);
    let mut ids = Vec::new();
    for (at, level) in levels.iter().enumerate() {
        let id = plain_layer(&mut state, &format!("Layer {at}"), LAYER_FACE_SIZE);
        state.globe.raster_map_mut(id).unwrap().fill(*level);
        ids.push(id);
    }
    show_as(&mut state, RasterDisplay::Grey);
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (640.0, 480.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(3);
    (h, ids)
}

fn is_grey(color: [u8; 3], level: u16) -> bool {
    close(color, [grey_of(level); 3])
}

const LOW: u16 = 16000;
const HIGH: u16 = 50000;

#[test]
#[ignore = "gpu"]
fn the_globe_draws_an_image_layer_with_its_colors_over_the_layers_below() {
    let _gpu = one_gpu_test();
    let (mut h, _) = layers_harness(&[LOW]);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("plates.png");
    images::write_png(&path, &images::half_red(512, 256));
    let action = vale_app::ui::Action::ImportImageLayer(path);
    h.state_mut().run_action(action);
    assert_eq!(h.state().doc.project.images().len(), 1);
    h.run_steps(3);
    let img = canvas_image(&mut h);
    let (x, y) = (img.width() / 2, img.height() / 2);
    let at = |x: u32| {
        let p = img.get_pixel(x, y).0;
        [p[0], p[1], p[2]]
    };
    // The globe looks at longitude 0, so the east half is at the right.
    let (west, east) = (at(x - 30), at(x + 30));
    assert!(close(east, [255, 0, 0]), "{east:?}");
    assert!(is_grey(west, LOW), "{west:?}");
}

#[test]
#[ignore = "gpu"]
fn two_raster_layers_blend_by_the_opacity_of_the_top_one() {
    let _gpu = one_gpu_test();
    let (mut h, ids) = layers_harness(&[LOW, HIGH]);
    let (bottom, top) = (grey_of(LOW), grey_of(HIGH));
    assert!(is_grey(middle(&mut h), HIGH));
    h.state_mut().set_raster_opacity(ids[1], 0.0);
    assert!(is_grey(middle(&mut h), LOW));
    h.state_mut().set_raster_opacity(ids[1], 0.5);
    let half = middle(&mut h);
    let mean = ((u16::from(bottom) + u16::from(top)) / 2) as u8;
    assert!(close(half, [mean; 3]), "{half:?} and {mean}");
    assert!(half[0] > bottom + 20 && half[0] < top - 20, "{half:?}");
    // The opacity of the bottom layer shows the plain ground through it.
    h.state_mut().set_raster_opacity(ids[1], 0.0);
    h.state_mut().set_raster_opacity(ids[0], 0.25);
    let ground = vale_app::ui::pad::theme::GROUND;
    let mix = |g: u8| (0.25 * f32::from(bottom) + 0.75 * f32::from(g)).round() as u8;
    let low = middle(&mut h);
    let wanted = [mix(ground.r()), mix(ground.g()), mix(ground.b())];
    assert!(close(low, wanted), "{low:?} and {wanted:?}");

    // The edge of the globe has no dark ring and no light ring: each pixel
    // from the middle to the edge is between the ground and the background.
    h.state_mut().set_raster_opacity(ids[0], 1.0);
    h.state_mut().set_raster_opacity(ids[1], 0.5);
    let img = canvas_image(&mut h);
    let y = img.height() / 2;
    let row: Vec<u8> = (0..img.width()).map(|x| img.get_pixel(x, y).0[0]).collect();
    let background = row[0];
    let (least, most) = (background.min(mean), background.max(mean));
    assert!(row.iter().all(|v| *v + 2 >= least && *v <= most + 2));
    // The shade toward the limb is that of one layer.
    let (mut one, _) = layers_harness(&[((u32::from(LOW) + u32::from(HIGH)) / 2) as u16]);
    let single = canvas_image(&mut one);
    for x in (0..img.width()).step_by(7) {
        let (a, b) = (img.get_pixel(x, y).0[0], single.get_pixel(x, y).0[0]);
        assert!(a.abs_diff(b) <= 3, "{a} and {b} at {x}");
    }
}

#[test]
#[ignore = "gpu"]
fn a_raster_layer_and_a_vector_layer_draw_in_the_layer_order() {
    let _gpu = one_gpu_test();
    let mut state = state();
    state.globe.preview.graticule = false;
    // The middle of the globe is on the land of Africa.
    state.globe.view = GlobeView::centered(22.0, 10.0);
    let land = state.doc.project.layers()[0].id;
    assert_eq!(state.doc.layer(land).unwrap().name, "Land");
    state.set_layer_visible(land, true);
    let raster = plain_layer(&mut state, "Rain", LAYER_FACE_SIZE);
    state.globe.raster_map_mut(raster).unwrap().fill(LOW);
    show_as(&mut state, RasterDisplay::Grey);
    let layer = state.doc.project.raster_layer(raster).unwrap().id;
    let fill = state.doc.entry(land).unwrap().style.fill().unwrap();
    let fill = [fill.r, fill.g, fill.b];
    assert!(!is_grey(fill, LOW));
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (640.0, 480.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(3);

    // The raster layer is below the vector layer.
    let order = |h: &Harness<'static, AppState>| {
        let layers = h.state().doc.project.drawn_layer_ids();
        let at = |id| layers.iter().position(|l| *l == id).unwrap();
        at(layer) < at(land)
    };
    assert!(order(&h));
    let above = middle(&mut h);
    assert!(close(above, fill), "{above:?} and {fill:?}");
    // The sea has no polygon, so the raster layer shows there.
    let img = canvas_image(&mut h);
    let sea = img
        .get_pixel(img.width() / 2 - 120, img.height() / 2 + 60)
        .0;
    assert!(sea[0] == sea[1] && sea[1] == sea[2], "{sea:?}");

    // The raster layer is above the vector layer, and it hides it.
    let world = h.state().doc.project.world_collection();
    assert!(h.state_mut().move_in_collection(world, layer, 3));
    assert!(!order(&h));
    let below = middle(&mut h);
    assert!(is_grey(below, LOW), "{below:?}");
    // At one half, the vector layer shows through the raster layer.
    h.state_mut().set_raster_opacity(raster, 0.5);
    let half = middle(&mut h);
    let mean = fill.map(|c| ((u16::from(c) + u16::from(grey_of(LOW))) / 2) as u8);
    assert!(close(half, mean), "{half:?} and {mean:?}");

    // The vector layer is above the raster layer again.
    assert!(h.state_mut().move_in_collection(world, layer, 0));
    let above = middle(&mut h);
    assert!(close(above, fill), "{above:?} and {fill:?}");
}

#[test]
#[ignore = "gpu"]
fn a_large_vector_layer_draws_from_tiles_as_it_draws_from_shapes() {
    use vale_app::globe::WorldView;
    let _gpu = one_gpu_test();
    for world_view in [WorldView::Globe, WorldView::Flat] {
        let mut state = state();
        state.globe.preview.graticule = false;
        state.globe.world_view = world_view;
        // The middle of the view is on the land of Africa.
        state.globe.view = GlobeView::centered(22.0, 10.0);
        let land = state.doc.project.layers()[0].id;
        state.set_layer_visible(land, true);
        let fill = state.doc.entry(land).unwrap().style.fill().unwrap();
        let fill = [fill.r, fill.g, fill.b];
        let setup = egui_kittest::wgpu::default_wgpu_setup();
        let mut h = headless::ui_harness(state, (640.0, 480.0), 1.0, setup);
        h.set_render_every_step(true);
        h.run_steps(3);
        let shapes = canvas_image(&mut h);
        assert!(h.state().pipeline.vtiles().shown().is_empty());

        // The layer counts as large.
        h.state_mut().pipeline.vtiles_mut().min_points = 10;
        for _ in 0..400 {
            h.step();
            if !h.state().pipeline.vtiles().loading() {
                break;
            }
        }
        assert_eq!(h.state().pipeline.vtiles().shown(), [land]);
        let tiles = canvas_image(&mut h);
        save(&shapes, &format!("{world_view:?}_land_shapes"));
        save(&tiles, &format!("{world_view:?}_land_tiles"));
        let filled = |img: &image::RgbaImage| {
            (img.pixels())
                .filter(|p| close([p.0[0], p.0[1], p.0[2]], fill))
                .count()
        };
        let (a, b) = (filled(&shapes), filled(&tiles));
        // The whole view draws at one level, so the tiles at the rim of the
        // globe have more texels than pixels, and their edges blend less.
        assert!(
            a > 10_000 && b.abs_diff(a) * 10 < a,
            "{world_view:?}: {a} and {b}"
        );
        // The two pictures differ only along the edges of the shapes.
        let off = (shapes.pixels().zip(tiles.pixels()))
            .filter(|(a, b)| (0..3).any(|c| a.0[c].abs_diff(b.0[c]) > 60))
            .count();
        let all = (tiles.width() * tiles.height()) as usize;
        assert!(off * 50 < all, "{world_view:?}: {off} of {all}");
    }
}

#[test]
#[ignore = "gpu"]
fn a_hidden_layer_leaves_the_picture_and_the_selection_does_not_change_it() {
    let _gpu = one_gpu_test();
    let (mut h, ids) = layers_harness(&[LOW, HIGH]);
    assert_eq!(h.state().globe.raster(), Some(ids[1]));
    assert!(is_grey(middle(&mut h), HIGH));
    // The selected layer does not come to the front.
    h.state_mut().select(Some(LayerRef::Raster(ids[0])));
    assert!(is_grey(middle(&mut h), HIGH));
    assert_eq!(h.state().globe.raster(), Some(ids[0]));
    assert!(h.state().globe.paintable);
    h.state_mut().select(None);
    assert!(is_grey(middle(&mut h), HIGH));
    // With the top layer hidden, the globe shows the lower one.
    h.state_mut().set_raster_visible(ids[1], false);
    assert!(is_grey(middle(&mut h), LOW));
    h.state_mut().select(Some(LayerRef::Raster(ids[1])));
    assert!(is_grey(middle(&mut h), LOW));
    assert!(!h.state().globe.paintable);
    h.state_mut().set_raster_visible(ids[1], true);
    assert!(is_grey(middle(&mut h), HIGH));
    assert!(h.state().globe.paintable);
}

#[test]
#[ignore = "gpu"]
fn an_empty_world_shows_the_neutral_ground() {
    let _gpu = one_gpu_test();
    let (mut h, _) = layers_harness(&[]);
    let ground = vale_app::ui::pad::theme::GROUND;
    let ground = [ground.r(), ground.g(), ground.b()];
    assert_eq!(middle(&mut h), ground);
    assert!(h.state().globe.raster().is_none() && !h.state().globe.paintable);
    assert_eq!(h.state().globe.display_bytes(), 0);
    // The graticule is on the ground.
    h.state_mut().globe.preview.graticule = true;
    let img = canvas_image(&mut h);
    let dark = img
        .pixels()
        .filter(|p| p.0[0] + 4 < ground[0] && p.0[0] > 40);
    assert!(dark.count() > 200);

    // One layer at one half shows the ground through it. A hidden layer
    // shows the ground alone.
    h.state_mut().globe.preview.graticule = false;
    let id = plain_layer(h.state_mut(), "Rain", LAYER_FACE_SIZE);
    h.state_mut().globe.raster_map_mut(id).unwrap().fill(HIGH);
    assert!(is_grey(middle(&mut h), HIGH));
    h.state_mut().set_raster_opacity(id, 0.5);
    let half = middle(&mut h);
    let mean = ground.map(|c| ((u16::from(c) + u16::from(grey_of(HIGH))) / 2) as u8);
    assert!(close(half, mean), "{half:?} and {mean:?}");
    h.state_mut().set_raster_visible(id, false);
    assert_eq!(middle(&mut h), ground);
}

#[test]
#[ignore = "gpu"]
fn a_layer_that_is_not_selected_uses_the_reduced_size() {
    let _gpu = one_gpu_test();
    let (mut h, _) = layers_harness(&[]);
    let large = plain_layer(h.state_mut(), "Large", 4096);
    let other = plain_layer(h.state_mut(), "Other", 4096);
    let small = plain_layer(h.state_mut(), "Small", 1024);
    let state = h.state_mut();
    state.globe.raster_map_mut(large).unwrap().fill(LOW);
    state.globe.raster_map_mut(other).unwrap().fill(HIGH);
    state.set_raster_visible(small, false);
    state.select(Some(LayerRef::Raster(large)));
    h.run_steps(3);
    let globe = &h.state().globe;
    // Each visible layer has a copy of 2,048 texels at most. The selected
    // layer also has its full heightmap, and the globe draws from it.
    assert_eq!(globe.display_face_size(large), Some(2048));
    assert_eq!(globe.display_face_size(other), Some(2048));
    assert_eq!(globe.display_face_size(small), None);
    assert!(globe.draws_full(large) && !globe.draws_full(other));
    assert_eq!(globe.map.face_size(), 4096);
    // At the whole view, the copy has a texel for each pixel.
    assert_eq!(globe.view_detail_level(other), None);
    // The picture is that of the top layer, from its reduced copy.
    assert!(is_grey(middle(&mut h), HIGH));
    h.state_mut().set_raster_visible(other, false);
    assert!(is_grey(middle(&mut h), LOW));
    // A layer of 2,048 texels or less has a copy of its own size.
    h.state_mut().set_raster_visible(small, true);
    h.run_steps(2);
    assert_eq!(h.state().globe.display_face_size(small), Some(1024));
    assert!(!h.state().globe.draws_full(small));
}

#[test]
#[ignore = "gpu"]
fn a_layer_that_is_not_selected_shows_its_full_detail_when_the_view_zooms_in() {
    let _gpu = one_gpu_test();
    use vale_app::globe::WorldView;
    // At these zooms, a texel of the layer is 2.5 pixels wide or more, and
    // the 40 pixels of the row hold columns of both levels.
    for (world_view, zoom) in [(WorldView::Globe, 40.0), (WorldView::Flat, 64.0)] {
        let (mut h, _) = layers_harness(&[]);
        let selected = plain_layer(h.state_mut(), "Selected", LAYER_FACE_SIZE);
        let fine = plain_layer(h.state_mut(), "Fine", 4096);
        let state = h.state_mut();
        // Columns of one texel, LOW and HIGH in turn, at the middle of face
        // 0. The copy of 2,048 texels has their mean.
        let map = state.globe.raster_map_mut(fine).unwrap();
        for y in 1792..2304 {
            for x in 1792..2304 {
                map.set(0, x, y, if x % 2 == 0 { LOW } else { HIGH });
            }
        }
        state.select(Some(LayerRef::Raster(selected)));
        h.run_steps(3);
        assert!(!h.state().globe.draws_full(fine));
        assert!(is_grey(middle(&mut h), LOW / 2 + HIGH / 2));

        let globe = &mut h.state_mut().globe;
        globe.world_view = world_view;
        globe.view.zoom = zoom;
        globe.flat.zoom = zoom;
        for _ in 0..20 {
            h.run_steps(1);
            if h.state().globe.view_details_ready() {
                break;
            }
        }
        let globe = &h.state().globe;
        assert_eq!(globe.view_detail_level(fine), Some(0), "{world_view:?}");
        assert!(globe.view_details_ready(), "{world_view:?}");
        let img = canvas_image(&mut h);
        let y = img.height() / 2;
        let row: Vec<u8> = (img.width() / 2 - 20..img.width() / 2 + 20)
            .map(|x| img.get_pixel(x, y).0[0])
            .collect();
        // The B-spline of columns of one texel swings by a third of the step
        // from LOW to HIGH. The copy shows no swing.
        let (least, most) = (row.iter().min().unwrap(), row.iter().max().unwrap());
        let swing = (grey_of(HIGH) - grey_of(LOW)) / 3;
        assert!(most - least + 4 >= swing, "{world_view:?} {row:?}");
    }
}

#[test]
#[ignore = "gpu"]
fn a_layer_from_the_file_stays_drawn_while_it_becomes_the_brush_layer() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let mut state = state();
    state.session = Some(Session::open(&dir.path().join("project.gpkg"), &mut state.doc).unwrap());
    state.globe.preview.graticule = false;
    state.globe.view = GlobeView::centered(0.0, 0.0);
    let other = plain_layer(&mut state, "Other", 4096);
    let layer = plain_layer(&mut state, "Layer", 4096);
    // Each tile is high, on a low base.
    let map = state.globe.raster_map_mut(layer).unwrap();
    map.fill(LOW);
    for face in 0..6 {
        for y in 0..4096 {
            for x in 0..4096 {
                map.set(face, x, y, HIGH);
            }
        }
    }
    state.set_raster_visible(other, false);
    state.save_waiting().unwrap();
    show_as(&mut state, RasterDisplay::Grey);
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (640.0, 480.0), 1.0, setup);
    h.set_render_every_step(true);
    h.state_mut().select(Some(LayerRef::Raster(other)));
    load(&mut h);
    assert!(h.state().globe.raster_map(layer).is_none());
    assert!(is_grey(middle(&mut h), HIGH));

    // The layer loads from the file. Each frame draws it, from the reduced
    // copy and then from the whole heightmap.
    h.state_mut().select(Some(LayerRef::Raster(layer)));
    for frame in 0.. {
        let color = middle(&mut h);
        assert!(is_grey(color, HIGH), "frame {frame}: {color:?}");
        if h.state().globe.draws_full(layer) {
            break;
        }
        assert!(frame < 200, "the layer did not load");
    }
}

/// Gives each texel of a raster layer noise, so that each tile has memory.
fn layer_noise(h: &mut Harness<'static, AppState>, id: RasterId, seed: usize) {
    let map = h.state_mut().globe.raster_map_mut(id).unwrap();
    let n = map.face_size();
    for face in 0..6 {
        for y in 0..n {
            for x in 0..n {
                let block = (x / 16 * 16 + y / 16) as u16;
                let level = noise(face + seed, x % 16, y % 16) ^ block.wrapping_mul(251);
                map.set(face, x, y, level.max(1));
            }
        }
    }
}

/// Runs frames until each visible layer has its texels on the GPU.
fn load(h: &mut Harness<'static, AppState>) {
    for _ in 0..400 {
        h.step();
        let globe = &h.state().globe;
        if !globe.busy() && !globe.loading() {
            h.run_steps(2);
            return;
        }
    }
    panic!("the layers did not reach the GPU");
}

#[test]
#[ignore = "gpu"]
fn the_display_copies_fit_the_budget() {
    let _gpu = one_gpu_test();
    let (mut h, _) = layers_harness(&[]);
    let a = plain_layer(h.state_mut(), "A", 1024);
    let b = plain_layer(h.state_mut(), "B", 1024);
    layer_noise(&mut h, a, 0);
    layer_noise(&mut h, b, 3);
    h.state_mut().select(None);
    load(&mut h);
    let globe = &h.state().globe;
    assert_eq!(globe.display_face_size(a), Some(1024));
    assert_eq!(globe.display_face_size(b), Some(1024));
    let whole = globe.display_bytes();
    // Each copy holds its 96 tiles of 256 by 256 texels.
    assert!(whole >= 2 * 96 * 256 * 256 * 2, "{whole}");

    // With a smaller budget, each copy gets a smaller face size.
    let budget = whole - 1;
    h.state_mut().globe.display_budget = budget;
    load(&mut h);
    load(&mut h);
    let globe = &h.state().globe;
    assert_eq!(globe.display_face_size(a), Some(512));
    assert_eq!(globe.display_face_size(b), Some(512));
    assert!(globe.display_bytes() <= budget, "{}", globe.display_bytes());
    // The globe refuses no layer: it draws each one at the smallest size.
    h.state_mut().globe.display_budget = 1;
    load(&mut h);
    let globe = &h.state().globe;
    assert_eq!(globe.display_face_size(a), Some(512));
    assert!(globe.display_bytes() > 1 && !globe.loading());
    let img = canvas_image(&mut h);
    let greys: std::collections::HashSet<u8> = img.pixels().map(|p| p.0[0]).collect();
    assert!(greys.len() > 30, "{}", greys.len());

    // A new set of visible layers starts from the first size again.
    h.state_mut().globe.display_budget = u64::MAX;
    h.state_mut().set_raster_visible(b, false);
    load(&mut h);
    assert_eq!(h.state().globe.display_face_size(a), Some(1024));
}

#[test]
#[ignore = "gpu"]
fn a_hidden_layer_holds_no_gpu_memory() {
    let _gpu = one_gpu_test();
    let (mut h, _) = layers_harness(&[]);
    let a = plain_layer(h.state_mut(), "A", LAYER_FACE_SIZE);
    let b = plain_layer(h.state_mut(), "B", LAYER_FACE_SIZE);
    layer_noise(&mut h, a, 0);
    layer_noise(&mut h, b, 3);
    load(&mut h);
    let both = h.state().globe.display_bytes();
    assert!(both > 0);
    // The selected layer keeps its full heightmap, and it has no copy.
    h.state_mut().set_raster_visible(b, false);
    load(&mut h);
    let globe = &h.state().globe;
    assert_eq!(globe.raster(), Some(b));
    assert_eq!(globe.display_face_size(b), None);
    assert_eq!(globe.display_face_size(a), Some(LAYER_FACE_SIZE as u32));
    let one = globe.display_bytes();
    assert!(one > 0 && one < both, "{one} of {both}");
    h.state_mut().set_raster_visible(a, false);
    load(&mut h);
    assert_eq!(h.state().globe.display_bytes(), 0);
    // The layer comes back whole.
    h.state_mut().set_raster_visible(a, true);
    load(&mut h);
    assert_eq!(h.state().globe.display_bytes(), one);
}

#[test]
#[ignore = "gpu"]
fn a_stroke_ends_before_the_selection_changes_the_painted_layer() {
    let _gpu = one_gpu_test();
    let (mut h, ids) = layers_harness(&[LOW, LOW]);
    let (first, second) = (ids[0], ids[1]);
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    let before = [first, second].map(|id| layer_texels(&h, id));
    assert_eq!(h.state().globe.raster(), Some(second));

    // The pen is down on the second layer when the selection changes.
    let c = h.state().globe.rect.center();
    let (from, to) = (c - Vec2::new(40.0, 0.0), c + Vec2::new(40.0, 0.0));
    first_touch(&mut h, egui::TouchPhase::Start, from, Some(0.5));
    h.step();
    for i in 1..=4 {
        let pos = from.lerp(to, i as f32 / 8.0);
        first_touch(&mut h, egui::TouchPhase::Move, pos, Some(0.5));
        h.step();
    }
    h.state_mut().select(Some(LayerRef::Raster(first)));
    let globe = &h.state().globe;
    assert_eq!(globe.raster(), Some(second));
    assert!(globe.busy() && !globe.paintable && !globe.brushing());
    // The other samples of the pen paint no layer.
    for i in 5..=8 {
        let pos = from.lerp(to, i as f32 / 8.0);
        first_touch(&mut h, egui::TouchPhase::Move, pos, Some(0.5));
        h.step();
    }
    first_touch(&mut h, egui::TouchPhase::End, to, Some(0.5));
    settle(&mut h);
    let globe = &h.state().globe;
    assert_eq!(globe.raster(), Some(first));
    assert!(globe.paintable);
    // The stroke is in the second layer, and the first layer has no part
    // of it.
    assert!(layer_texels(&h, second) != before[1]);
    assert!(layer_texels(&h, first) == before[0]);

    // The next stroke paints the first layer.
    load(&mut h);
    let painted = layer_texels(&h, second);
    pen_stroke(&mut h);
    settle(&mut h);
    assert!(layer_texels(&h, first) != before[0]);
    assert!(layer_texels(&h, second) == painted);
}

/// Each texel of a raster layer of the app.
fn layer_texels(h: &Harness<'static, AppState>, id: RasterId) -> Vec<u16> {
    let map = h.state().globe.raster_map(id).unwrap();
    let n = map.face_size();
    let all = vale_terrain::TexelRect {
        x0: 0,
        y0: 0,
        x1: n,
        y1: n,
    };
    let mut out = Vec::new();
    (0..6).for_each(|face| map.read_rect(face, all, &mut out));
    out
}

#[test]
#[ignore = "gpu"]
fn the_display_copy_shows_until_the_full_map_is_ready() {
    let _gpu = one_gpu_test();
    let (mut h, ids) = layers_harness(&[LOW, HIGH]);
    let (bottom, top) = (ids[0], ids[1]);
    // Each tile of the top layer has memory, with one level in each texel.
    let map = h.state_mut().globe.raster_map_mut(top).unwrap();
    map.fill(0);
    let n = map.face_size();
    for face in 0..6 {
        map.store_face(face, &vec![HIGH; n * n]);
    }
    h.state_mut().select(Some(LayerRef::Raster(bottom)));
    load(&mut h);
    assert!(is_grey(middle(&mut h), HIGH));
    assert!(h.state().globe.draws_full(bottom));

    // The full heightmap of the top layer goes to the GPU in many frames.
    // In each of them, the globe shows the layer from its copy.
    h.state_mut().globe.uploads.budget = 16 * LAYER_FACE_SIZE;
    h.state_mut().select(Some(LayerRef::Raster(top)));
    assert_eq!(h.state().globe.raster(), Some(top));
    let mut frames = 0;
    while !h.state().globe.draws_full(top) {
        assert!(h.state().globe.busy());
        let frame = h.render().unwrap();
        let rect = h.state().globe.rect;
        let at = rect.center();
        let color = frame.get_pixel(at.x as u32, at.y as u32).0;
        assert!(
            is_grey([color[0], color[1], color[2]], HIGH),
            "{color:?} in frame {frames}"
        );
        h.step();
        frames += 1;
        assert!(frames < 400, "the full heightmap did not reach the GPU");
    }
    assert!(frames >= 10, "{frames}");
    assert!(is_grey(middle(&mut h), HIGH));
    assert!(!h.state().globe.busy());
}

#[test]
#[ignore = "gpu"]
fn a_stroke_shows_on_the_display_copy_after_the_layer_is_deselected() {
    let _gpu = one_gpu_test();
    let (mut h, ids) = layers_harness(&[LOW, LOW]);
    let (bottom, top) = (ids[0], ids[1]);
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    let before = canvas_image(&mut h);
    pen_stroke(&mut h);
    settle(&mut h);
    assert!(h.state().globe.draws_full(top));
    let painted = canvas_image(&mut h);
    assert!(painted != before);
    assert!(middle(&mut h)[0] > grey_of(LOW) + 5);

    // The globe draws the layer from its copy, with the stroke.
    h.state_mut().select(Some(LayerRef::Raster(bottom)));
    load(&mut h);
    assert!(!h.state().globe.draws_full(top));
    let copy = canvas_image(&mut h);
    let differ = |a: &image::RgbaImage, b: &image::RgbaImage| {
        let pairs = a.pixels().zip(b.pixels());
        pairs.filter(|(a, b)| a.0[0].abs_diff(b.0[0]) > 2).count()
    };
    assert_eq!(differ(&copy, &painted), 0);
    assert!(differ(&copy, &before) > 100);
}

/// The elevation of an island around `center`, in meters. The coast is
/// about 0.5 radians from the center, and the valleys run to the coast.
fn island_meters(d: V3, center: V3) -> f64 {
    let ridges = (d[0] * 23.0).sin() * (d[1] * 19.0).cos() + (d[2] * 29.0).sin();
    let cone = 2600.0 * (1.0 - angle(d, center) / 0.5);
    (cone + 250.0 * ridges).max(-2500.0)
}

/// Puts an island on a height layer.
fn set_layer_island(h: &mut Harness<'static, AppState>, id: RasterId, lon: f64, lat: f64) {
    let center = lonlat_to_dir(lon, lat);
    let map = h.state_mut().globe.raster_map_mut(id).unwrap();
    let n = map.face_size();
    for face in 0..6 {
        for y in 0..n {
            for x in 0..n {
                let meters = island_meters(map.texel_dir(face, x, y), center);
                if meters > -2500.0 {
                    map.set(face, x, y, Elevation::default().level(meters));
                }
            }
        }
    }
}

/// The number of pixels with the color of a river in the left half and in
/// the right half of the canvas.
fn river_halves(h: &mut Harness<'static, AppState>) -> [usize; 2] {
    let img = canvas_image(h);
    let half = img.width() / 2;
    let river = |p: &image::Rgba<u8>| {
        let [r, g, b, _] = p.0.map(i32::from);
        b > r + 25 && b > g + 8
    };
    let count = |left: bool| {
        let pixels = img.enumerate_pixels();
        let side = pixels.filter(|(x, _, p)| (*x < half) == left && river(p));
        side.count()
    };
    [count(true), count(false)]
}

#[test]
#[ignore = "gpu"]
fn each_visible_height_layer_shows_its_rivers() {
    let _gpu = one_gpu_test();
    let mut state = state();
    state.globe.preview.graticule = false;
    state.globe.view = GlobeView::centered(0.0, 0.0);
    state.globe.set_face_size(LAYER_FACE_SIZE);
    // The island of the first layer is at the left, and the island of the
    // second layer is at the right. The land of each layer has no blue.
    let west = add_height(&mut state);
    let east = add_height(&mut state);
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (640.0, 480.0), 1.0, setup);
    h.set_render_every_step(true);
    set_layer_island(&mut h, west, -40.0, 0.0);
    set_layer_island(&mut h, east, 40.0, 0.0);
    for id in [west, east] {
        let bands = h.state_mut().globe.bands_mut(id).unwrap();
        two_bands(bands, [120; 3], [150, 140, 120]);
    }
    // The top layer is one half clear, so the layer below it shows.
    h.state_mut().set_raster_opacity(east, 0.5);
    load(&mut h);
    assert_eq!(h.state().globe.raster(), Some(east));
    canvas_image(&mut h)
        .save("../../target/app/test-layer-rivers.png")
        .unwrap();
    let both = river_halves(&mut h);
    assert!(both[0] > 40 && both[1] > 40, "{both:?}");
    // The layer that the brush does not paint has its own channel map on
    // the GPU. A channel map has 512 texels of 4 bytes along a face of 256,
    // and one more layer of texels holds its lakes.
    let one = 7 * 512 * 512 * 4;
    assert_eq!(h.state().globe.river_bytes(), 2 * one);

    // The rivers of a layer follow its opacity and its visibility.
    h.state_mut().set_raster_opacity(east, 1.0);
    let top = river_halves(&mut h);
    assert!(top[0] == 0 && top[1] > both[1], "{top:?}");
    h.state_mut().set_raster_opacity(east, 0.5);
    h.state_mut().set_raster_visible(east, false);
    let west_only = river_halves(&mut h);
    assert!(west_only[0] > both[0] && west_only[1] == 0, "{west_only:?}");
    // A hidden layer has no channel map for the picture.
    load(&mut h);
    assert_eq!(h.state().globe.river_bytes(), one);
    h.state_mut().set_raster_visible(east, true);
    load(&mut h);
    let again = river_halves(&mut h);
    assert!(again[0] > 40 && again[1] > 40, "{again:?}");

    // The selection does not change the rivers of a layer.
    h.state_mut().select(Some(LayerRef::Raster(west)));
    load(&mut h);
    let other = river_halves(&mut h);
    assert!(other[0] > 40 && other[1] > 40, "{other:?}");
    assert!(
        other[0].abs_diff(again[0]) * 4 < again[0],
        "{other:?} and {again:?}"
    );
    assert!(
        other[1].abs_diff(again[1]) * 4 < again[1],
        "{other:?} and {again:?}"
    );

    // Each layer has its own switch of the rivers. A layer with its rivers
    // off has no channel map.
    assert!(h.state_mut().set_raster_rivers(west, false));
    load(&mut h);
    let east_only = river_halves(&mut h);
    assert!(east_only[0] == 0 && east_only[1] > 40, "{east_only:?}");
    assert_eq!(h.state().globe.river_bytes(), one);
    assert!(h.state_mut().set_raster_rivers(east, false));
    load(&mut h);
    assert_eq!(river_halves(&mut h), [0, 0]);
    // A global switch does not change the rivers of a layer.
    h.state_mut().globe.preview.rivers = true;
    load(&mut h);
    assert_eq!(river_halves(&mut h), [0, 0]);
    assert!(h.state_mut().set_raster_rivers(west, true));
    assert!(h.state_mut().set_raster_rivers(east, true));
    load(&mut h);
    let back = river_halves(&mut h);
    assert!(back[0] > 40 && back[1] > 40, "{back:?}");

    // A layer that is not a height has no rivers and no channel map.
    h.state_mut().remove_raster(west);
    h.state_mut().remove_raster(east);
    let plain = plain_layer(h.state_mut(), "Plain", LAYER_FACE_SIZE);
    let center = lonlat_to_dir(0.0, 0.0);
    let map = h.state_mut().globe.raster_map_mut(plain).unwrap();
    for y in 0..LAYER_FACE_SIZE {
        for x in 0..LAYER_FACE_SIZE {
            let meters = island_meters(map.texel_dir(0, x, y), center);
            map.set(0, x, y, Elevation::default().level(meters));
        }
    }
    load(&mut h);
    assert_eq!(river_halves(&mut h), [0, 0]);
    assert_eq!(h.state().globe.river_bytes(), 0);
}

#[test]
#[ignore = "gpu"]
fn the_readout_shows_the_selected_raster_layer_or_the_top_visible_one() {
    let _gpu = one_gpu_test();
    let (mut h, ids) = layers_harness(&[LOW, HIGH]);
    let (bottom, top) = (ids[0], ids[1]);
    let c = h.state().globe.rect.center();
    h.event(egui::Event::PointerMoved(c));
    h.run_steps(2);
    // The range of each layer is from 0 to 100, with no unit.
    let value = |level: u16| {
        let value = f64::from(level) / 65535.0 * 100.0;
        vale_app::world::value_text(value, 100.0, "")
    };
    let text = |h: &Harness<'static, AppState>| h.state().readout_value().unwrap();
    // The selected layer is visible, so the readout has its value alone.
    assert_eq!(h.state().selected_layer, Some(LayerRef::Raster(top)));
    assert_eq!(text(&h), value(HIGH));
    h.state_mut().select(Some(LayerRef::Raster(bottom)));
    h.run_steps(2);
    assert_eq!(text(&h), value(LOW));
    // The selected layer is hidden. The readout has the top visible layer,
    // with its name.
    h.state_mut().set_raster_visible(bottom, false);
    h.run_steps(2);
    assert_eq!(text(&h), format!("Layer 1 {}", value(HIGH)));
    // No layer is selected.
    h.state_mut().set_raster_visible(bottom, true);
    h.state_mut().select(None);
    h.run_steps(2);
    assert_eq!(text(&h), format!("Layer 1 {}", value(HIGH)));
    h.state_mut().set_raster_visible(top, false);
    h.run_steps(2);
    assert_eq!(text(&h), format!("Layer 0 {}", value(LOW)));
    // The unit of the layer is in the text.
    let height = h.state_mut().add_height();
    h.state_mut()
        .globe
        .raster_map_mut(height)
        .unwrap()
        .fill(Elevation::default().level(1500.0));
    h.state_mut().select(None);
    h.run_steps(2);
    assert_eq!(text(&h), "Height 1500 m");
    // With no visible raster layer, the readout has no value.
    for id in [bottom, height] {
        h.state_mut().set_raster_visible(id, false);
    }
    h.run_steps(2);
    assert_eq!(h.state().readout_value(), None);
}

#[test]
#[ignore = "gpu"]
fn a_smaller_copy_takes_the_place_of_a_copy_with_no_frame_without_the_layer() {
    let _gpu = one_gpu_test();
    let (mut h, _) = layers_harness(&[]);
    let a = plain_layer(h.state_mut(), "A", 1024);
    let b = plain_layer(h.state_mut(), "B", 1024);
    // Each tile of each layer has memory, with one level in each texel.
    for (id, level) in [(a, LOW), (b, HIGH)] {
        let map = h.state_mut().globe.raster_map_mut(id).unwrap();
        map.fill(0);
        let n = map.face_size();
        for face in 0..6 {
            map.store_face(face, &vec![level; n * n]);
        }
    }
    h.state_mut().set_raster_opacity(b, 0.5);
    h.state_mut().select(None);
    load(&mut h);
    let mean = ((u16::from(grey_of(LOW)) + u16::from(grey_of(HIGH))) / 2) as u8;
    assert!(close(middle(&mut h), [mean; 3]));
    assert_eq!(h.state().globe.display_face_size(a), Some(1024));

    // The copies go to the GPU in many frames. Each frame shows the two
    // layers.
    let whole = h.state().globe.display_bytes();
    h.state_mut().globe.uploads.budget = 64 * 1024;
    h.state_mut().globe.display_budget = whole - 1;
    let mut frames = 0;
    let mut most = 0;
    while h.state().globe.display_face_size(b) != Some(512) || h.state().globe.loading() {
        let frame = h.render().unwrap();
        let at = h.state().globe.rect.center();
        let color = frame.get_pixel(at.x as u32, at.y as u32).0;
        assert!(
            close([color[0], color[1], color[2]], [mean; 3]),
            "{color:?} in frame {frames}"
        );
        most = most.max(h.state().globe.display_bytes());
        h.step();
        frames += 1;
        assert!(frames < 2000, "the copies did not reach the GPU");
    }
    assert!(frames >= 10, "{frames}");
    assert_eq!(h.state().globe.display_face_size(a), Some(512));
    // One layer at a time has two copies.
    assert!(most < whole + whole / 2, "{most} of {whole}");
    assert!(close(middle(&mut h), [mean; 3]));
    assert!(h.state().globe.display_bytes() < whole);
}

/// A globe whose heights rise along `axis`, so that the stop at sea level
/// is the great circle at a right angle to `axis`. Only that stop has a
/// line. Each color stop is white, so the line is the only dark color.
fn line_harness(display: RasterDisplay, axis: V3) -> Harness<'static, AppState> {
    line_harness_on(display, axis, render_state())
}

/// A harness as `line_harness` on this render state.
fn line_harness_on(
    display: RasterDisplay,
    axis: V3,
    render_state: egui_wgpu::RenderState,
) -> Harness<'static, AppState> {
    let white = [[255; 3]; 3];
    line_globe(display, axis, render_state, white, |along| 3000.0 * along)
}

/// A globe whose heights in meters are `height` of the distance along
/// `axis`, with the stops of `measure_stops`. Only the stop at sea level has
/// a line.
fn line_globe(
    display: RasterDisplay,
    axis: V3,
    render_state: egui_wgpu::RenderState,
    colors: [[u8; 3]; 3],
    height: impl Fn(f64) -> f64,
) -> Harness<'static, AppState> {
    const N: usize = 64;
    let mut h = gpu_harness_of(render_state, 1.0, N);
    show_as(h.state_mut(), display);
    hide_rivers(h.state_mut());
    let globe = &mut h.state_mut().globe;
    globe.preview.graticule = false;
    measure_stops(&mut globe.map.bands, colors);
    set_heights(&mut globe.map, |d| {
        height(d.iter().zip(axis).map(|(a, b)| a * b).sum())
    });
    set_coast_line(&mut h, true);
    h
}

/// A globe with the colors of a measured line, whose heights in meters are
/// `height` of the distance along `axis`. The highest stop
/// has a line, and no height crosses it, so the image with no coast line
/// draws the band edges in the same way.
fn measured_globe(axis: V3, height: impl Fn(f64) -> f64) -> Harness<'static, AppState> {
    let mut h = line_globe(
        RasterDisplay::Bands,
        axis,
        render_state(),
        MEASURE_COLORS,
        height,
    );
    set_top_line(&mut h);
    h
}

/// The dark part of each column in the middle third of the canvas, in
/// pixels. It is the change from the globe with no line.
fn line_columns(h: &mut Harness<'static, AppState>, name: &str) -> Vec<f32> {
    set_coast_line(h, false);
    let plain = canvas_image(h);
    set_coast_line(h, true);
    let lined = canvas_image(h);
    if std::env::var_os("VALE_LINE_IMAGES").is_some() {
        lined.save(format!("/tmp/line-{name}.png")).unwrap();
    }
    let height = lined.height();
    (lined.width() / 3..2 * lined.width() / 3)
        .map(|x| {
            (0..height)
                .map(|y| {
                    let a = f32::from(plain.get_pixel(x, y).0[0]).max(1.0);
                    let b = f32::from(lined.get_pixel(x, y).0[0]);
                    (a - b).max(0.0) / a
                })
                .sum()
        })
        .collect()
}

#[test]
#[ignore = "gpu"]
fn each_pixel_near_a_stop_line_finds_the_crossing_of_its_column() {
    let _gpu = one_gpu_test();
    let render_state = render_state();
    let mut h = line_harness_on(RasterDisplay::Bands, [0.0, 0.0, 1.0], render_state.clone());
    h.state_mut().globe.view = GlobeView::centered(0.0, 0.0);
    h.state_mut().globe.view.zoom = 4.0;
    canvas_image(&mut h);
    let places = gpu::nearest_places(&render_state);
    assert_eq!(places.len(), 1);
    let (_, [width, _], payloads) = &places[0];
    let (rect, view) = (h.state().globe.rect, h.state().globe.view);
    let reach = (LINE_WEIGHT / 2.0).ceil() as i32 + 1;
    let from = view.project(rect, lonlat_to_dir(-10.0, 0.0)).unwrap();
    let to = view.project(rect, lonlat_to_dir(10.0, 0.0)).unwrap();
    for x in (rect.width() / 3.0) as u32..(2.0 * rect.width() / 3.0) as u32 {
        let x = x + rect.min.x as u32;
        // The equator on the screen at the middle of the column.
        let t = (x as f32 + 0.5 - from.x) / (to.x - from.x);
        let line = from.y + t * (to.y - from.y);
        let row = line.floor() as i32;
        for y in row - reach..=row + reach {
            let payload = payloads[y as usize * *width as usize + x as usize];
            let seed = edges::unpack(payload).unwrap_or_else(|| panic!("no place at {x}, {y}"));
            let step = if seed.axis { [0.0, 1.0] } else { [1.0, 0.0] };
            let along = seed.t as f32 / edges::T_STEPS as f32;
            let place = [
                seed.base[0] as f32 + step[0] * along,
                seed.base[1] as f32 + step[1] * along,
            ];
            let what = format!("{x}, {y}: {seed:?}, line at {line}");
            assert!(place[0].abs() < 0.01, "{what}");
            let found = y as f32 + 0.5 + place[1];
            assert!((found - line).abs() < 0.25, "{what}");
        }
    }
}

/// The axis of a coast that is level on the screen at the middle of the
/// canvas, along the rows of the texels.
const LEVEL: V3 = [0.0, 0.0, 1.0];
/// The axis of a coast at a slant to the screen and to the texels. Next to
/// flat ground, the coast is a staircase of the texels, so only an even
/// slope has a straight coast at a slant.
const SLANT: V3 = [0.0, 0.287_347, 0.957_826];

/// Measures the coast line of a `measured_globe` of each axis. Returns the
/// columns with the slope of the line on the screen.
fn measure_coasts(axes: &[V3], height: fn(f64) -> f64, name: &str) -> Vec<(Vec<LineColumn>, f32)> {
    axes.iter()
        .enumerate()
        .map(|(i, &axis)| {
            let mut h = measured_globe(axis, height);
            h.state_mut().globe.view = GlobeView::centered(0.0, 0.11);
            let columns = measure_line(&mut h, &format!("{name}-{i}"));
            let (first, last) = (&columns[0], &columns[columns.len() - 1]);
            let slope = (last.center - first.center) / (columns.len() - 1) as f32;
            (columns, slope)
        })
        .collect()
}

/// Makes sure that the line of each column has the weight of the stop
/// across the line, within 0.25 px.
fn assert_line_weight(axes: &[V3], height: fn(f64) -> f64, name: &str) {
    for (columns, slope) in measure_coasts(axes, height, name) {
        let across = 1.0 / (1.0 + slope * slope).sqrt();
        for (x, c) in columns.iter().enumerate() {
            let weight = c.weight * across;
            let what = format!("{name}, slope {slope}: {weight} at column {x}, {c:?}");
            assert!((weight - LINE_WEIGHT).abs() < 0.25, "{what}");
        }
    }
}

#[test]
#[ignore = "gpu"]
fn a_stop_line_on_an_even_slope_has_its_weight() {
    let _gpu = one_gpu_test();
    assert_line_weight(&[LEVEL, SLANT], even_slope, "even slope");
}

#[test]
#[ignore = "gpu"]
fn a_stop_line_next_to_a_flat_sea_has_its_weight() {
    let _gpu = one_gpu_test();
    assert_line_weight(&[LEVEL], flat_sea, "flat sea");
}

#[test]
#[ignore = "gpu"]
fn a_stop_line_next_to_flat_land_has_its_weight() {
    let _gpu = one_gpu_test();
    assert_line_weight(&[LEVEL], flat_land, "flat land");
}

#[test]
#[ignore = "gpu"]
fn the_middle_of_a_stop_line_is_on_the_band_edge() {
    let _gpu = one_gpu_test();
    type Ground = fn(f64) -> f64;
    let cases: [(&[V3], Ground, &str); 3] = [
        (&[LEVEL, SLANT], even_slope, "even slope"),
        (&[LEVEL], flat_sea, "flat sea"),
        (&[LEVEL], flat_land, "flat land"),
    ];
    for (axes, height, name) in cases {
        for (columns, slope) in measure_coasts(axes, height, name) {
            let across = 1.0 / (1.0 + slope * slope).sqrt();
            for (x, c) in columns.iter().enumerate() {
                let off = (c.center - c.edge) * across;
                let what = format!("{name}, slope {slope}: {off} at column {x}, {c:?}");
                assert!(off.abs() < 0.25, "{what}");
            }
        }
    }
}

#[test]
#[ignore = "gpu"]
fn a_stop_line_shows_only_in_the_bands_display() {
    let _gpu = one_gpu_test();
    for display in [RasterDisplay::Gradient, RasterDisplay::Grey] {
        let mut h = line_harness(display, [0.0, 0.0, 1.0]);
        h.state_mut().globe.view = GlobeView::centered(45.0, 0.0);
        let columns = line_columns(&mut h, &format!("{display:?}"));
        assert!(
            columns.iter().all(|&c| c < 0.01),
            "{display:?}: {columns:?}"
        );
    }
}

#[test]
#[ignore = "gpu"]
fn the_switch_of_the_band_lines_hides_the_lines_and_their_passes() {
    let _gpu = one_gpu_test();
    let render_state = render_state();
    let mut h = line_harness_on(RasterDisplay::Bands, [0.0, 0.0, 1.0], render_state.clone());
    h.state_mut().globe.view = GlobeView::centered(45.0, 0.0);
    let on = line_columns(&mut h, "lines-on");
    assert!(on.iter().all(|&c| c > 0.5), "{on:?}");

    let id = brush_layer(&h);
    assert!(h.state_mut().set_raster_lines(id, false));
    let off = line_columns(&mut h, "lines-off");
    assert!(off.iter().all(|&c| c < 0.01), "{off:?}");
    // A change of the heights runs no passes of the lines.
    let runs = gpu::line_runs(&render_state);
    set_heights(&mut h.state_mut().globe.map, |d| 3000.0 * (d[2] + 0.01));
    next_frame(&mut h);
    assert_eq!(gpu::line_runs(&render_state), runs);

    assert!(h.state_mut().set_raster_lines(id, true));
    let back = line_columns(&mut h, "lines-back");
    assert!(back.iter().all(|&c| c > 0.5), "{back:?}");
}

#[test]
#[ignore = "gpu"]
fn a_stop_line_has_no_gap_at_a_cube_corner() {
    let _gpu = one_gpu_test();
    // The line goes through the corner at x, y, and z of 1.
    let s = 6f64.sqrt();
    let mut h = line_harness(RasterDisplay::Bands, [1.0 / s, 1.0 / s, -2.0 / s]);
    let lat = (1.0 / 3f64.sqrt()).asin().to_degrees();
    for zoom in [2.0, 15.0] {
        let globe = &mut h.state_mut().globe;
        globe.view = GlobeView::centered(45.0, lat);
        globe.view.zoom = zoom;
        let columns = line_columns(&mut h, &format!("corner-{zoom}"));
        // The line goes straight through the corner, so each column has the
        // same dark part, and it is more than the weight. The height filter
        // bends the line a little within one texel of the corner.
        let mut sorted = columns.clone();
        sorted.sort_by(f32::total_cmp);
        let median = sorted[sorted.len() / 2];
        assert!(median >= LINE_WEIGHT * 0.9, "{median}");
        for (x, &c) in columns.iter().enumerate() {
            let what = format!("corner at zoom {zoom}: {c} at column {x}");
            assert!((0.9 * median..1.3 * median).contains(&c), "{what}");
        }
    }
}

#[test]
#[ignore = "gpu"]
fn a_change_of_a_stop_line_shows_in_the_same_frame() {
    let _gpu = one_gpu_test();
    let mut h = line_harness(RasterDisplay::Bands, [0.0, 0.0, 1.0]);
    h.state_mut().globe.view = GlobeView::centered(0.0, 0.0);
    let frame = |h: &mut Harness<'static, AppState>| {
        h.step();
        let rect = h.state().globe.rect;
        let img = h.render().unwrap();
        let c = rect.center();
        img.get_pixel(c.x as u32, c.y as u32).0[0]
    };
    let lined = frame(&mut h);
    set_coast_line(&mut h, false);
    let plain = frame(&mut h);
    assert!(u16::from(plain) > u16::from(lined) + 100, "{plain} {lined}");
    set_coast_line(&mut h, true);
    assert_eq!(frame(&mut h), lined);
}

/// The next frame and its image.
fn next_frame(h: &mut Harness<'static, AppState>) -> image::RgbaImage {
    h.step();
    h.render().unwrap()
}

/// The middle and the number of the dark pixels in the column at the middle
/// of the canvas, within 40 rows of the middle.
fn dark_rows(h: &Harness<'static, AppState>, img: &image::RgbaImage) -> (f32, usize) {
    let c = h.state().globe.rect.center();
    let (x, y) = (c.x as u32, c.y as u32);
    let rows: Vec<u32> = (y - 40..y + 40)
        .filter(|&y| img.get_pixel(x, y).0[0] < 128)
        .collect();
    let sum: u32 = rows.iter().sum();
    (sum as f32 / rows.len().max(1) as f32 + 0.5, rows.len())
}

#[test]
#[ignore = "gpu"]
fn a_change_of_the_heights_moves_the_line_in_the_same_frame() {
    let _gpu = one_gpu_test();
    let mut h = measured_globe([0.0, 0.0, 1.0], even_slope);
    h.state_mut().globe.view = GlobeView {
        zoom: 4.0,
        ..GlobeView::centered(0.0, 0.0)
    };
    h.run_steps(3);
    let before = next_frame(&mut h);
    // The ground rises, and the coast moves to the south.
    let lift = 0.01;
    set_heights(&mut h.state_mut().globe.map, |d| even_slope(d[2] + lift));
    let moved = next_frame(&mut h);
    assert!(moved != before);
    assert!(
        moved == next_frame(&mut h),
        "the frame of the change is not final"
    );
    let (rect, view) = (h.state().globe.rect, h.state().globe.view);
    let lat = -f64::asin(lift).to_degrees();
    let coast = view.project(rect, lonlat_to_dir(0.0, lat)).unwrap();
    let (middle, count) = dark_rows(&h, &moved);
    assert!(count > 0);
    assert!((middle - coast.y).abs() < 1.0, "{middle}, not {}", coast.y);
}

#[test]
#[ignore = "gpu"]
fn a_frame_with_no_change_does_not_run_the_passes_of_the_lines() {
    let _gpu = one_gpu_test();
    let render_state = render_state();
    let mut h = line_harness_on(RasterDisplay::Bands, [0.0, 0.0, 1.0], render_state.clone());
    h.state_mut().globe.view = GlobeView::centered(0.0, 0.0);
    h.run_steps(3);
    let first = next_frame(&mut h);
    let runs = gpu::line_runs(&render_state);
    assert!(runs > 0);
    for _ in 0..3 {
        assert!(next_frame(&mut h) == first);
    }
    assert_eq!(gpu::line_runs(&render_state), runs);
    // A change of the heights, of the view, or of a line runs the passes.
    set_heights(&mut h.state_mut().globe.map, |d| 3000.0 * (d[2] + 0.01));
    next_frame(&mut h);
    let lifted = gpu::line_runs(&render_state);
    assert!(lifted > runs);
    h.state_mut().globe.view = GlobeView::centered(0.0, 0.5);
    next_frame(&mut h);
    let turned = gpu::line_runs(&render_state);
    assert!(turned > lifted);
    let bands = &mut h.state_mut().globe.map.bands;
    let sea = bands.sea().unwrap();
    let mut line = bands.stops()[sea].line;
    line.weight *= 2.0;
    assert!(bands.set_line(sea, line));
    next_frame(&mut h);
    assert!(gpu::line_runs(&render_state) > turned);
}

#[test]
#[ignore = "gpu"]
fn a_change_of_the_weight_of_a_line_shows_in_the_same_frame() {
    let _gpu = one_gpu_test();
    let mut h = measured_globe([0.0, 0.0, 1.0], even_slope);
    h.state_mut().globe.view = GlobeView::centered(0.0, 0.11);
    h.run_steps(3);
    let first = next_frame(&mut h);
    let (_, thin) = dark_rows(&h, &first);
    assert_eq!(thin, LINE_WEIGHT as usize);
    let bands = &mut h.state_mut().globe.map.bands;
    let line = StopLine {
        on: true,
        weight: 8.0,
        color: [0; 3],
        ..StopLine::default()
    };
    assert!(bands.set_line(bands.sea().unwrap(), line));
    let wide = next_frame(&mut h);
    assert_eq!(dark_rows(&h, &wide).1, 8);
    assert!(
        wide == next_frame(&mut h),
        "the frame of the change is not final"
    );
}

#[test]
fn the_desktop_panel_sets_the_line_of_the_selected_stop() {
    let mut h = harness();
    h.get_by_label(vale_app::ui::elevation::PANEL).click();
    h.run_steps(2);
    let id = h.state().shown_raster().unwrap().id;
    let sea = h.state().globe.map.bands.sea().unwrap();
    h.state_mut().globe.preview.selected = Some((id, sea));
    h.run_steps(2);
    h.get_by_label(vale_app::ui::pad::raster::LINE)
        .scroll_to_me();
    h.run();
    h.get_by_label(vale_app::ui::pad::raster::LINE).click();
    h.run_steps(2);
    assert!(h.state().globe.map.bands.stops()[sea].line.on);
    h.get_by_label(vale_app::ui::pad::raster::FROM_FILL)
        .scroll_to_me();
    h.run();
    h.get_by_label(vale_app::ui::pad::raster::FROM_FILL).click();
    h.run_steps(2);
    assert!(h.state().globe.map.bands.stops()[sea].line.darker);
}

#[test]
fn the_desktop_band_controls_rename_the_band() {
    use vale_app::ui::pad::raster::BAND_NAME;
    let mut h = harness();
    h.get_by_label(vale_app::ui::elevation::PANEL).click();
    h.run_steps(2);
    let id = h.state().shown_raster().unwrap().id;
    let sea = h.state().globe.map.bands.sea().unwrap();
    h.state_mut().globe.preview.selected = Some((id, sea));
    h.run_steps(2);
    h.get_by_label(BAND_NAME).scroll_to_me();
    h.run();
    h.get_by_label(BAND_NAME).click();
    h.run_steps(1);
    h.event(egui::Event::Text("Lowland".into()));
    h.run_steps(2);
    assert_eq!(h.state().globe.map.bands.name(sea), "Lowland");
    assert_eq!(h.state().globe.map.bands.name(sea + 1), "");
}

#[test]
fn the_desktop_list_has_one_row_per_band_with_the_card_controls() {
    use vale_app::ui::elevation::{BAND_COLOR, BAND_VALUE, REMOVE};
    use vale_app::ui::pad::raster::LINE;
    let mut h = harness();
    h.get_by_label(vale_app::ui::elevation::PANEL).click();
    h.run_steps(2);
    let id = h.state().shown_raster().unwrap().id;
    let count = h.state().globe.map.bands.colors().len();
    // The list has one row for each band, with the highest band first.
    let top = |h: &Harness<AppState>, i: usize| h.get_by_label(&band_row(i)).rect().top();
    for i in 1..count {
        assert!(top(&h, i) < top(&h, i - 1));
    }
    assert!(h.query_by_label(&band_row(count)).is_none());
    let sea = h.state().globe.map.bands.sea().unwrap();
    h.get_by_label(&band_row(sea)).click();
    h.run_steps(2);
    assert_eq!(h.state().globe.preview.selected, Some((id, sea)));
    h.get_by_label(&band_row(sea)).click();
    h.run_steps(2);
    assert_eq!(h.state().globe.preview.selected, None);

    // The selected band has the controls of its card: the band at sea level
    // has no value field and no remove, and the lowest band has only its
    // color.
    let controls = |h: &Harness<AppState>| {
        [BAND_COLOR, BAND_VALUE, LINE, REMOVE]
            .map(|name| h.query_all_by_label(name).next().is_some())
    };
    for (band, want) in [
        (sea + 2, [true, true, true, true]),
        (sea, [true, false, true, false]),
        (0, [true, false, false, false]),
    ] {
        h.get_by_label(&band_row(band)).scroll_to_me();
        h.run();
        h.get_by_label(&band_row(band)).click();
        h.run_steps(2);
        assert_eq!(h.state().globe.preview.selected, Some((id, band)));
        assert_eq!(controls(&h), want, "{band}");
    }
    // The remove joins the band with the band below, which keeps its color.
    let before = h.state().globe.map.bands.colors().to_vec();
    h.get_by_label(&band_row(sea + 2)).click();
    h.run_steps(2);
    h.get_by_label(REMOVE).scroll_to_me();
    h.run();
    h.get_by_label(REMOVE).click();
    h.run_steps(2);
    let mut want = before.clone();
    want.remove(sea + 2);
    assert_eq!(h.state().globe.map.bands.colors(), want);
}

#[test]
#[ignore = "gpu"]
fn a_stop_line_shows_only_where_the_values_cross_the_stop() {
    let _gpu = one_gpu_test();
    // Rough land from 150 m to 450 m, with many texels in one pixel. The slope
    // of the texels is large, but no value crosses sea level.
    const N: usize = 1024;
    let mut h = line_harness(RasterDisplay::Bands, [0.0, 0.0, 1.0]);
    let globe = &mut h.state_mut().globe;
    globe.set_face_size(N);
    let wave = |d: V3, f: f64, p: f64| {
        (f * d[0] + p).sin() * (f * d[1] + 2.0 * p).cos() * (f * d[2] + 0.5 * p).sin()
    };
    for face in 0..6 {
        for y in 0..N {
            for x in 0..N {
                let d = globe.map.texel_dir(face, x, y);
                let fine = 90.0 * wave(d, 400.0, 0.3) + 60.0 * wave(d, 900.0, 1.1);
                globe
                    .map
                    .set(face, x, y, Elevation::default().level(300.0 + fine));
            }
        }
    }
    globe.view = GlobeView::centered(20.0, 10.0);
    let columns = line_columns(&mut h, "rough land");
    let dark: f32 = columns.iter().sum();
    assert!(dark < 1.0, "{dark}");

    // A height at the stop is in the upper band, so flat land at sea level
    // has no line.
    let globe = &mut h.state_mut().globe;
    let sea = globe.map.bands.level(0.0);
    globe.map.fill(sea);
    let columns = line_columns(&mut h, "flat land at sea level");
    let dark: f32 = columns.iter().sum();
    assert!(dark < 1.0, "{dark}");
}

#[test]
#[ignore = "gpu"]
fn no_line_draws_at_the_top_of_the_range() {
    use vale_app::globe::preview::line_uniforms;
    use vale_terrain::Stop;
    let _gpu = one_gpu_test();
    // Ground that rises to the top of the range and stays there, with no
    // coast line.
    let top = |along: f64| (12000.0 * along).min(vale_terrain::DEFAULT_ELEV_MAX);
    let white = [[255; 3]; 3];
    let mut h = line_globe(
        RasterDisplay::Bands,
        [0.0, 0.0, 1.0],
        render_state(),
        white,
        top,
    );
    set_coast_line(&mut h, false);
    h.state_mut().globe.view = GlobeView::centered(0.0, 60.0);
    let plain = canvas_image(&mut h);

    // The stop at the top refuses a line, and a copy with a line there
    // drops it.
    let line = StopLine {
        on: true,
        weight: LINE_WEIGHT,
        color: [0; 3],
        ..StopLine::default()
    };
    let bands = &mut h.state_mut().globe.map.bands;
    let last = bands.stops().len() - 1;
    assert!(!bands.set_line(last, line));
    let mut stops: Vec<Stop> = bands.stops().to_vec();
    stops[last].line = line;
    let copy = Bands::from_range_parts(bands.min(), bands.max(), true, &stops, bands.colors());
    *bands = copy.unwrap();
    assert!(!bands.stops()[last].line.on);
    assert_eq!(line_uniforms(bands, 2.0)[last][0][3], 0.0);
    let lined = canvas_image(&mut h);
    assert!(plain == lined, "a line shows at the top of the range");

    // A line at the stop below the top shows on the slope.
    let bands = &mut h.state_mut().globe.map.bands;
    let inner = last - 1;
    assert!(bands.set_line(inner, line));
    let inner_lined = canvas_image(&mut h);
    let dark = inner_lined
        .pixels()
        .zip(plain.pixels())
        .filter(|(a, b)| u16::from(a.0[0]) + 40 < u16::from(b.0[0]))
        .count();
    assert!(dark > 20, "{dark}");
}

/// The raster layer that the brush paints.
fn brush_layer(h: &Harness<'static, AppState>) -> RasterId {
    h.state().shown_raster().unwrap().id
}

/// Turns the smoothing of a raster layer on or off, with a feature size in
/// points on land and on the sea floor.
fn set_smoothing(h: &mut Harness<'static, AppState>, id: RasterId, on: bool, points: f32) {
    let state = h.state_mut();
    assert!(state.set_raster_smoothing(id, on));
    assert!(state.set_raster_feature_size(id, points));
    assert!(state.set_raster_sea_feature_size(id, points));
    h.step();
}

/// A GPU harness with a greyscale layer of noise with `n` texels on a face,
/// at the zoom of the whole globe, with the smoothing on at 2 points.
fn smooth_harness(n: usize) -> Harness<'static, AppState> {
    let mut h = gpu_harness();
    show_as(h.state_mut(), RasterDisplay::Grey);
    hide_rivers(h.state_mut());
    let id = brush_layer(&h);
    set_smoothing(&mut h, id, true, 2.0);
    let globe = &mut h.state_mut().globe;
    globe.set_face_size(n);
    globe.preview.graticule = false;
    globe.view = GlobeView::centered(10.0, 20.0);
    set_noise(&mut h, &[0, 1, 2, 3, 4, 5], 0);
    h.run_steps(2);
    h
}

/// The world direction at the middle of a pixel of `canvas_image`.
fn pixel_dir(h: &Harness<'static, AppState>, px: u32, py: u32) -> V3 {
    let min = h.state().globe.rect.min;
    let pos = Pos2::new(
        min.x.ceil() + px as f32 + 0.5,
        min.y.ceil() + py as f32 + 0.5,
    );
    place(h, pos)
}

/// The grey of the field that the globe shows for a layer at a pixel of
/// `canvas_image`.
fn field_grey(h: &Harness<'static, AppState>, id: RasterId, px: u32, py: u32) -> f64 {
    let dir = pixel_dir(h, px, py);
    h.state().globe.shown_field(id, dir).unwrap() * 255.0
}

/// The pixels of a square of 7 by 7 pixels, 3 pixels apart, at the middle of
/// an image.
fn middle_pixels(img: &image::RgbaImage) -> Vec<(u32, u32)> {
    let (cx, cy) = (img.width() / 2, img.height() / 2);
    let mut out = Vec::new();
    for j in -3..=3i32 {
        for i in -3..=3i32 {
            out.push(((cx as i32 + 3 * i) as u32, (cy as i32 + 3 * j) as u32));
        }
    }
    out
}

/// Makes sure that each pixel shows the field of `shown_field`.
fn assert_shows_field(h: &Harness<'static, AppState>, img: &image::RgbaImage, id: RasterId) {
    for (px, py) in middle_pixels(img) {
        let grey = f64::from(img.get_pixel(px, py).0[0]);
        let field = field_grey(h, id, px, py);
        assert!(
            (grey - field).abs() <= 2.0,
            "{grey} and {field} at {px}, {py}"
        );
    }
}

#[test]
#[ignore = "gpu"]
fn the_display_shows_the_smooth_field_and_the_switch_shows_the_full_detail() {
    let _gpu = one_gpu_test();
    let mut h = smooth_harness(512);
    let id = brush_layer(&h);
    // A texel of level 0 is larger than a pixel at the middle, so the full
    // detail is level 0 there.
    h.state_mut().globe.view.zoom = 2.0;
    set_smoothing(&mut h, id, true, 8.0);
    let level = h.state().globe.smoothing_level(id);
    assert!(level >= 1.0, "{level}");
    let smooth = canvas_image(&mut h);
    assert_shows_field(&h, &smooth, id);

    set_smoothing(&mut h, id, false, 2.0);
    assert_eq!(h.state().globe.smoothing_level(id), 0.0);
    let full = canvas_image(&mut h);
    assert_shows_field(&h, &full, id);
    let pixels = middle_pixels(&full);
    let differ: u32 = pixels
        .iter()
        .map(|&(x, y)| u32::from(smooth.get_pixel(x, y).0[0].abs_diff(full.get_pixel(x, y).0[0])))
        .sum();
    let mean = differ as f64 / pixels.len() as f64;
    assert!(mean > 20.0, "{mean}");
}

#[test]
#[ignore = "gpu"]
fn the_full_detail_is_the_level_of_one_pixel_at_a_far_view() {
    let _gpu = one_gpu_test();
    let mut h = smooth_harness(512);
    let id = brush_layer(&h);
    set_smoothing(&mut h, id, false, 2.0);
    h.state_mut().globe.view.zoom = 0.5;
    let img = canvas_image(&mut h);
    let (x, y) = (img.width() / 2, img.height() / 2);
    let level = h.state().globe.pixel_level(pixel_dir(&h, x, y), 512);
    assert!(level >= 1.0, "{level}");
    assert_shows_field(&h, &img, id);

    h.state_mut().globe.view.zoom = 4.0;
    let img = canvas_image(&mut h);
    let level = h.state().globe.pixel_level(pixel_dir(&h, x, y), 512);
    assert!(level <= 0.0, "{level}");
    assert_shows_field(&h, &img, id);
}

#[test]
#[ignore = "gpu"]
fn a_size_of_zero_shows_the_full_detail() {
    let _gpu = one_gpu_test();
    let mut h = smooth_harness(512);
    let id = brush_layer(&h);
    set_smoothing(&mut h, id, true, 0.0);
    assert_eq!(h.state().globe.smoothing_level(id), 0.0);
    let zero = canvas_image(&mut h);
    set_smoothing(&mut h, id, false, 2.0);
    let off = canvas_image(&mut h);
    assert!(zero == off, "a size of zero is not the full detail");
    set_smoothing(&mut h, id, true, 2.0);
    assert!(canvas_image(&mut h) != off);
}

#[test]
#[ignore = "gpu"]
fn a_bump_smaller_than_the_feature_size_has_no_line_with_the_smoothing() {
    const N: usize = 256;
    let _gpu = one_gpu_test();
    let mut h = line_harness(RasterDisplay::Bands, [0.0, 0.0, 1.0]);
    let globe = &mut h.state_mut().globe;
    globe.set_face_size(N);
    globe.map.fill(Elevation::default().level(-500.0));
    // Four texels above the sea at the middle of face +x.
    for (x, y) in [(127, 127), (128, 127), (127, 128), (128, 128)] {
        globe.map.set(0, x, y, Elevation::default().level(1000.0));
    }
    assert!(angle(globe.map.texel_dir(0, 128, 128), [1.0, 0.0, 0.0]) < 0.01);
    globe.view = GlobeView::centered(0.0, 0.0);
    let id = brush_layer(&h);
    set_smoothing(&mut h, id, true, 8.0);
    let level = h.state().globe.smoothing_level(id);
    assert!(level >= 2.0, "{level}");
    let smooth: f32 = line_columns(&mut h, "smooth bump").iter().sum();
    set_smoothing(&mut h, id, false, 8.0);
    let full: f32 = line_columns(&mut h, "full bump").iter().sum();
    assert!(full > 3.0, "{full}");
    assert!(smooth < 0.5, "{smooth}");
}

/// The dark part of the middle third of the canvas that the line of the
/// stop at `index` adds, in pixels.
fn stop_ink(h: &mut Harness<'static, AppState>, index: usize, name: &str) -> f32 {
    let set = |h: &mut Harness<'static, AppState>, on| {
        let line = vale_terrain::StopLine {
            on,
            weight: lines::LINE_WEIGHT,
            color: [0; 3],
            ..Default::default()
        };
        assert!(h.state_mut().globe.map.bands.set_line(index, line));
    };
    set(h, false);
    let plain = canvas_image(h);
    set(h, true);
    let lined = canvas_image(h);
    if std::env::var_os("VALE_LINE_IMAGES").is_some() {
        lined.save(format!("/tmp/line-{name}.png")).unwrap();
    }
    let (w, height) = (lined.width(), lined.height());
    let ink = |x, y| {
        let a = f32::from(plain.get_pixel(x, y).0[0]).max(1.0);
        let b = f32::from(lined.get_pixel(x, y).0[0]);
        (a - b).max(0.0) / a
    };
    (w / 3..2 * w / 3)
        .flat_map(|x| (0..height).map(move |y| (x, y)))
        .map(|(x, y)| ink(x, y))
        .sum()
}

/// A layer at `ground` meters with a bump of four texels at `top` meters at
/// the middle of face +x, and stops at -2000 m, sea level, and 1500 m. The
/// land has the full detail, and the sea floor has `sea_size` points.
fn bump_harness(ground: f64, top: f64, sea_size: f32) -> (Harness<'static, AppState>, RasterId) {
    const N: usize = 256;
    let mut h = line_harness(RasterDisplay::Bands, [0.0, 0.0, 1.0]);
    let globe = &mut h.state_mut().globe;
    globe.set_face_size(N);
    globe
        .map
        .fill(vale_terrain::Elevation::default().level(ground));
    for (x, y) in [(127, 127), (128, 127), (127, 128), (128, 128)] {
        globe
            .map
            .set(0, x, y, vale_terrain::Elevation::default().level(top));
    }
    lines::set_stops(
        &mut globe.map.bands,
        true,
        &[-2000.0, 0.0, 1500.0],
        &[[255; 3]; 4],
    );
    globe.view = GlobeView::centered(0.0, 0.0);
    let id = brush_layer(&h);
    set_smoothing(&mut h, id, true, 0.0);
    let state = h.state_mut();
    assert!(state.set_raster_sea_feature_size(id, sea_size));
    assert!(state.set_raster_blend_depth(id, 100.0));
    h.step();
    (h, id)
}

#[test]
#[ignore = "gpu"]
fn a_sea_bump_smaller_than_the_sea_floor_size_has_no_line_and_a_land_bump_keeps_it() {
    let _gpu = one_gpu_test();
    // The stop at -2000 m is the second stop, and the stop at 1500 m is the
    // fourth.
    let (mut h, id) = bump_harness(-3000.0, -1000.0, 8.0);
    assert_eq!(h.state().globe.smoothing_level(id), 0.0);
    let level = h.state().globe.sea_smoothing_level(id);
    assert!(level >= 2.0, "{level}");
    let smooth = stop_ink(&mut h, 1, "smooth sea bump");
    assert!(h.state_mut().set_raster_sea_feature_size(id, 0.0));
    h.step();
    let full = stop_ink(&mut h, 1, "full sea bump");
    assert!(full > 3.0, "{full}");
    assert!(smooth < 0.5, "{smooth}");

    let (mut h, _) = bump_harness(500.0, 2500.0, 8.0);
    let land = stop_ink(&mut h, 3, "land bump");
    assert!(land > 3.0, "{land}");
}

/// A map of smooth waves over the sphere.
fn set_waves(map: &mut vale_terrain::Heightmap) {
    let n = map.face_size();
    let axes = [[0.3, 0.8, 0.5], [-0.7, 0.2, 0.6], [0.5, -0.4, 0.75]];
    for face in 0..6 {
        for y in 0..n {
            for x in 0..n {
                let d = map.texel_dir(face, x, y);
                let w: f64 = axes
                    .iter()
                    .enumerate()
                    .map(|(i, a)| {
                        (d.iter().zip(a).map(|(p, q)| p * q).sum::<f64>() * (9.0 + 4.0 * i as f64))
                            .sin()
                    })
                    .sum();
                map.set(face, x, y, (32768.0 + 9000.0 * w) as u16);
            }
        }
    }
}

#[test]
#[ignore = "gpu"]
fn the_smooth_field_has_no_seam_at_a_face_edge_or_at_a_cube_corner() {
    const N: usize = 256;
    const HALF: u32 = 20;
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    show_as(h.state_mut(), RasterDisplay::Grey);
    hide_rivers(h.state_mut());
    let globe = &mut h.state_mut().globe;
    globe.set_face_size(N);
    globe.preview.graticule = false;
    grey_bands(&mut globe.map.bands);
    set_waves(&mut globe.map);
    let id = brush_layer(&h);
    set_smoothing(&mut h, id, true, 8.0);
    for x in [-1.0, 0.0, 1.0f64] {
        for y in [-1.0, 0.0, 1.0f64] {
            for z in [-1.0, 0.0, 1.0f64] {
                if x.abs() + y.abs() + z.abs() < 2.0 {
                    continue;
                }
                let lat = z.atan2(x.hypot(y)).to_degrees();
                let lon = y.atan2(x).to_degrees();
                let globe = &mut h.state_mut().globe;
                globe.view = GlobeView::centered(lon, lat);
                globe.view.zoom = 1.5;
                show_as(h.state_mut(), RasterDisplay::Grey);
                let grey = canvas_image(&mut h);
                let level = h.state().globe.smoothing_level(id);
                assert!(level >= 1.0, "{level}");
                // The pixels around the place show the field of the CPU,
                // which has no seam.
                let (cx, cy) = (grey.width() / 2, grey.height() / 2);
                let mut field = Vec::new();
                for py in cy - HALF..=cy + HALF {
                    for px in cx - HALF..=cx + HALF {
                        let value = field_grey(&h, id, px, py);
                        let shown = f64::from(grey.get_pixel(px, py).0[0]);
                        let place = [x, y, z];
                        assert!(
                            (shown - value).abs() <= 2.0,
                            "{shown} and {value} at {px}, {py}, {place:?}"
                        );
                        field.push(value);
                    }
                }
                // The largest step of the field from a pixel to the next.
                let side = (2 * HALF + 1) as usize;
                let mut step = 0f64;
                for j in 0..side {
                    for i in 0..side {
                        let v = field[j * side + i];
                        if i + 1 < side {
                            step = step.max((v - field[j * side + i + 1]).abs());
                        }
                        if j + 1 < side {
                            step = step.max((v - field[(j + 1) * side + i]).abs());
                        }
                    }
                }
                // The bands are grey, so the steps of the Gradient display
                // are near those of the field.
                show_as(h.state_mut(), RasterDisplay::Gradient);
                let img = canvas_image(&mut h);
                let crop = image::imageops::crop_imm(
                    &img,
                    cx - HALF,
                    cy - HALF,
                    2 * HALF + 1,
                    2 * HALF + 1,
                )
                .to_image();
                let (largest, _) = largest_step(&crop);
                let limit = (3.0 * step).ceil() as u8 + 3;
                assert!(
                    largest <= limit,
                    "a step of {largest} at {:?}, limit {limit}",
                    [x, y, z]
                );
            }
        }
    }
}

#[test]
#[ignore = "gpu"]
fn the_detail_changes_with_no_jump_while_the_view_zooms() {
    let _gpu = one_gpu_test();
    let mut h = smooth_harness(512);
    let id = brush_layer(&h);
    // The places under the middle pixels at the first zoom.
    let img = canvas_image(&mut h);
    let pixels = middle_pixels(&img);
    let dirs: Vec<V3> = pixels.iter().map(|&(x, y)| pixel_dir(&h, x, y)).collect();
    let mut levels = Vec::new();
    let mut fields: Vec<Vec<f64>> = Vec::new();
    let mut zoom = 1.0;
    while zoom < 2.2 {
        h.state_mut().globe.view.zoom = zoom;
        let img = canvas_image(&mut h);
        // The display shows the field at each zoom.
        assert_shows_field(&h, &img, id);
        let globe = &h.state().globe;
        levels.push(globe.smoothing_level(id));
        fields.push(
            dirs.iter()
                .map(|d| globe.shown_field(id, *d).unwrap() * 255.0)
                .collect(),
        );
        zoom *= 1.03;
    }
    // The levels cross a whole level.
    let (first, last) = (levels[0], *levels.last().unwrap());
    assert!(first > 1.5 && last < 1.0, "{first} {last}");
    // A step of the zoom changes the level by log2(1.03), so a place
    // changes by that part of the grey range at most.
    let limit = 1.03f64.log2() * 255.0;
    let mut total = 0.0;
    for pair in fields.windows(2) {
        for (a, b) in pair[0].iter().zip(&pair[1]) {
            let step = (a - b).abs();
            assert!(step <= limit, "a step of {step}, limit {limit}");
            total += step;
        }
    }
    assert!(total > 50.0, "{total}");
}

#[test]
#[ignore = "gpu"]
fn a_stroke_shows_in_the_smooth_display_while_the_pen_is_down() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    show_as(h.state_mut(), RasterDisplay::Grey);
    h.state_mut().globe.preview.graticule = false;
    let id = brush_layer(&h);
    set_smoothing(&mut h, id, true, 8.0);
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(1);
    let level = h.state().globe.smoothing_level(id);
    assert!(level >= 1.0, "{level}");
    let before = canvas_image(&mut h);
    let c = h.state().globe.rect.center();
    let under = place(&h, c - Vec2::new(35.0, 0.0));
    let base = h.state().globe.map.base();
    let (from, to) = (c - Vec2::new(40.0, 0.0), c + Vec2::new(40.0, 0.0));
    button(&mut h, egui::PointerButton::Primary, from, true);
    h.step();
    for i in 1..=8 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 8.0)));
        h.step();
    }
    // The frame with the pen still down, cut as `canvas_image` cuts it.
    let rect = h.state().globe.rect;
    let (x0, y0) = (rect.min.x.ceil(), rect.min.y.ceil());
    let frame = h.render().unwrap();
    let during = image::imageops::crop_imm(
        &frame,
        x0 as u32,
        y0 as u32,
        before.width(),
        before.height(),
    )
    .to_image();
    // The CPU heightmap gets the stroke after the pen goes up.
    assert!(h.state().globe.busy());
    assert_eq!(h.state().globe.map.sample(under), base);
    // A place under the stroke, far from the brush circle at the pen.
    let at = from + Vec2::new(5.0, 0.0);
    let (px, py) = ((at.x - x0) as u32, (at.y - y0) as u32);
    let red = |img: &image::RgbaImage| img.get_pixel(px, py).0[0];
    assert!(
        red(&during) > red(&before) + 4,
        "{} and {}",
        red(&during),
        red(&before)
    );
    button(&mut h, egui::PointerButton::Primary, to, false);
    settle(&mut h);
}

#[test]
#[ignore = "gpu"]
fn the_readout_and_the_brush_read_the_full_detail_with_the_smoothing() {
    let _gpu = one_gpu_test();
    let mut h = smooth_harness(512);
    let id = brush_layer(&h);
    assert!(h.state().globe.smoothing_level(id) >= 1.0);
    let c = h.state().globe.rect.center();
    let mut differ = false;
    for offset in [0.0, 7.0, 13.0, 21.0] {
        let pos = c + Vec2::new(offset, offset / 2.0);
        h.event(egui::Event::PointerMoved(pos));
        h.step();
        let dir = place(&h, pos);
        let map = &h.state().globe.map;
        let level = map.sample(dir);
        assert_eq!(h.state().cursor_value, Some(map.bands.value(level)));
        let shown = h.state().globe.shown_field(id, dir).unwrap();
        differ |= (shown - f64::from(level) / 65535.0).abs() > 0.02;
        h.state_mut().globe.pick(Some(dir));
        assert_eq!(h.state().globe.brush.flatten_level, Some(level));
    }
    assert!(differ, "the smooth field is the full detail");
}

#[test]
#[ignore = "gpu"]
fn the_switch_of_one_layer_does_not_change_the_other() {
    let _gpu = one_gpu_test();
    let (mut h, ids) = layers_harness(&[LOW, HIGH]);
    let (a, b) = (ids[0], ids[1]);
    layer_noise(&mut h, a, 1);
    layer_noise(&mut h, b, 2);
    set_smoothing(&mut h, a, true, 8.0);
    set_smoothing(&mut h, b, true, 8.0);
    load(&mut h);
    let dir = place(&h, h.state().globe.rect.center());
    let globe = &h.state().globe;
    let (level_a, field_a) = (globe.smoothing_level(a), globe.shown_field(a, dir).unwrap());
    let (level_b, field_b) = (globe.smoothing_level(b), globe.shown_field(b, dir).unwrap());
    assert!(level_a >= 1.0 && level_b >= 1.0, "{level_a} {level_b}");
    let before = canvas_image(&mut h);

    set_smoothing(&mut h, a, false, 8.0);
    let after = canvas_image(&mut h);
    let globe = &h.state().globe;
    assert_eq!(globe.smoothing_level(a), 0.0);
    let full = vale_terrain::Pyramid::new(globe.display_map(a).unwrap()).field(dir, 0.0);
    assert_eq!(globe.shown_field(a, dir), Some(full));
    assert!(full != field_a);
    assert_eq!(globe.smoothing_level(b), level_b);
    assert_eq!(globe.shown_field(b, dir), Some(field_b));
    assert!(after == before, "the top layer changed");

    // With the top layer clear, the bottom layer shows its full detail.
    h.state_mut().set_raster_opacity(b, 0.0);
    let img = canvas_image(&mut h);
    assert_shows_field(&h, &img, a);
}

/// The face size of the tests of features smaller than one pixel. A texel
/// is about 0.3 px at the zoom of the whole globe.
const FINE_FACE_SIZE: usize = 1024;

/// A globe of sea with the colors of a measured line and the full detail.
/// `land` gives the texels of face +x that are land.
fn fine_globe(land: &[(usize, usize)]) -> Harness<'static, AppState> {
    let axis = [0.0, 0.0, 1.0];
    let mut h = measured_globe(axis, |_| -500.0);
    let globe = &mut h.state_mut().globe;
    globe.set_face_size(FINE_FACE_SIZE);
    globe.map.fill(Elevation::default().level(-500.0));
    for &(x, y) in land {
        globe.map.set(0, x, y, Elevation::default().level(1000.0));
    }
    let id = brush_layer(&h);
    set_smoothing(&mut h, id, false, 2.0);
    h
}

/// The largest difference of a color channel between two images, in a
/// square of `half` pixels around the middle.
fn largest_change(a: &image::RgbaImage, b: &image::RgbaImage, half: u32) -> u8 {
    let (cx, cy) = (a.width() / 2, a.height() / 2);
    let mut most = 0;
    for y in cy - half..cy + half {
        for x in cx - half..cx + half {
            let (p, q) = (a.get_pixel(x, y).0, b.get_pixel(x, y).0);
            for c in 0..3 {
                most = most.max(p[c].abs_diff(q[c]));
            }
        }
    }
    most
}

#[test]
#[ignore = "gpu"]
fn an_island_smaller_than_one_pixel_has_no_line_and_no_land_color() {
    let _gpu = one_gpu_test();
    let middle = FINE_FACE_SIZE / 2;
    let islands = [
        vec![(middle, middle)],
        vec![(middle, middle), (middle + 1, middle)],
        vec![
            (middle, middle),
            (middle, middle + 1),
            (middle + 1, middle),
            (middle + 1, middle + 1),
        ],
    ];
    let mut sea = fine_globe(&[]);
    for island in islands {
        let mut h = fine_globe(&island);
        // The island moves across the pixel centers in steps of about 0.2 px.
        for (lon, lat) in [
            (0.0, 0.0),
            (0.06, 0.0),
            (0.0, 0.06),
            (0.03, 0.09),
            (0.09, 0.03),
        ] {
            let view = GlobeView::centered(lon, lat);
            h.state_mut().globe.view = view;
            sea.state_mut().globe.view = view;
            let (shown, plain) = (canvas_image(&mut h), canvas_image(&mut sea));
            let change = largest_change(&shown, &plain, 12);
            assert!(change <= 2, "{island:?} at {lon}, {lat}: {change}");
        }
        // Closer, the island is larger than a pixel, and it shows.
        let view = GlobeView {
            zoom: 16.0,
            ..GlobeView::centered(0.0, 0.0)
        };
        h.state_mut().globe.view = view;
        sea.state_mut().globe.view = view;
        let (shown, plain) = (canvas_image(&mut h), canvas_image(&mut sea));
        assert!(largest_change(&shown, &plain, 12) > 100, "{island:?}");
    }
}

/// A shape of land on the screen, in pixels of the whole frame.
#[derive(Clone, Copy, Debug)]
enum Shape {
    /// A corner at `tip`, open toward the angle `toward` in radians, with
    /// half of its angle `half`. Convex: land inside the corner. Concave:
    /// sea inside.
    Corner {
        tip: [f64; 2],
        toward: f64,
        half: f64,
        convex: bool,
    },
    /// A channel of sea of `width` through land along the angle `along`,
    /// or a ridge of land through sea.
    Channel {
        at: [f64; 2],
        along: f64,
        width: f64,
        sea: bool,
    },
    /// A round island.
    Island { at: [f64; 2], radius: f64 },
    /// Land above a coast with bends 2 to 3 px across, about the row `y`.
    Jagged { y: f64 },
}

impl Shape {
    /// A signed distance in pixels, positive on land. It is exact near the
    /// coast on each side.
    fn land(&self, p: [f64; 2]) -> f64 {
        match *self {
            Shape::Corner {
                tip,
                toward,
                half,
                convex,
            } => {
                let q = [p[0] - tip[0], p[1] - tip[1]];
                // The normals of the two sides, toward the inside.
                let (a, b) = (toward + half, toward - half);
                let n1 = [a.sin(), -a.cos()];
                let n2 = [-b.sin(), b.cos()];
                let f = (q[0] * n1[0] + q[1] * n1[1]).min(q[0] * n2[0] + q[1] * n2[1]);
                if convex { f } else { -f }
            }
            Shape::Channel {
                at,
                along,
                width,
                sea,
            } => {
                let n = [-along.sin(), along.cos()];
                let f = ((p[0] - at[0]) * n[0] + (p[1] - at[1]) * n[1]).abs() - width / 2.0;
                if sea { f } else { -f }
            }
            Shape::Island { at, radius } => radius - (p[0] - at[0]).hypot(p[1] - at[1]),
            Shape::Jagged { .. } => self.jagged(p[0])[0] - p[1],
        }
    }

    /// The row of a `Jagged` coast at a column, and its slope.
    fn jagged(&self, x: f64) -> [f64; 2] {
        let Shape::Jagged { y } = *self else {
            unreachable!("only a jagged coast has rows");
        };
        let waves = [(0.8, 12.0, 0.3), (1.2, 19.0, 1.1), (2.0, 31.0, 2.0)];
        let mut out = [y, 0.0];
        for (a, length, phase) in waves {
            let k = std::f64::consts::TAU / length;
            out[0] += a * (k * x + phase).sin();
            out[1] += a * k * (k * x + phase).cos();
        }
        out
    }

    /// The distance in pixels to the coast.
    fn coast(&self, p: [f64; 2]) -> f64 {
        let ray = |o: [f64; 2], e: [f64; 2]| {
            let q = [p[0] - o[0], p[1] - o[1]];
            let t = (q[0] * e[0] + q[1] * e[1]).max(0.0);
            ((q[0] - t * e[0]).powi(2) + (q[1] - t * e[1]).powi(2)).sqrt()
        };
        match *self {
            Shape::Corner {
                tip, toward, half, ..
            } => {
                let (a, b) = (toward + half, toward - half);
                ray(tip, [a.cos(), a.sin()]).min(ray(tip, [b.cos(), b.sin()]))
            }
            Shape::Channel { .. } | Shape::Island { .. } => self.land(p).abs(),
            Shape::Jagged { .. } => (-64..=64)
                .map(|k| {
                    let x = p[0] + f64::from(k) / 16.0;
                    (x - p[0]).hypot(self.jagged(x)[0] - p[1])
                })
                .fold(f64::MAX, f64::min),
        }
    }
}

/// The land and the ink of each pixel of a frame, from 0 to 1.
struct Cover {
    width: u32,
    land: Vec<f64>,
    ink: Vec<f64>,
}

impl Cover {
    /// The value at a place, from the 4 pixel centers around it.
    fn at(values: &[f64], width: u32, p: [f64; 2]) -> f64 {
        let (x, y) = (p[0] - 0.5, p[1] - 0.5);
        let (i, j) = (x.floor(), y.floor());
        let (s, t) = (x - i, y - j);
        let v = |a: f64, b: f64| values[(b as u32 * width + a as u32) as usize];
        let top = v(i, j) * (1.0 - s) + v(i + 1.0, j) * s;
        let bottom = v(i, j + 1.0) * (1.0 - s) + v(i + 1.0, j + 1.0) * s;
        top * (1.0 - t) + bottom * t
    }

    /// The places along a line where `values` crosses 0.5, as distances
    /// from `from` along `dir`.
    fn crossings(&self, ink: bool, from: [f64; 2], dir: [f64; 2], reach: f64) -> Vec<f64> {
        let values = if ink { &self.ink } else { &self.land };
        let mut out = Vec::new();
        let mut last: Option<(f64, f64)> = None;
        let mut s = -reach;
        while s <= reach {
            let v = Cover::at(
                values,
                self.width,
                [from[0] + s * dir[0], from[1] + s * dir[1]],
            );
            if let Some((ls, lv)) = last
                && (lv < 0.5) != (v < 0.5)
            {
                out.push(ls + (0.5 - lv) / (v - lv) * (s - ls));
            }
            last = Some((s, v));
            s += 0.01;
        }
        out
    }
}

/// The cover of the ideal picture of a shape: each pixel has the part of
/// its square on land, and the part within `half` of the coast.
fn ideal_cover(shape: Shape, width: u32, height: u32, half: f64) -> Cover {
    const N: u32 = 8;
    let mut land = vec![0.0; (width * height) as usize];
    let mut ink = land.clone();
    for y in 0..height {
        for x in 0..width {
            let i = (y * width + x) as usize;
            if shape.coast([x as f64 + 0.5, y as f64 + 0.5]) > half + 2.0 {
                land[i] = f64::from(shape.land([x as f64 + 0.5, y as f64 + 0.5]) > 0.0);
                continue;
            }
            for sy in 0..N {
                for sx in 0..N {
                    let p = [
                        x as f64 + (f64::from(sx) + 0.5) / f64::from(N),
                        y as f64 + (f64::from(sy) + 0.5) / f64::from(N),
                    ];
                    let k = 1.0 / f64::from(N * N);
                    if shape.land(p) > 0.0 {
                        land[i] += k;
                    }
                    if shape.coast(p) <= half {
                        ink[i] += k;
                    }
                }
            }
        }
    }
    Cover { width, land, ink }
}

/// The cover of a shape on the globe, with the full detail of a fine face.
fn drawn_cover(shape: Shape) -> Cover {
    let axis = [0.0, 0.0, 1.0];
    let mut h = measured_globe(axis, |_| -500.0);
    let view = GlobeView::centered(0.0, 0.0);
    let rect = h.state().globe.rect;
    let globe = &mut h.state_mut().globe;
    globe.view = view;
    globe.set_face_size(FINE_FACE_SIZE);
    globe.map.fill(Elevation::default().level(-500.0));
    let r = view.radius(rect);
    let c = rect.center();
    for y in 0..FINE_FACE_SIZE {
        for x in 0..FINE_FACE_SIZE {
            let v = view.rot.mul_vec(globe.map.texel_dir(0, x, y));
            let p = [f64::from(c.x) + v[0] * r, f64::from(c.y) - v[1] * r];
            let m = (30.0 * shape.land(p)).clamp(-1000.0, 1000.0);
            globe.map.set(0, x, y, Elevation::default().level(m));
        }
    }
    let id = brush_layer(&h);
    set_smoothing(&mut h, id, false, 2.0);
    let frame = |h: &mut Harness<'static, AppState>| {
        h.remove_cursor();
        h.run_steps(2);
        h.render().unwrap()
    };
    set_coast_line(&mut h, false);
    let plain = frame(&mut h);
    set_coast_line(&mut h, true);
    let lined = frame(&mut h);
    let mut land = Vec::new();
    let mut ink = Vec::new();
    for (a, b) in plain.pixels().zip(lined.pixels()) {
        let red = f64::from(a.0[0]).max(1.0);
        land.push(f64::from(a.0[1]) / red);
        ink.push(((red - f64::from(b.0[0])) / red).max(0.0));
    }
    Cover {
        width: plain.width(),
        land,
        ink,
    }
}

/// The tips of the shapes on the screen: off the pixel centers by different
/// parts of a pixel, with an angle of the shape.
fn tips(rect: egui::Rect) -> [([f64; 2], f64); 2] {
    let c = rect.center();
    let (x, y) = (f64::from(c.x), f64::from(c.y));
    [
        ([x + 0.3, y + 0.17], 30f64.to_radians()),
        ([x + 0.71, y + 0.55], 75f64.to_radians()),
    ]
}

/// The canvas of the measured globe.
fn measured_rect() -> egui::Rect {
    measured_globe([0.0, 0.0, 1.0], |_| -500.0)
        .state()
        .globe
        .rect
}

/// The size of the frame of the GPU harness.
const FRAME: (u32, u32) = (640, 480);

#[test]
#[ignore = "gpu"]
fn a_corner_keeps_its_point_and_the_round_end_of_its_line() {
    let _gpu = one_gpu_test();
    let half = f64::from(LINE_WEIGHT) / 2.0;
    for (tip, toward) in tips(measured_rect()) {
        for (degrees, convex) in [(90.0, true), (45.0, true), (90.0, false), (45.0, false)] {
            let angle = f64::to_radians(degrees) / 2.0;
            let shape = Shape::Corner {
                tip,
                toward,
                half: angle,
                convex,
            };
            let drawn = drawn_cover(shape);
            let ideal = ideal_cover(shape, FRAME.0, FRAME.1, half);
            // Along the line through the middle of the corner.
            let dir = [toward.cos(), toward.sin()];
            let what = format!("{degrees} degrees, convex {convex}, at {tip:?}");
            let edge = |c: &Cover| {
                let x = c.crossings(false, tip, dir, 7.0);
                assert_eq!(x.len(), 1, "{what}: {x:?}");
                x[0]
            };
            let (a, b) = (edge(&drawn), edge(&ideal));
            assert!((a - b).abs() < 0.25, "{what}: edge at {a}, not {b}");
            let ink = |c: &Cover| {
                let x = c.crossings(true, tip, dir, 7.0);
                assert_eq!(x.len(), 2, "{what}: {x:?}");
                [x[0], x[1]]
            };
            let (a, b) = (ink(&drawn), ink(&ideal));
            for k in 0..2 {
                let off = (a[k] - b[k]).abs();
                assert!(off < 0.25, "{what}: line ends at {a:?}, not {b:?}");
            }
        }
    }
}

/// Makes sure that a channel has its width and the width of its lines in
/// each row, within 0.25 px.
fn assert_channel(width: f64, sea: bool) {
    let half = f64::from(LINE_WEIGHT) / 2.0;
    for (at, toward) in tips(measured_rect()) {
        // About up and down on the screen.
        let along = toward + 50f64.to_radians();
        let shape = Shape::Channel {
            at,
            along,
            width,
            sea,
        };
        let drawn = drawn_cover(shape);
        let ideal = ideal_cover(shape, FRAME.0, FRAME.1, half);
        let n = [-along.sin(), along.cos()];
        for k in -10..=10 {
            let from = [
                at[0] + f64::from(k) * along.cos(),
                at[1] + f64::from(k) * along.sin(),
            ];
            let span = |c: &Cover, ink: bool| {
                let x = c.crossings(ink, from, n, 8.0);
                assert!(x.len() >= 2, "{width}, sea {sea}, row {k}: {x:?}");
                x[x.len() - 1] - x[0]
            };
            for ink in [false, true] {
                let (a, b) = (span(&drawn, ink), span(&ideal, ink));
                let what = format!("{width}, sea {sea}, ink {ink}, row {k}: {a}, not {b}");
                assert!((a - b).abs() < 0.25, "{what}");
            }
        }
    }
}

#[test]
#[ignore = "gpu"]
fn an_inlet_has_its_width_and_its_lines() {
    let _gpu = one_gpu_test();
    assert_channel(1.5, true);
    assert_channel(3.0, true);
}

#[test]
#[ignore = "gpu"]
fn a_ridge_two_pixels_wide_has_its_width_and_its_lines() {
    let _gpu = one_gpu_test();
    assert_channel(2.0, false);
}

#[test]
#[ignore = "gpu"]
fn the_line_around_a_small_island_has_its_weight() {
    let _gpu = one_gpu_test();
    let half = f64::from(LINE_WEIGHT) / 2.0;
    for ((at, _), radius) in tips(measured_rect()).into_iter().zip([6.0, 9.5]) {
        let shape = Shape::Island { at, radius };
        let drawn = drawn_cover(shape);
        let ideal = ideal_cover(shape, FRAME.0, FRAME.1, half);
        for ray in 0..64 {
            let a = f64::from(ray) * std::f64::consts::TAU / 64.0;
            let dir = [a.cos(), a.sin()];
            let from = [at[0] + radius * dir[0], at[1] + radius * dir[1]];
            let what = format!("radius {radius}, ray {ray}");
            let ink = |c: &Cover| {
                let x = c.crossings(true, from, dir, half + 2.0);
                assert_eq!(x.len(), 2, "{what}: {x:?}");
                x[1] - x[0]
            };
            let (w, ideal_w) = (ink(&drawn), ink(&ideal));
            assert!(
                (w - ideal_w).abs() < 0.25,
                "{what}: weight {w}, not {ideal_w}"
            );
            let edge = |c: &Cover| c.crossings(false, from, dir, 1.5);
            let (e, ideal_e) = (edge(&drawn), edge(&ideal));
            assert_eq!(e.len(), 1, "{what}: {e:?}");
            assert!(
                (e[0] - ideal_e[0]).abs() < 0.25,
                "{what}: edge {e:?}, not {ideal_e:?}"
            );
        }
    }
}

#[test]
#[ignore = "gpu"]
fn the_line_of_a_jagged_coast_has_its_weight_and_no_spikes() {
    let _gpu = one_gpu_test();
    let half = f64::from(LINE_WEIGHT) / 2.0;
    let c = measured_rect().center();
    let (cx, cy) = (f64::from(c.x), f64::from(c.y));
    let shape = Shape::Jagged { y: cy + 0.3 };
    let drawn = drawn_cover(shape);
    for k in -240..=240 {
        let x = cx + f64::from(k) / 4.0;
        let [y, slope] = shape.jagged(x);
        let n = 1.0 / (1.0 + slope * slope).sqrt();
        let found = drawn.crossings(true, [x, y], [slope * n, -n], half + 3.0);
        let what = format!("column {x}: {found:?}");
        let [a, b] = found[..] else {
            panic!("{what}");
        };
        assert!((b - a - 2.0 * half).abs() < 0.25, "{what}");
        assert!(((a + b) / 2.0).abs() < 0.25, "{what}");
    }
    // Each pixel that the line covers more than half is within half of the
    // weight of the coast.
    for py in (cy - 12.0) as u32..(cy + 12.0) as u32 {
        for px in (cx - 60.0) as u32..(cx + 60.0) as u32 {
            let ink = drawn.ink[(py * drawn.width + px) as usize];
            let d = shape.coast([f64::from(px) + 0.5, f64::from(py) + 0.5]);
            assert!(ink <= 0.5 || d < half + 0.25, "{px}, {py}: {ink} at {d}");
        }
    }
}

/// The places of the coasts at each zoom: on the equator across a face
/// edge, and on the circle of latitude through a cube corner. Each has the
/// longitude and the latitude of the middle of the view, in degrees.
const COAST_PLACES: [(&str, f64, f64); 2] = [
    ("face edge", 45.0, 0.0),
    ("cube corner", 45.0, 35.264_389_682_754_654),
];

const ZOOMS: [f64; 5] = [1.0, 4.0, 15.0, 40.0, vale_app::globe::view::ZOOM_MAX];

/// The latitude of the measured place nearest to the middle column of the
/// canvas, in degrees.
fn coast_lat(h: &Harness<'static, AppState>, found: &[lines::Across]) -> f64 {
    let scale = h.ctx.pixels_per_point();
    let globe = &h.state().globe;
    let origin = (globe.rect.min * scale).ceil();
    let middle = f64::from(globe.rect.width() * scale) / 2.0;
    let off = |a: &lines::Across| (a.at[0] - middle).abs();
    let near = found
        .iter()
        .min_by(|a, b| off(a).total_cmp(&off(b)))
        .unwrap();
    let px = egui::pos2(near.at[0] as f32, near.at[1] as f32);
    let dir = globe.unproject(((origin.to_vec2() + px.to_vec2()) / scale).to_pos2());
    vale_terrain::math::dir_to_lonlat(dir.unwrap()).1
}

/// Makes sure that the coast line of `ground` has its weight across the
/// line and its middle on the band edge on the globe, at each zoom and
/// place, with 1 and 2 pixels per point.
fn assert_globe_coasts(ground: fn(f64) -> f64, name: &str) {
    for scale in [1.0, 2.0] {
        for (place, lon, lat) in COAST_PLACES {
            let z = lat.to_radians().sin();
            let mut h = gpu_harness_of(render_state(), scale, 64);
            lines::measured_scene(&mut h, move |d| ground(d[2] - z));
            // The filter of the heights moves the coast of flat ground by
            // part of a texel, which is more than the view at the highest
            // zoom. Each zoom looks at the coast that the last zoom found.
            let mut center = lat;
            for zoom in ZOOMS {
                let globe = &mut h.state_mut().globe;
                globe.view = GlobeView::centered(lon, center);
                globe.view.zoom = zoom;
                let what = format!("{name}, {place}, zoom {zoom}, {scale} px per point");
                let found = lines::measure_across(&mut h, &what);
                lines::assert_across(&found, scale, 20, &what);
                center = coast_lat(&h, &found);
            }
        }
    }
}

#[test]
#[ignore = "gpu"]
fn a_stop_line_on_an_even_slope_has_its_weight_at_each_zoom() {
    let _gpu = one_gpu_test();
    assert_globe_coasts(even_slope, "even slope");
}

#[test]
#[ignore = "gpu"]
fn a_stop_line_next_to_a_flat_sea_has_its_weight_at_each_zoom() {
    let _gpu = one_gpu_test();
    assert_globe_coasts(flat_sea, "flat sea");
}

#[test]
#[ignore = "gpu"]
fn a_stop_line_next_to_flat_land_has_its_weight_at_each_zoom() {
    let _gpu = one_gpu_test();
    assert_globe_coasts(flat_land, "flat land");
}

/// Makes sure that a band edge stays within half a pixel of the place where
/// the vector layers draw it, in each column, at the highest zoom.
#[test]
#[ignore = "gpu"]
fn a_band_edge_stays_on_its_place_at_the_highest_zoom() {
    let _gpu = one_gpu_test();
    let (lon, lat) = (37.3f64, 52.1f64);
    let z = lat.to_radians().sin();
    let mut h = gpu_harness_of(render_state(), 2.0, 1024);
    lines::measured_scene(&mut h, move |d| lines::steep_slope(d[2] - z));
    set_coast_line(&mut h, false);
    let globe = &mut h.state_mut().globe;
    globe.view = GlobeView::centered(lon, lat);
    globe.view.zoom = vale_app::globe::view::ZOOM_MAX;
    let img = canvas_image(&mut h);
    let (view, rect) = (h.state().globe.view, h.state().globe.rect);
    let scale = h.ctx.pixels_per_point();
    let origin = (rect.min * scale).ceil();
    // The land is yellow and the sea is red, so green over red is 1 on land
    // and 0 on the sea. The land is north of the edge.
    let land = |x: u32, y: u32| {
        let p = img.get_pixel(x, y).0;
        f32::from(p[1]) / f32::from(p[0]).max(1.0)
    };
    for x in (8..img.width() - 8).step_by(16) {
        let y = (1..img.height())
            .find(|&y| land(x, y) < 0.5)
            .expect("the canvas shows the edge");
        let (above, below) = (land(x, y - 1), land(x, y));
        let found = y as f32 - 0.5 + (above - 0.5) / (above - below);
        // The row where the globe crosses the latitude, by bisection.
        let at = |y: f32| Pos2::new(origin.x + x as f32 + 0.5, origin.y + y) / scale;
        let (mut north, mut south) = (0.0, img.height() as f32);
        for _ in 0..40 {
            let mid = (north + south) / 2.0;
            if view.unproject(rect, at(mid)).unwrap()[2] > z {
                north = mid;
            } else {
                south = mid;
            }
        }
        let want = (north + south) / 2.0;
        assert!(
            (found - want).abs() < 0.5,
            "column {x}: edge at {found}, not at {want}"
        );
    }
}

#[test]
#[ignore = "gpu"]
fn a_trace_of_the_coast_follows_the_line_that_the_globe_shows() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    show_as(h.state_mut(), RasterDisplay::Bands);
    let id = brush_layer(&h);
    let lines = h.state_mut().doc.add_layer(vale_store::GeometryKind::Line);
    h.state_mut().select(Some(LayerRef::Vector(lines)));
    let coast = h.state().doc.project.raster_layer(id).unwrap().id;
    let types = vale_store::SnapTypes {
        vertices: false,
        edges: false,
        stops: true,
    };
    h.state_mut().set_snap_target(lines, coast, types);
    h.state_mut().globe.tool = Tool::Line;
    load(&mut h);
    let globe = &mut h.state_mut().globe;
    globe.set_face_size(512);
    // The coast winds 6 degrees north and south of the equator. The other
    // stops are 19 degrees or more from it.
    set_heights(&mut globe.map, |d| {
        600.0 * d[2] + 60.0 * (8.0 * d[1].atan2(d[0])).sin()
    });
    globe.view = GlobeView::centered(16.0, 0.0);
    set_smoothing(&mut h, id, true, 4.0);
    load(&mut h);
    assert!(h.state().globe.lining());
    let mut levels = Vec::new();
    for zoom in [1.0, 2.5] {
        h.state_mut().globe.view.zoom = zoom;
        h.run_steps(2);
        let globe = &mut h.state_mut().globe;
        let lod = globe.smoothing_level(id);
        assert!(lod > 0.2 && lod.fract() > 0.0, "{lod}");
        levels.push(lod);
        let level = f64::from(globe.display_map(id).unwrap().bands.level(0.0)) / 65535.0;
        let scale = globe.radius();
        let coast = |lon: f64, pts: f64| {
            let lat = (-0.1 * (8.0 * lon.to_radians()).sin()).asin().to_degrees();
            lonlat_to_dir(lon, lat + (pts / scale).to_degrees())
        };
        // The pen comes in from the north where the coast goes east, goes
        // along the coast 2 points north of it with a wiggle, and goes away.
        let mut samples = Vec::new();
        for i in 0..=20 {
            samples.push(coast(11.25, 20.0 - 0.9 * f64::from(i)));
        }
        for i in 0..=200 {
            let wiggle = (f64::from(i) * 0.3).sin();
            samples.push(coast(11.25 + 0.05 * f64::from(i), 2.0 + wiggle));
        }
        for i in 1..=20 {
            samples.push(coast(21.25 + 0.05 * f64::from(i), 2.0 + 2.0 * f64::from(i)));
        }
        globe.line_down();
        for &d in &samples {
            let pos = globe.view.project(globe.rect, d).unwrap();
            globe.line_sample(pos, Some(d), 1.0);
        }
        globe.line_up();
        let stroke = globe.take_line().unwrap();
        let kinds: String = stroke
            .runs
            .iter()
            .map(|r| match r {
                Run::Free(_) => 'F',
                Run::Traced(_) => 'T',
            })
            .collect();
        assert_eq!(kinds, "FTF", "zoom {zoom}");
        let Run::Traced(trace) = &stroke.runs[1] else {
            panic!("not a trace");
        };
        let line: Vec<V3> = trace.iter().map(|v| v.dir()).collect();
        assert!(line.len() > 2);
        // The field of the globe crosses the stop within 0.01 points of
        // each traced vertex. The two ends of the trace and the middle of
        // each segment are on the simplified line, within 0.15 points.
        let globe = &h.state().globe;
        let up = |d: V3| globe.shown_field(id, d).unwrap() >= level;
        let last = line.len() - 1;
        for (i, w) in line.windows(2).enumerate() {
            let across = normalize(cross(w[0], w[1]));
            let mid = normalize(add(w[0], w[1]));
            let end = |k: usize| if k == 0 || k == last { 0.15 } else { 0.01 };
            for (d, pts) in [(w[0], end(i)), (w[1], end(i + 1)), (mid, 0.15)] {
                let side = |k: f64| normalize(add(d, scale_v(across, k * pts / scale)));
                assert_ne!(up(side(1.0)), up(side(-1.0)), "zoom {zoom}");
            }
        }
    }
    assert!(levels[0] > levels[1] + 1.0);
}

/// The width of the bump of `hill_harness`, in radians.
const HILL_WIDTH: f64 = 0.035;

/// The height of a bump at the place of longitude 0 and latitude 0, from 0
/// to `top`.
fn hill(d: V3, top: f64) -> f64 {
    let t = angle(d, [1.0, 0.0, 0.0]) / HILL_WIDTH;
    top * (-t * t).exp()
}

/// A GPU harness of a greyscale height layer with a bump of 4000 m at the
/// middle of the view, with no smoothing.
fn hill_harness() -> Harness<'static, AppState> {
    let mut h = gpu_harness();
    show_as(h.state_mut(), RasterDisplay::Grey);
    hide_rivers(h.state_mut());
    let globe = &mut h.state_mut().globe;
    globe.set_face_size(FINE_FACE_SIZE);
    globe.preview.graticule = false;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.view.zoom = 4.0;
    set_heights(&mut globe.map, |d| hill(d, 4000.0));
    let id = brush_layer(&h);
    set_smoothing(&mut h, id, false, 2.0);
    h
}

/// Sets the hillshade of a raster layer.
fn set_hillshade(h: &mut Harness<'static, AppState>, id: RasterId, on: bool, opacity: f32) {
    let state = h.state_mut();
    assert!(state.set_raster_hillshade(id, on));
    assert!(state.set_raster_hillshade_opacity(id, opacity));
    h.step();
}

/// The color of `canvas_image` at the middle of the canvas plus `east` and
/// `north` radians of the view. The place at the middle is the top of the
/// bump.
fn rgb_near_middle(
    h: &Harness<'static, AppState>,
    img: &image::RgbaImage,
    east: f64,
    north: f64,
) -> [i32; 3] {
    let globe = &h.state().globe;
    let (rect, scale) = (globe.rect, globe.radius());
    let at = rect.center() + Vec2::new((east * scale) as f32, (-north * scale) as f32);
    let (x, y) = (at.x - rect.min.x.ceil(), at.y - rect.min.y.ceil());
    let [r, g, b, _] = img.get_pixel(x as u32, y as u32).0;
    [r, g, b].map(i32::from)
}

/// The grey of `canvas_image` at the middle of the canvas plus `east` and
/// `north` radians of the view.
fn grey_near_middle(
    h: &Harness<'static, AppState>,
    img: &image::RgbaImage,
    east: f64,
    north: f64,
) -> i32 {
    rgb_near_middle(h, img, east, north)[0]
}

/// The change of the grey from `off` to `on` on the northwest side of the
/// bump, on its southeast side, and on flat ground.
fn hill_changes(
    h: &Harness<'static, AppState>,
    off: &image::RgbaImage,
    on: &image::RgbaImage,
) -> [i32; 3] {
    let side = HILL_WIDTH / 2.0;
    let far = 4.0 * HILL_WIDTH;
    let change =
        |east, north| grey_near_middle(h, on, east, north) - grey_near_middle(h, off, east, north);
    [
        change(-side, side),
        change(side, -side),
        change(far, -far * 0.75),
    ]
}

#[test]
#[ignore = "gpu"]
fn the_hillshade_lights_the_slopes_to_the_northwest_and_keeps_flat_ground() {
    let _gpu = one_gpu_test();
    let mut h = hill_harness();
    let id = brush_layer(&h);
    let off = canvas_image(&mut h);
    set_hillshade(&mut h, id, true, 1.0);
    let on = canvas_image(&mut h);
    let [northwest, southeast, flat] = hill_changes(&h, &off, &on);
    assert!(northwest >= 4, "{northwest}");
    assert!(southeast <= -4, "{southeast}");
    assert!(flat.abs() <= 1, "{flat}");
}

#[test]
#[ignore = "gpu"]
fn a_hillshade_without_highlights_only_darkens() {
    let _gpu = one_gpu_test();
    let mut h = hill_harness();
    let id = brush_layer(&h);
    let off = canvas_image(&mut h);
    set_hillshade(&mut h, id, true, 1.0);
    let lit = canvas_image(&mut h);
    assert!(h.state_mut().set_raster_hillshade_highlights(id, false));
    h.step();
    let on = canvas_image(&mut h);
    let [northwest, southeast, flat] = hill_changes(&h, &off, &on);
    assert_eq!(northwest, 0);
    assert!(southeast <= -4, "{southeast}");
    assert!(flat.abs() <= 1, "{flat}");
    // The slopes away from the light have the same shade as with the
    // highlights.
    assert_eq!(hill_changes(&h, &off, &lit)[1], southeast);
}

/// The changes of `hill_changes` with the hillshade on at opacity 1, after
/// `set` changes the hillshade.
fn hill_changes_with(set: impl FnOnce(&mut AppState, RasterId)) -> [i32; 3] {
    let mut h = hill_harness();
    let id = brush_layer(&h);
    let off = canvas_image(&mut h);
    set_hillshade(&mut h, id, true, 1.0);
    set(h.state_mut(), id);
    h.step();
    let on = canvas_image(&mut h);
    hill_changes(&h, &off, &on)
}

#[test]
#[ignore = "gpu"]
fn a_light_from_the_southeast_lights_the_other_side() {
    let _gpu = one_gpu_test();
    let [northwest, southeast, flat] = hill_changes_with(|state, id| {
        assert!(state.set_raster_hillshade_azimuth(id, 135.0));
    });
    assert!(northwest <= -4, "{northwest}");
    assert!(southeast >= 4, "{southeast}");
    assert!(flat.abs() <= 1, "{flat}");
}

#[test]
#[ignore = "gpu"]
fn a_lower_light_gives_a_stronger_shade() {
    let _gpu = one_gpu_test();
    let high = hill_changes_with(|_, _| {})[1];
    let low = hill_changes_with(|state, id| {
        assert!(state.set_raster_hillshade_altitude(id, 15.0));
    })[1];
    assert!(low.abs() >= high.abs() + 2, "{low} {high}");
}

#[test]
#[ignore = "gpu"]
fn a_larger_relief_gives_a_stronger_shade() {
    let _gpu = one_gpu_test();
    let one = hill_changes_with(|_, _| {})[1];
    let two = hill_changes_with(|state, id| {
        assert!(state.set_raster_hillshade_exaggeration(id, 2.0));
    })[1];
    assert!(two.abs() >= one.abs() + 2, "{two} {one}");
}

#[test]
#[ignore = "gpu"]
fn a_shade_color_tints_the_shadows() {
    let _gpu = one_gpu_test();
    let mut h = hill_harness();
    let id = brush_layer(&h);
    let off = canvas_image(&mut h);
    set_hillshade(&mut h, id, true, 1.0);
    assert!(h.state_mut().set_raster_hillshade_color(id, [0, 0, 255]));
    h.step();
    let on = canvas_image(&mut h);
    let side = HILL_WIDTH / 2.0;
    let far = 4.0 * HILL_WIDTH;
    let [r, _, b] = rgb_near_middle(&h, &on, side, -side);
    assert!(b > r + 4, "southeast {r} {b}");
    let [r, _, b] = rgb_near_middle(&h, &on, -side, side);
    assert!((r - b).abs() <= 1, "northwest {r} {b}");
    let flat = rgb_near_middle(&h, &on, far, -far * 0.75);
    let flat_off = rgb_near_middle(&h, &off, far, -far * 0.75);
    for (a, b) in flat.iter().zip(flat_off) {
        assert!((a - b).abs() <= 1, "flat {flat:?} {flat_off:?}");
    }
}

#[test]
#[ignore = "gpu"]
fn a_hillshade_with_no_opacity_is_the_same_as_none() {
    let _gpu = one_gpu_test();
    let mut h = hill_harness();
    let id = brush_layer(&h);
    let off = canvas_image(&mut h);
    set_hillshade(&mut h, id, true, 0.0);
    assert!(
        canvas_image(&mut h) == off,
        "the hillshade changed the image"
    );
    set_hillshade(&mut h, id, true, 0.5);
    assert!(canvas_image(&mut h) != off, "the hillshade did not show");
}

#[test]
#[ignore = "gpu"]
fn the_hillshade_shows_in_the_flat_view() {
    let _gpu = one_gpu_test();
    let mut h = hill_harness();
    let id = brush_layer(&h);
    let globe = &mut h.state_mut().globe;
    globe.world_view = vale_app::globe::WorldView::Flat;
    globe.flat.zoom = 4.0;
    let off = canvas_image(&mut h);
    set_hillshade(&mut h, id, true, 1.0);
    let on = canvas_image(&mut h);
    let [northwest, southeast, flat] = hill_changes(&h, &off, &on);
    assert!(northwest >= 4, "{northwest}");
    assert!(southeast <= -4, "{southeast}");
    assert!(flat.abs() <= 1, "{flat}");
}

#[test]
#[ignore = "gpu"]
fn a_layer_that_is_not_a_height_layer_has_no_hillshade() {
    let _gpu = one_gpu_test();
    let mut state = state();
    // A range as large as the world, so a hillshade of the bump would be
    // strong.
    let spec = RasterSpec {
        name: "Rain".to_string(),
        unit: "mm".to_string(),
        min: 0.0,
        max: 1.0e6,
        face_size: FINE_FACE_SIZE,
    };
    let id = state.add_raster(spec).unwrap();
    state.set_raster_display(id, RasterDisplay::Grey);
    state.set_raster_smoothing(id, false);
    set_heights(state.globe.raster_map_mut(id).unwrap(), |d| hill(d, 4000.0));
    let globe = &mut state.globe;
    globe.preview.graticule = false;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.view.zoom = 4.0;
    let mut h = headless::ui_harness_on(state, (640.0, 480.0), 1.0, render_state());
    h.set_render_every_step(true);
    h.run_steps(3);
    let off = canvas_image(&mut h);
    set_hillshade(&mut h, id, true, 1.0);
    assert!(canvas_image(&mut h) == off, "the layer has a hillshade");
}

/// A document with a forest polygon that a scatter of trees fills, over a
/// light green fill, and a point layer of castles.
fn symbol_world() -> (Document, vale_store::LayerId, vale_store::LayerId) {
    use vale_style::expr::Property;
    use vale_style::{PointSymbolizer, Rule, ScatterSymbolizer, Style, Symbolizer};
    let mut doc = Document::empty();
    common::add_symbols(&mut doc, &["tree", "castle"]);
    let forest = r#"{"type":"Polygon","coordinates":[[[-8,-8],[8,-8],[8,8],[-8,8],[-8,-8]]]}"#;
    let forest = doc.add_imported(geojson::read_str("forest", forest).unwrap())[0];
    let mut scatter = ScatterSymbolizer::new("tree", 8.0, 10.0);
    scatter.rotation_jitter = 10.0;
    scatter.size_jitter = 0.2;
    scatter.tint = Some(Property::constant(Color::rgb(30, 100, 40)));
    let fill = Symbolizer::Fill {
        color: Property::constant(Color::rgb(200, 230, 180)),
        apply_mask: true,
    };
    doc.entry_mut(forest).unwrap().style.style = Style {
        mask: None,
        rules: vec![Rule::new(
            "Forest",
            vec![fill, Symbolizer::Scatter(scatter)],
        )],
    };
    let castles = r#"{"type":"MultiPoint","coordinates":[[14,0],[-14,0]]}"#;
    let castles = doc.add_imported(geojson::read_str("castles", castles).unwrap())[0];
    doc.entry_mut(castles).unwrap().style.style = Style {
        mask: None,
        rules: vec![Rule::new(
            "Castles",
            vec![Symbolizer::Symbol(PointSymbolizer {
                symbol: "castle".to_string(),
                size: Property::constant(40.0),
                rotation: Property::constant(0.0),
                tint: Some(Property::constant(Color::rgb(255, 0, 0))),
            })],
        )],
    };
    (doc, forest, castles)
}

#[test]
#[ignore = "gpu"]
fn the_globe_draws_point_symbols_and_scatter_fills() {
    let _gpu = one_gpu_test();
    let (doc, _, _) = symbol_world();
    let mut state = AppState::new(doc).unwrap();
    state.headless = true;
    state.globe.view = GlobeView::centered(0.0, 0.0);
    state.globe.view.zoom = 3.0;
    let (img, state) = headless::ui_png(state, (1280.0, 800.0), 1.0).unwrap();
    img.save("../../target/app/test-globe-symbols.png").unwrap();
    let (rect, view) = (state.globe.rect, state.globe.view);
    let pixel = |p: Pos2| {
        let [r, g, b, _] = img.get_pixel(p.x as u32, p.y as u32).0;
        [r, g, b]
    };
    let count = |center: Pos2, half: f32, test: &dyn Fn([u8; 3]) -> bool| {
        let mut n = 0;
        for dx in -half as i32..=half as i32 {
            for dy in -half as i32..=half as i32 {
                n += usize::from(test(pixel(center + Vec2::new(dx as f32, dy as f32))));
            }
        }
        n
    };
    let red = |c: [u8; 3]| c == [255, 0, 0];
    let castle = view.project(rect, lonlat_to_dir(14.0, 0.0)).unwrap();
    let castle_red = count(castle, 20.0, &red);
    // The castle covers about half of its box, and its door is a hole.
    assert!(castle_red > 500 && castle_red < 1300, "{castle_red}");
    assert!(!red(pixel(castle + Vec2::new(0.0, 16.0))));
    // The trees are on the fill of the forest.
    let middle = view.project(rect, lonlat_to_dir(0.0, 0.0)).unwrap();
    let trees = count(middle, 40.0, &|c| c == [30, 100, 40]);
    let ground = count(middle, 40.0, &|c| c == [200, 230, 180]);
    assert!(trees > 150 && ground > 3000, "{trees} {ground}");
}

#[test]
fn a_scatter_stays_on_the_ground_when_the_globe_turns() {
    use vale_app::globe::symbol::{GlobeScatter, Instance, view_places};
    use vale_app::globe::view::Camera;
    use vale_app::scatter::{ScatterCache, ScatterFill};
    let (doc, forest, _) = symbol_world();
    let layer = doc.layer(forest).unwrap();
    let feature = &layer.features[0];
    let paint = vale_style::Paint::Scatter {
        symbol: "tree".into(),
        size: 8.0,
        spacing: 10.0,
        size_jitter: 0.2,
        rotation_jitter: 10.0,
        tint: None,
    };
    let fill = ScatterFill::of(&paint).unwrap();
    let rect = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0));
    let radius_m = doc.project.world.radius_km * 1000.0;
    let mut cache = ScatterCache::default();
    let mut draw = |view: &GlobeView| -> Vec<Instance> {
        let places = view_places(view, rect);
        let mut on_globe = GlobeScatter {
            cache: &mut cache,
            view,
            rect,
            radius_m,
            places: &places,
            count: 0,
            size: 1.0,
        };
        on_globe.instances(forest, 0, feature, &fill)
    };
    let mut first = GlobeView::centered(0.0, 0.0);
    first.zoom = 3.0;
    // A pan and a turn.
    let mut second = first;
    second.gesture(
        rect,
        rect.center(),
        rect.center() + Vec2::new(90.0, 40.0),
        1.0,
        0.5,
    );
    // A pan that puts half of the forest off the screen.
    let mut third = first;
    third.gesture(rect, rect.center(), Pos2::new(1280.0, 400.0), 1.0, 0.0);
    let a = draw(&first);
    let b = draw(&second);
    let c = draw(&third);
    assert!(a.len() > 100, "{}", a.len());
    assert_eq!(a.len(), b.len());
    assert!(
        c.len() > a.len() / 4 && c.len() < a.len() * 3 / 4,
        "{}",
        c.len()
    );
    let find = |i: &Instance| a.iter().find(|j| j.lonlat == i.lonlat).copied();
    for (view, instances) in [(&second, &b), (&third, &c)] {
        for i in instances {
            let same = find(i).expect("each symbol is on the same place");
            assert_eq!((same.size, same.rotation), (i.size, i.rotation));
            let at = view.project(rect, lonlat_to_dir(i.lonlat[0], i.lonlat[1]));
            assert!((at.unwrap() - i.pos).length() < 1e-3);
        }
    }
}

/// A harness with the crater of `set_crater` in the middle of the view, at
/// `zoom`. The land has one color, and the hillshade is off.
fn crater_harness(face_size: usize, crater: V3, zoom: f64) -> Harness<'static, AppState> {
    let mut state = state();
    state.globe.set_face_size(face_size);
    let id = add_height(&mut state);
    show_as(&mut state, RasterDisplay::Bands);
    let globe = &mut state.globe;
    two_bands(globe.bands_mut(id).unwrap(), [40, 40, 40], [150, 140, 120]);
    globe.preview.graticule = false;
    globe.preview.panel = true;
    let (lon, lat) = vale_terrain::math::dir_to_lonlat(crater);
    globe.view = GlobeView::centered(lon, lat);
    globe.view.zoom = zoom;
    set_crater(&mut globe.map, crater, 800.0);
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (640.0, 480.0), 1.0, setup);
    h.set_render_every_step(true);
    load(&mut h);
    settle_rivers(&mut h);
    h
}

/// A pixel of the canvas on the globe.
struct LakePixel {
    dir: V3,
    /// The level of the heightmap there.
    level: f64,
    /// The lake level there, or 0 for no lake.
    lake: f64,
    rgb: [u8; 3],
}

impl LakePixel {
    fn blue(&self) -> bool {
        let [r, g, b] = self.rgb.map(i32::from);
        b > r + 60 && b > g + 30
    }
}

/// The level of the heightmap at a direction, as a blend of the 4 texels
/// around it.
fn blended_level(map: &vale_terrain::Heightmap, d: V3) -> f64 {
    let (face, a, b) = vale_terrain::face_of(d);
    let n = map.face_size() as f64;
    let texel = |a: f64| (vale_terrain::warp(a) + 1.0) * 0.5 * n - 0.5;
    let (u, v) = (texel(a), texel(b));
    let (x, y) = (u.floor(), v.floor());
    let (tx, ty) = (u - x, v - y);
    let at = |dx: f64, dy: f64| f64::from(map.get(face, (x + dx) as i64, (y + dy) as i64));
    let top = at(0.0, 0.0) * (1.0 - tx) + at(1.0, 0.0) * tx;
    let bottom = at(0.0, 1.0) * (1.0 - tx) + at(1.0, 1.0) * tx;
    top * (1.0 - ty) + bottom * ty
}

/// The pixels of the canvas that show the globe.
fn lake_pixels(h: &Harness<'static, AppState>, img: &image::RgbaImage) -> Vec<LakePixel> {
    let globe = &h.state().globe;
    let channels = globe.channels().unwrap();
    let min = globe.rect.min.ceil();
    let pixel = |(x, y, p): (u32, u32, &image::Rgba<u8>)| {
        let pos = min + Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
        let dir = globe.unproject(pos)?;
        Some(LakePixel {
            dir,
            level: blended_level(&globe.map, dir),
            lake: channels.lake_level(dir),
            rgb: [p[0], p[1], p[2]],
        })
    };
    img.enumerate_pixels().filter_map(pixel).collect()
}

/// The change of the level for a change of the height of `meters` near the
/// lake.
fn levels_of(meters: f64) -> f64 {
    f64::from(Elevation::default().level(700.0 + meters))
        - f64::from(Elevation::default().level(700.0))
}

#[test]
#[ignore = "gpu"]
fn lakes_show_on_the_globe_and_the_rivers_switch_hides_them() {
    let _gpu = one_gpu_test();
    let crater = lonlat_to_dir(10.0, 20.0);
    let mut h = crater_harness(BRUSH_FACE_SIZE, crater, 3.0);
    assert!(h.state().globe.channels().unwrap().has_lakes());
    let img = canvas_image(&mut h);
    save(&img, "lakes-on");
    let pixels = lake_pixels(&h, &img);
    let margin = levels_of(30.0);
    let wet: Vec<&LakePixel> = pixels
        .iter()
        .filter(|p| p.level < p.lake - margin)
        .collect();
    let blue = wet.iter().filter(|p| p.blue()).count();
    assert!(
        wet.len() > 200 && blue == wet.len(),
        "{blue} of {}",
        wet.len()
    );
    // The ground above the water is dry, away from the rivers.
    let channels = h.state().globe.channels().unwrap();
    let dry = pixels
        .iter()
        .filter(|p| p.lake > 0.0 && p.level > p.lake + margin && channels.at(p.dir).0 > 3.0);
    let dry: Vec<&LakePixel> = dry.collect();
    assert!(
        dry.len() > 50 && dry.iter().all(|p| !p.blue()),
        "{}",
        dry.len()
    );

    h.get_by_label("Rivers").click();
    h.run_steps(2);
    assert!(!h.state().panel_raster().unwrap().rivers);
    let off = canvas_image(&mut h);
    save(&off, "lakes-off");
    assert_eq!(river_pixels(&h, &off), 0);
}

#[test]
#[ignore = "gpu"]
fn a_river_line_stops_at_a_lake_and_starts_at_the_outlet() {
    let _gpu = one_gpu_test();
    let crater = lonlat_to_dir(10.0, 20.0);
    let mut h = crater_harness(BRUSH_FACE_SIZE, crater, 3.0);
    let img = canvas_image(&mut h);
    let pixels = lake_pixels(&h, &img);
    let channels = h.state().globe.channels().unwrap();
    let margin = levels_of(30.0);
    let wet: Vec<&LakePixel> = pixels
        .iter()
        .filter(|p| p.level < p.lake - margin)
        .collect();
    // The channel map has rivers in the lake, and the lake shows no line.
    let under = wet.iter().filter(|p| {
        let (distance, flow) = channels.at(p.dir);
        flow > 0 && distance < 0.5
    });
    assert!(under.count() > 10);
    let first = wet[0].rgb;
    for p in &wet {
        let near = (0..3).all(|i| first[i].abs_diff(p.rgb[i]) <= 3);
        assert!(
            near,
            "{:?} and {:?} at {} below {}",
            first, p.rgb, p.level, p.lake
        );
    }
    // A river leaves the lake at the low side of the rim.
    let (lon, lat) = vale_terrain::math::dir_to_lonlat(crater);
    let top = lonlat_to_dir(lon, lat - 17.2);
    let below = pixels.iter().filter(|p| {
        let near = angle(p.dir, crater) < 2.5 * CRATER_RADIUS;
        let downhill = angle(p.dir, top) > angle(crater, top) + CRATER_RADIUS;
        near && downhill && p.lake == 0.0 && p.blue()
    });
    let below = below.count();
    assert!(below > 20, "{below}");
}

/// Each pixel of the crater below the rim is water, and each pixel above it
/// is dry, away from the rivers. The rim is the lake level at the middle of the crater.
fn assert_shore(h: &mut Harness<'static, AppState>, crater: V3, name: &str) {
    let img = canvas_image(h);
    save(&img, name);
    let globe = &h.state().globe;
    let channels = globe.channels().unwrap();
    let rim = channels.lake_level(crater);
    assert!(rim > 0.0);
    let pixels = lake_pixels(h, &img);
    let margin = levels_of(30.0);
    let near_river = |d: V3| {
        // The distance byte of the window, in channel texels of the window.
        let window = globe.window().and_then(|w| {
            let (u, v) = w.window().channel_of_dir(d)?;
            let inside = |a: f64| a >= 0.0 && a < w.size() as f64;
            (inside(u) && inside(v)).then(|| w.texel(u as usize, v as usize))
        });
        let fine = window.is_some_and(|[distance, flow]| flow > 0 && distance < 6 * 32);
        channels.at(d).0 < 3.0 || fine
    };
    let (mut wet, mut dry) = (0, 0);
    for p in pixels
        .iter()
        .filter(|p| angle(p.dir, crater) < CRATER_RADIUS)
    {
        if p.level < rim - margin {
            wet += 1;
            let (level, rgb) = (p.level, p.rgb);
            assert!(
                p.blue(),
                "a dry pixel below the rim {rim} at {level} {rgb:?}"
            );
        } else if p.level > rim + margin && !near_river(p.dir) {
            dry += 1;
            let (level, rgb) = (p.level, p.rgb);
            assert!(
                !p.blue(),
                "a wet pixel above the rim {rim} at {level} {rgb:?}"
            );
        }
    }
    assert!(wet > 5000 && dry > 1000, "{wet} and {dry}");
}

#[test]
#[ignore = "gpu"]
fn the_shore_of_a_lake_has_no_steps_of_the_coarse_cells() {
    let _gpu = one_gpu_test();
    // A cell of the coarse copy is 4 texels wide.
    let crater = lonlat_to_dir(10.0, 20.0);
    let mut h = crater_harness(2048, crater, 10.0);
    assert_shore(&mut h, crater, "lake-shore");
}

#[test]
#[ignore = "gpu"]
fn a_lake_across_a_face_edge_has_no_seam() {
    let _gpu = one_gpu_test();
    let crater = lonlat_to_dir(45.0, 0.0);
    let mut h = crater_harness(2048, crater, 10.0);
    assert_shore(&mut h, crater, "lake-edge");
    // The lake has water on both faces.
    let img = canvas_image(&mut h);
    let pixels = lake_pixels(&h, &img);
    let faces: std::collections::BTreeSet<usize> = pixels
        .iter()
        .filter(|p| p.blue() && angle(p.dir, crater) < 0.5 * CRATER_RADIUS)
        .map(|p| vale_terrain::face_of(p.dir).0)
        .collect();
    assert_eq!(faces.len(), 2, "{faces:?}");
}

#[test]
#[ignore = "gpu"]
fn the_lakes_follow_each_stroke_and_each_undo() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    let crater = lonlat_to_dir(0.0, 0.0);
    let globe = &mut h.state_mut().globe;
    globe.set_rivers_sync(false);
    // The view is on the top of the island, and the island has no pit.
    globe.view = GlobeView::centered(0.0, -17.2);
    set_crater(&mut globe.map, crater, 0.0);
    globe.tool = Tool::Brush;
    globe.brush.mode = Mode::Lower;
    globe.brush.strength_m = 1000.0;
    globe.brush.size_points = 30.0;
    h.step();
    settle_rivers(&mut h);
    let lakes = |h: &Harness<'static, AppState>| h.state().globe.channels().unwrap().has_lakes();
    assert!(!lakes(&h));

    // The stroke digs a pit. Painting does not wait for its lake.
    mouse_stroke(&mut h);
    settle(&mut h);
    assert!(h.state().globe.can_undo());
    assert!(h.state().globe.rivers_pending());
    assert!(!lakes(&h));
    settle_rivers(&mut h);
    assert!(lakes(&h));

    assert!(h.state_mut().globe.undo());
    settle_rivers(&mut h);
    assert!(!lakes(&h));
    assert!(h.state_mut().globe.redo());
    settle_rivers(&mut h);
    assert!(lakes(&h));
}

#[test]
#[ignore = "gpu"]
fn the_smallest_lake_slider_hides_a_smaller_lake() {
    let _gpu = one_gpu_test();
    let crater = lonlat_to_dir(10.0, 20.0);
    let mut h = crater_harness(BRUSH_FACE_SIZE, crater, 3.0);
    assert!(h.query_all_by_label("Smallest lake").next().is_some());
    assert!(h.state().globe.channels().unwrap().has_lakes());
    // The crater covers about 800,000 km² on a world of the size of the
    // Earth.
    h.state_mut().globe.preview.lake_km2 = 1_000_000.0;
    settle_rivers(&mut h);
    assert!(!h.state().globe.channels().unwrap().has_lakes());
    let img = canvas_image(&mut h);
    let wet = lake_pixels(&h, &img)
        .iter()
        .filter(|p| p.lake > 0.0)
        .count();
    assert_eq!(wet, 0);
    h.state_mut().globe.preview.lake_km2 = 2000.0;
    settle_rivers(&mut h);
    assert!(h.state().globe.channels().unwrap().has_lakes());
}

#[test]
fn the_globe_draws_a_masked_polygon_only_inside_the_mask() {
    let (doc, id) = masked_square();
    let view = GlobeView::centered(20.0, 20.0);
    let rect = egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 800.0));
    let mut pipeline = vale_app::pipeline::Pipeline::new();
    let (fills, strokes) = painted(|painter| {
        vale_app::ui::globe::vector_layer(painter, None, rect, &doc, &view, id, &mut pipeline);
    });
    assert!(!fills.is_empty() && !strokes.is_empty());
    assert_masked(&fills, &strokes, |p| view.unproject(rect, p));
}

/// The longitudes of the fill and of the stroke of `masked_square` on the
/// globe, with the mask on the fill and the stroke or not.
fn masked_square_lons(fill: bool, stroke: bool) -> ((f64, f64), (f64, f64)) {
    let (mut doc, id) = masked_square();
    masked::set_applies_mask(&mut doc, id, fill, stroke);
    let view = GlobeView::centered(20.0, 20.0);
    let rect = egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 800.0));
    let mut pipeline = vale_app::pipeline::Pipeline::new();
    let (fills, strokes) = painted(|painter| {
        vale_app::ui::globe::vector_layer(painter, None, rect, &doc, &view, id, &mut pipeline);
    });
    let strokes: Vec<Pos2> = strokes.into_iter().flatten().collect();
    let unproject = |p| view.unproject(rect, p);
    (
        masked::lon_range(&fills, unproject),
        masked::lon_range(&strokes, unproject),
    )
}

#[test]
fn the_globe_draws_a_stroke_that_does_not_apply_the_mask_outside_it() {
    let ((_, fill_east), (stroke_west, stroke_east)) = masked_square_lons(true, false);
    assert!((fill_east - 20.0).abs() < 0.3, "fill {fill_east}");
    assert!(
        stroke_west.abs() < 0.3 && (stroke_east - 40.0).abs() < 0.3,
        "stroke {stroke_west} {stroke_east}"
    );
}

#[test]
fn the_globe_draws_a_fill_that_does_not_apply_the_mask_outside_it() {
    let ((fill_west, fill_east), (_, stroke_east)) = masked_square_lons(false, true);
    assert!(
        fill_west.abs() < 0.3 && (fill_east - 40.0).abs() < 0.3,
        "fill {fill_west} {fill_east}"
    );
    assert!((stroke_east - 20.0).abs() < 0.3, "stroke {stroke_east}");
}

/// The colors of the sea band and of the land band of a masked crater.
const MASK_SEA: [u8; 3] = [40, 40, 40];
const MASK_LAND: [u8; 3] = [150, 140, 120];

/// The crater of `crater_harness` at zoom 2, with the hidden polygon layer
/// of `raster_masked` over it.
fn masked_crater() -> (Harness<'static, AppState>, RasterId, masked::RasterMasked) {
    let crater = lonlat_to_dir(10.0, 20.0);
    let mut h = crater_harness(BRUSH_FACE_SIZE, crater, 2.0);
    let id = brush_layer(&h);
    let found = masked::raster_masked(h.state_mut(), id);
    h.run_steps(2);
    (h, id, found)
}

/// The canvas image with the polygon layer hidden, and then with it shown.
fn mask_images(
    h: &mut Harness<'static, AppState>,
    layer: vale_store::LayerId,
) -> (image::RgbaImage, image::RgbaImage) {
    masked::show(h.state_mut(), layer, false);
    let plain = canvas_image(h);
    masked::show(h.state_mut(), layer, true);
    let masked = canvas_image(h);
    (plain, masked)
}

#[test]
#[ignore = "gpu"]
fn a_raster_mask_cuts_a_fill_to_the_land_and_the_lakes_that_the_globe_draws() {
    let _gpu = one_gpu_test();
    let (mut h, id, found) = masked_crater();
    // A line at a stop that no height crosses makes the globe draw the band
    // edges from the cut heights.
    let bands = h.state_mut().globe.bands_mut(id).unwrap();
    lines::set_stops(
        bands,
        true,
        &[0.0, 5000.0],
        &[MASK_SEA, MASK_LAND, MASK_LAND],
    );
    let top = bands
        .stops()
        .iter()
        .position(|s| s.value == 5000.0)
        .unwrap();
    let line = StopLine {
        on: true,
        weight: LINE_WEIGHT,
        color: [0; 3],
        ..StopLine::default()
    };
    assert!(bands.set_line(top, line));
    let (plain, masked) = mask_images(&mut h, found.layer);
    masked::save_images("mask-globe", &plain, &masked);
    let globe = &h.state().globe;
    let agreement = masked::agreement(&plain, &masked, masked::inside_polygon(globe));
    assert!(
        agreement.compared > 50_000 && agreement.land > 10_000 && agreement.wrong == 0,
        "{agreement:?}"
    );
    let (wet, red) = masked::lake_red(globe, &plain, &masked);
    assert!(wet > 100 && red == 0, "{red} of {wet}");
}

/// The canvas with no line, and with the line of `masked_line` with a mask
/// of the land, with the strokes of `strokes` in its first rule.
fn land_masked_line_images(strokes: Vec<vale_style::Symbolizer>) -> [image::RgbaImage; 2] {
    let (mut h, id, found) = masked_crater();
    h.state_mut().set_raster_rivers(id, false);
    masked::show(h.state_mut(), found.layer, false);
    let line = masked::masked_line(h.state_mut(), id, Stroke::solid(Color::rgb(0, 0, 0), 1.0));
    masked::set_land_mask(h.state_mut(), &line);
    let ground = canvas_image(&mut h);
    let rule = &mut h
        .state_mut()
        .doc
        .entry_mut(line.layer)
        .unwrap()
        .style
        .style
        .rules[0];
    rule.symbolizers = strokes;
    masked::show(h.state_mut(), line.layer, true);
    let drawn = canvas_image(&mut h);
    [ground, drawn]
}

/// A solid stroke of `color` and `width` that applies the mask or not.
fn mask_stroke(color: Color, width: f64, apply_mask: bool) -> vale_style::Symbolizer {
    let mut s = vale_style::StrokeSymbolizer::constant(Stroke::solid(color, width));
    s.apply_mask = apply_mask;
    vale_style::Symbolizer::Stroke(s)
}

#[test]
#[ignore = "gpu"]
fn a_stroke_that_does_not_apply_a_raster_mask_reaches_the_sea_on_the_globe() {
    let _gpu = one_gpu_test();
    let red = Color::rgb(200, 10, 10);
    let [ground, cut] = land_masked_line_images(vec![mask_stroke(red, 6.0, true)]);
    let [_, whole] = land_masked_line_images(vec![mask_stroke(red, 6.0, false)]);
    masked::save_images("mask-globe-stroke-whole", &cut, &whole);
    let on = |image, kind| masked::count_on(&ground, image, kind, masked::red);
    let (cut_land, cut_sea) = (
        on(&cut, masked::Ground::Land),
        on(&cut, masked::Ground::Sea),
    );
    let (whole_land, whole_sea) = (
        on(&whole, masked::Ground::Land),
        on(&whole, masked::Ground::Sea),
    );
    assert!(cut_land > 300 && cut_sea == 0, "{cut_land} {cut_sea}");
    assert!(
        whole_land > 300 && whole_sea > 300,
        "{whole_land} {whole_sea}"
    );
}

#[test]
#[ignore = "gpu"]
fn the_cut_of_a_raster_mask_draws_at_its_place_in_the_draw_order_on_the_globe() {
    let _gpu = one_gpu_test();
    // A narrow red stroke that the mask does not cut, under a wide green
    // stroke that it cuts to the land.
    let strokes = vec![
        mask_stroke(Color::rgb(200, 10, 10), 4.0, false),
        mask_stroke(Color::rgb(10, 200, 10), 10.0, true),
    ];
    let [ground, drawn] = land_masked_line_images(strokes);
    masked::save_images("mask-globe-order", &ground, &drawn);
    let on =
        |kind, color: fn(&image::Rgba<u8>) -> bool| masked::count_on(&ground, &drawn, kind, color);
    let (red_land, red_sea) = (
        on(masked::Ground::Land, masked::red),
        on(masked::Ground::Sea, masked::red),
    );
    let green_land = on(masked::Ground::Land, masked::green);
    assert!(
        red_land == 0 && red_sea > 300 && green_land > 300,
        "{red_land} {red_sea} {green_land}"
    );
}

#[test]
#[ignore = "gpu"]
fn a_raster_mask_offset_moves_the_edge_of_the_fill_on_the_globe() {
    let _gpu = one_gpu_test();
    let (mut h, id, found) = masked_crater();
    h.state_mut().set_raster_rivers(id, false);
    for offset in [0.0, 4.0, -4.0] {
        masked::set_offset(h.state_mut(), found.layer, offset);
        let (plain, masked) = mask_images(&mut h, found.layer);
        masked::save_images(&format!("mask-globe-offset{offset}"), &plain, &masked);
        let inside = masked::inside_polygon(&h.state().globe);
        let agreement = masked::offset_agreement(&plain, &masked, inside, offset);
        assert!(
            agreement.compared > 50_000 && agreement.land > 10_000 && agreement.wrong == 0,
            "{offset}: {agreement:?}"
        );
    }
}

#[test]
#[ignore = "gpu"]
fn a_raster_mask_follows_the_smoothed_coast_on_the_globe() {
    let _gpu = one_gpu_test();
    let (mut h, id, found) = masked_crater();
    h.state_mut().set_raster_rivers(id, false);
    masked::ripple(&mut h.state_mut().globe.map);
    let sharp = canvas_image(&mut h);
    set_smoothing(&mut h, id, true, 24.0);
    assert!(h.state().globe.smoothing_level(id) >= 1.0);
    let (plain, masked) = mask_images(&mut h, found.layer);
    masked::save_images("mask-globe-smooth", &plain, &masked);
    let inside = masked::inside_polygon(&h.state().globe);
    let agreement = masked::agreement(&plain, &masked, &inside);
    assert!(
        agreement.compared > 50_000 && agreement.land > 10_000 && agreement.wrong == 0,
        "{agreement:?}"
    );
    // The smoothing moves the coast.
    let moved = masked::agreement(&sharp, &masked, &inside);
    assert!(moved.wrong > 200, "{moved:?}");
}

#[test]
#[ignore = "gpu"]
fn a_hidden_raster_layer_masks_a_fill_on_the_globe() {
    let _gpu = one_gpu_test();
    let (mut h, id, found) = masked_crater();
    h.state_mut().set_raster_rivers(id, false);
    masked::show(h.state_mut(), found.layer, false);
    let plain = canvas_image(&mut h);
    masked::show(h.state_mut(), found.raster, false);
    masked::show(h.state_mut(), found.layer, true);
    let masked = canvas_image(&mut h);
    masked::save_images("mask-globe-hidden", &plain, &masked);
    let inside = masked::inside_polygon(&h.state().globe);
    let agreement = masked::agreement(&plain, &masked, inside);
    assert!(
        agreement.compared > 50_000 && agreement.land > 10_000 && agreement.wrong == 0,
        "{agreement:?}"
    );
}

/// The canvas with no line, with the line of `masked_line` and no mask, and
/// with the line and a mask of each value.
fn line_images(stroke: Stroke) -> [image::RgbaImage; 3] {
    let (mut h, id, found) = masked_crater();
    // The line crosses itself over the crater, where the rivers would make a
    // lake that the mask leaves out.
    h.state_mut().set_raster_rivers(id, false);
    masked::show(h.state_mut(), found.layer, false);
    let line = masked::masked_line(h.state_mut(), id, stroke);
    let ground = canvas_image(&mut h);
    masked::show(h.state_mut(), line.layer, true);
    let plain = canvas_image(&mut h);
    masked::set_full_mask(h.state_mut(), &line, true);
    let masked = canvas_image(&mut h);
    [ground, plain, masked]
}

#[test]
#[ignore = "gpu"]
fn a_translucent_stroke_of_a_masked_layer_is_one_group() {
    let _gpu = one_gpu_test();
    let stroke = Stroke::solid(Color::rgba(200, 10, 10, 110), 6.0);
    let [ground, plain, masked] = line_images(stroke);
    masked::save_images("mask-translucent", &plain, &masked);
    // Where the line crosses itself, a group shows no darker than along the
    // line, as without the mask.
    let (wrong, drawn) = masked::differences(&ground, &plain, &masked, 8);
    assert!(drawn > 1000 && wrong * 1000 < drawn, "{wrong} of {drawn}");
}

#[test]
#[ignore = "gpu"]
fn a_tapered_stroke_of_a_masked_layer_has_round_pieces() {
    let _gpu = one_gpu_test();
    let stroke = Stroke {
        color: Color::rgb(200, 10, 10),
        width: 8.0,
        kind: StrokeKind::Taper { start: 0.2 },
    };
    let [ground, plain, masked] = line_images(stroke);
    masked::save_images("mask-taper", &plain, &masked);
    let (wrong, drawn) = masked::differences(&ground, &plain, &masked, 40);
    assert!(drawn > 1000 && wrong * 100 < drawn, "{wrong} of {drawn}");
}

/// The canvas image of the globe at zoom 2 over 0 degrees east and north,
/// with the layers of `masked::marker_masked`, a markers mask of `gap`
/// points, and a stroke that applies the mask or not. Returns the image and
/// the town in it.
fn marker_globe(gap: f32, apply: bool) -> (image::RgbaImage, Pos2) {
    let mut state = state();
    state.globe.set_face_size(BRUSH_FACE_SIZE);
    add_height(&mut state);
    state.doc.frame.labels = false;
    let (line, _) = masked::add_marker_masked(&mut state.doc);
    let style = &mut state.doc.entry_mut(line).unwrap().style.style;
    style.mask = Some(match style.mask {
        Some(vale_style::Mask::Markers { layer, .. }) => vale_style::Mask::Markers { layer, gap },
        _ => unreachable!("the line has a markers mask"),
    });
    masked::set_applies_mask(&mut state.doc, line, false, apply);
    state.globe.preview.graticule = false;
    state.globe.view = GlobeView::centered(0.0, 0.0);
    state.globe.view.zoom = 2.0;
    state.sync_globe();
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (640.0, 480.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(3);
    let image = canvas_image(&mut h);
    let globe = &h.state().globe;
    let town = globe
        .view
        .project(globe.rect, lonlat_to_dir(0.0, 0.0))
        .unwrap();
    let min = globe.rect.min;
    (image, town - egui::vec2(min.x.ceil(), min.y.ceil()))
}

#[test]
fn a_markers_mask_of_a_hidden_point_layer_cuts_no_hole() {
    use vale_app::ui::globe::{marker_holes, marker_masks};
    let (mut doc, line, point) = masked::marker_masked();
    let pipeline = vale_app::pipeline::Pipeline::new();
    let project = |d: V3| Some(Pos2::new(d[0] as f32, d[1] as f32));
    assert_eq!(marker_masks(&doc), vec![line]);
    assert!(!marker_holes(&doc, line, 1e6, &pipeline, project).is_empty());
    doc.set_visible(point, false);
    assert!(marker_masks(&doc).is_empty());
    assert!(marker_holes(&doc, line, 1e6, &pipeline, project).is_empty());
}

#[test]
fn a_markers_mask_cuts_no_hole_for_a_rule_outside_its_scale_range() {
    use vale_app::ui::globe::marker_holes;
    let (mut doc, line, point) = masked::marker_masked();
    let pipeline = vale_app::pipeline::Pipeline::new();
    let project = |d: V3| Some(Pos2::new(d[0] as f32, d[1] as f32));
    doc.entry_mut(point).unwrap().style.style.rules[0].max_scale = Some(1e5);
    assert!(marker_holes(&doc, line, 1e6, &pipeline, project).is_empty());
    assert!(!marker_holes(&doc, line, 1e4, &pipeline, project).is_empty());
}

#[test]
#[ignore = "gpu"]
fn a_markers_mask_stops_a_line_short_of_each_marker_on_the_globe() {
    let _gpu = one_gpu_test();
    let (image, town) = marker_globe(6.0, true);
    masked::save_images("mask-markers-globe", &image, &image);
    // The hole reaches the radius, the stroke, and the gap: 11 points.
    let start = masked::line_start(&image, town, 100);
    assert!(start.is_some_and(|s| (10..=13).contains(&s)), "{start:?}");
}

#[test]
#[ignore = "gpu"]
fn a_line_that_does_not_apply_a_markers_mask_crosses_the_marker_on_the_globe() {
    let _gpu = one_gpu_test();
    let (image, town) = marker_globe(6.0, false);
    // The line shows next to the stroke of the marker, at 5 points.
    let start = masked::line_start(&image, town, 100);
    assert!(start.is_some_and(|s| s <= 7), "{start:?}");
}

#[test]
#[ignore = "gpu"]
fn manual_pictures_of_a_river_that_the_polygon_brush_cuts() {
    use vale_app::globe::combine::StrokeArea;
    use vale_app::globe::sweep;
    use vale_store::{Feature, Geometry, GeometryKind};
    let _gpu = one_gpu_test();
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    let mut view = GlobeView::centered(0.0, 0.0);
    view.zoom = 6.0;
    state.globe.view = view;
    let land = state.doc.add_layer(GeometryKind::Polygon);
    let square = vec![
        [-15.0, -15.0],
        [15.0, -15.0],
        [15.0, 15.0],
        [-15.0, 15.0],
        [-15.0, -15.0],
    ];
    let feature = Feature::new(Geometry::Polygons(vec![vec![square]]), Default::default());
    let uuid = feature.uuid();
    assert!(state.doc.project.add_feature(land, feature));
    let style = &mut state.doc.entry_mut(land).unwrap().style;
    style.set_fill(Some(Color::rgb(120, 160, 90)));
    style.set_stroke(None);

    // The scale of the first render.
    let scale = 300.0 * view.zoom;
    // A river from a source in the west to the sea in the south east, thin
    // at the source and wide at the mouth, and a tributary from the north.
    let river = |from: [f64; 2], to: [f64; 2], wiggle: f64| {
        let n = 2000;
        let samples: Vec<V3> = (0..=n)
            .map(|k| {
                let t = k as f64 / n as f64;
                let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
                let len = dx.hypot(dy);
                let w = wiggle * (t * 25.0).sin() * (1.0 - t * 0.5);
                let lon = from[0] + dx * t - dy / len * w;
                let lat = from[1] + dy * t + dx / len * w;
                lonlat_to_dir(lon, lat)
            })
            .collect();
        let pressure: Vec<f32> = (0..=n).map(|k| 0.15 + 0.85 * k as f32 / n as f32).collect();
        sweep::sweep(&samples, &pressure, 14.0, scale, 0.35).unwrap()
    };
    for (from, to, wiggle) in [
        ([-10.0, 6.0], [17.0, -9.0], 0.6),
        ([2.0, 12.0], [3.5, -2.8], 0.4),
    ] {
        let area = StrokeArea::of_sweep(&river(from, to, wiggle), scale).unwrap();
        let layer = state.doc.project.layer(land).unwrap();
        let g = layer.features[0].geometry.clone();
        let cut = area.subtract(&g).unwrap().unwrap();
        assert!(state.doc.project.set_geometry(land, uuid, cut));
    }
    let (img, _) = headless::ui_png(state, (1280.0, 800.0), 1.0).unwrap();
    img.save("../../target/app/test-polygon-brush-river.png")
        .unwrap();
}

/// The left edge of the sea in each row of the middle of `img`, in pixels,
/// with land in yellow and sea in red. The edge has the part of a pixel
/// from the land color, so it moves by less than one pixel.
fn sea_edges(img: &image::RgbaImage) -> Vec<f64> {
    let land = |x: u32, y: u32| {
        let [r, g, _, _] = img.get_pixel(x, y).0;
        (f64::from(g) / f64::from(r).max(1.0)).min(1.0)
    };
    let (w, h) = (img.width(), img.height());
    (h / 5..4 * h / 5)
        .filter_map(|y| {
            let first = (8..w - 8).find(|&x| land(x, y) < 0.5)?;
            let start = first - 8;
            let sum: f64 = (start..first + 8).map(|x| land(x, y)).sum();
            Some(f64::from(start) + sum)
        })
        .collect()
}

/// A low row of single texels on a diagonal: the coast of the channel is a
/// smooth curve across each texel, with no corner at a texel edge. The test
/// compares the bend of the coast over a few rows with the bend over half a
/// texel. Over a quarter of the rows, a smooth curve bends much less, and a
/// corner bends almost as much.
#[test]
#[ignore = "gpu"]
fn the_coast_of_a_thin_channel_has_no_corner_at_a_texel_edge() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness();
    show_as(h.state_mut(), RasterDisplay::Bands);
    hide_rivers(h.state_mut());
    let globe = &mut h.state_mut().globe;
    globe.preview.graticule = false;
    let n = globe.map.face_size();
    two_bands(&mut globe.map.bands, [255, 0, 0], [255, 255, 0]);
    globe
        .map
        .fill(vale_terrain::Elevation::default().level(500.0));
    for i in 0..n {
        globe
            .map
            .set(0, i, i, vale_terrain::Elevation::default().level(-2000.0));
    }
    let middle = globe.map.texel_dir(0, n / 2, n / 2);
    let lat = middle[2].asin().to_degrees();
    let lon = middle[1].atan2(middle[0]).to_degrees();
    globe.view = GlobeView::centered(lon, lat);
    globe.view.zoom = 1.0;
    settle(&mut h);
    let globe = &mut h.state_mut().globe;
    let radius = globe.view.radius(globe.rect);
    // A texel is about 60 pixels wide.
    globe.view.zoom = 60.0 / (radius * std::f64::consts::FRAC_PI_2 / n as f64);
    let img = canvas_image(&mut h);
    if std::env::var_os("VALE_SCREENSHOTS").is_some() {
        save(&img, "test-thin-channel");
    }
    let texel =
        h.state().globe.view.radius(h.state().globe.rect) * std::f64::consts::FRAC_PI_2 / n as f64;
    let edges = sea_edges(&img);
    assert!(edges.len() as f64 > 3.0 * texel, "{}", edges.len());
    // The largest bend of the coast over `k` rows on each side.
    let bend = |k: usize| {
        (k..edges.len() - k)
            .map(|i| (edges[i + k] - 2.0 * edges[i] + edges[i - k]).abs())
            .fold(0.0, f64::max)
    };
    let long = (texel / 2.0).round() as usize;
    let short = long / 4;
    let (near, far) = (bend(short), bend(long));
    assert!(far > 1.0, "the coast is straight: {far}");
    assert!(
        near < far / 4.0,
        "a corner: {near} over {short} rows, {far} over {long} rows"
    );
}

/// A harness with two red and blue polygon layers that cover the middle of
/// the view, in World, red below blue.
fn two_squares(
    world_view: vale_app::globe::WorldView,
) -> (Harness<'static, AppState>, [vale_store::LayerId; 2]) {
    use vale_store::{Feature, Geometry, GeometryKind};
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.globe.preview.graticule = false;
    state.globe.world_view = world_view;
    state.globe.view = GlobeView::centered(0.0, 0.0);
    let square = vec![
        [-15.0, -15.0],
        [15.0, -15.0],
        [15.0, 15.0],
        [-15.0, 15.0],
        [-15.0, -15.0],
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
    state.sync_globe();
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (640.0, 480.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(3);
    (h, ids)
}

const RED: [u8; 3] = [200, 30, 30];
const BLUE: [u8; 3] = [30, 30, 200];

#[test]
#[ignore = "gpu"]
fn a_restack_of_the_collections_changes_the_order_on_the_globe() {
    use vale_app::globe::WorldView;
    let _gpu = one_gpu_test();
    for world_view in [WorldView::Globe, WorldView::Flat] {
        let (mut h, [_, blue]) = two_squares(world_view);
        let world = h.state().doc.project.world_collection();
        assert!(close(middle(&mut h), BLUE), "{world_view:?}");

        // Blue goes into a collection on top of World, and red stays in World.
        let x = h.state_mut().add_collection_with("Top", blue).unwrap();
        assert!(h.state_mut().set_in_collection(world, blue, false));
        assert_eq!(h.state().doc.project.globe_collections(), [world, x]);
        assert!(close(middle(&mut h), BLUE), "{world_view:?}");

        // World goes on top, so red draws above blue.
        assert!(h.state_mut().move_globe_collection(x, 0));
        let top = middle(&mut h);
        assert!(close(top, RED), "{world_view:?}: {top:?}");

        // A collection that is not checked does not draw.
        assert!(h.state_mut().check_collection(world, false));
        let top = middle(&mut h);
        assert!(close(top, BLUE), "{world_view:?}: {top:?}");
        assert!(h.state_mut().check_collection(x, false));
        let top = middle(&mut h);
        assert!(
            !close(top, BLUE) && !close(top, RED),
            "{world_view:?}: {top:?}"
        );
    }
}

#[test]
#[ignore = "gpu"]
fn a_layer_in_two_checked_collections_draws_at_its_place_in_the_top_one() {
    use vale_app::globe::{StackItem, WorldView};
    let _gpu = one_gpu_test();
    for world_view in [WorldView::Globe, WorldView::Flat] {
        let (mut h, [red, blue]) = two_squares(world_view);
        let world = h.state().doc.project.world_collection();
        // World holds red below blue, and Top holds blue below red.
        let x = h.state_mut().add_collection_with("Top", blue).unwrap();
        assert!(h.state_mut().set_in_collection(x, red, true));
        let vectors = |h: &Harness<'static, AppState>| {
            let stack = h.state().globe.stack().unwrap_or_default();
            let ids = stack.iter().filter_map(|item| match item {
                StackItem::Vector(id) => Some(*id),
                _ => None,
            });
            ids.collect::<Vec<_>>()
        };
        assert_eq!(vectors(&h), [blue, red], "{world_view:?}");
        let top = middle(&mut h);
        assert!(close(top, RED), "{world_view:?}: {top:?}");

        // With World on top, blue draws above red.
        assert!(h.state_mut().move_globe_collection(world, 1));
        assert_eq!(vectors(&h), [red, blue], "{world_view:?}");
        let top = middle(&mut h);
        assert!(close(top, BLUE), "{world_view:?}: {top:?}");
    }
}

#[test]
#[ignore = "gpu"]
fn the_raster_layers_blend_in_the_order_of_the_collections() {
    use vale_store::BlendMode;
    let _gpu = one_gpu_test();
    let (mut h, ids) = layers_harness(&[LOW, HIGH]);
    let (low, high) = (grey_of(LOW), grey_of(HIGH));
    let layer =
        |h: &Harness<'static, AppState>, id| h.state().doc.project.raster_layer(id).unwrap().id;
    assert!(is_grey(middle(&mut h), HIGH));

    // The low layer goes into a collection on top of World.
    let low_layer = layer(&h, ids[0]);
    let x = h.state_mut().add_collection_with("Top", low_layer).unwrap();
    assert!(is_grey(middle(&mut h), LOW));
    h.state_mut().set_raster_opacity(ids[0], 0.5);
    let half = middle(&mut h);
    let mean = ((u16::from(low) + u16::from(high)) / 2) as u8;
    assert!(close(half, [mean; 3]), "{half:?} and {mean}");
    h.state_mut().set_raster_opacity(ids[0], 1.0);
    assert!(h.state_mut().set_raster_blend(ids[0], BlendMode::Lighten));
    assert!(is_grey(middle(&mut h), HIGH));

    // With World on top, the high layer covers the low layer.
    assert!(h.state_mut().set_raster_blend(ids[0], BlendMode::Normal));
    assert!(h.state_mut().move_globe_collection(x, 0));
    assert!(is_grey(middle(&mut h), HIGH));
    h.state_mut().set_raster_opacity(ids[1], 0.5);
    let half = middle(&mut h);
    assert!(close(half, [mean; 3]), "{half:?} and {mean}");
    h.state_mut().set_raster_opacity(ids[1], 1.0);
    assert!(h.state_mut().set_raster_blend(ids[1], BlendMode::Darken));
    assert!(is_grey(middle(&mut h), LOW));
}

#[test]
#[ignore = "gpu"]
fn the_layer_budget_counts_each_drawn_layer_once() {
    use vale_app::globe::WorldView;
    use vale_app::ui::budget;
    let _gpu = one_gpu_test();
    let (mut h, [red, blue]) = two_squares(WorldView::Globe);
    h.run_steps(2);
    let both = budget::last_used(&h.ctx);
    assert!(both.0 > 0);

    // Blue is in two checked collections and still spends once.
    let x = h.state_mut().add_collection_with("Top", blue).unwrap();
    h.run_steps(2);
    assert_eq!(budget::last_used(&h.ctx), both);

    // Blue is only in a collection that is not checked, so it spends nothing.
    let world = h.state().doc.project.world_collection();
    assert!(h.state_mut().set_in_collection(world, blue, false));
    assert!(h.state_mut().check_collection(x, false));
    h.run_steps(2);
    let one = budget::last_used(&h.ctx);
    assert!(one.0 > 0 && one.0 < both.0, "{one:?} and {both:?}");
    assert!(!budget::too_large(&h.ctx, red) && !budget::too_large(&h.ctx, blue));
}

/// A project with a height layer of 8,192 texels on a face, in a harness.
fn large_project(dir: &std::path::Path) -> Harness<'static, AppState> {
    let mut state = state();
    state.session = Some(Session::open(&dir.join("project.gpkg"), &mut state.doc).unwrap());
    let spec = RasterSpec {
        name: "Height".to_string(),
        unit: vale_store::HEIGHT_UNIT.to_string(),
        min: -6000.0,
        max: 6000.0,
        face_size: 8192,
    };
    let id = state.add_raster(spec).unwrap();
    state.select(Some(LayerRef::Raster(id)));
    state.save_waiting().unwrap();
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (1400.0, 1000.0), 1.0, setup);
    h.set_render_every_step(true);
    load(&mut h);
    h.state_mut().globe.preview.graticule = false;
    assert_eq!(h.state().globe.raster_map(id).unwrap().face_size(), 8192);
    h
}

/// Draws a stroke of a brush mode along the line of `ridge_shot_place`,
/// and runs the frames until the brush is idle. Returns the time of the
/// longest frame after pen up, in milliseconds.
fn ridge_shot_stroke(h: &mut Harness<'static, AppState>, mode: Mode, radius_km: f64) -> f64 {
    use std::time::Instant;
    h.state_mut().globe.brush.mode = mode;
    h.run_steps(2);
    let world_km = h.state().globe.world_km;
    h.state_mut().globe.pen_down();
    for i in 0..=72 {
        let (lon, lat) = ridge_shot_place(f64::from(i) / 72.0);
        let sample = vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(lon, lat)),
            flow: 0.5,
            radius: radius_km / world_km,
        };
        let globe = &mut h.state_mut().globe;
        globe.pen_sample(sample, Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    let mut longest = 0.0f64;
    for _ in 0..400 {
        let at = Instant::now();
        h.step();
        longest = longest.max(at.elapsed().as_secs_f64() * 1000.0);
        let globe = &mut h.state_mut().globe;
        if globe.holding().is_some() {
            globe.apply_held();
        }
        if !h.state().globe.busy() {
            break;
        }
    }
    longest
}

/// Prints the times of an undo that starts while the save of a large
/// stroke runs, on a project with faces of 8,192 texels: the longest call
/// on the UI thread, and the time until the undo is in the world.
#[test]
#[ignore = "manual"]
fn manual_undo_during_the_save_of_a_large_stroke() {
    use std::time::Instant;
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let mut h = large_project(dir.path());
    let ms = |at: Instant| at.elapsed().as_secs_f64() * 1000.0;
    for (name, mode, radius_km) in [
        ("ocean ridge", Mode::OceanRidge, 300.0),
        ("wide ocean ridge", Mode::OceanRidge, 900.0),
        ("raise", Mode::Raise, 60.0),
    ] {
        ridge_shot_stroke(&mut h, mode, radius_km);
        // The frame after pen up starts the save, and the undo follows it.
        h.state_mut().save_tick(false, Instant::now());
        h.state_mut().wait_steps = false;
        let start = Instant::now();
        h.state_mut().undo();
        let mut longest = ms(start);
        while h.state().stepping() {
            let at = Instant::now();
            h.state_mut().save_tick(false, Instant::now());
            longest = longest.max(ms(at));
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let applied = ms(start);
        h.state_mut().wait_steps = true;
        let session = h.state_mut().session.as_mut().unwrap();
        let tiles = session.last_save().tiles_written;
        println!(
            "{name}: undo during the save of {tiles} tiles: longest call on the UI thread \
             {longest:.0} ms, undo in the world after {applied:.0} ms"
        );
        h.state_mut().redo();
        h.run_steps(5);
        h.state_mut().session.as_ref().unwrap().wait_for_save();
    }
}

/// Prints the times of the save and of the undo of an ocean ridge stroke and
/// of a paint stroke on a project with faces of 8,192 texels: the longest
/// frame after pen up, the save on the UI thread and to its end, the undo,
/// and the frames after the undo.
#[test]
#[ignore = "manual"]
fn manual_save_and_undo_times_of_a_large_stroke() {
    use std::time::Instant;
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let mut h = large_project(dir.path());
    let ms = |at: Instant| at.elapsed().as_secs_f64() * 1000.0;
    for (name, mode, radius_km) in [
        ("ocean ridge", Mode::OceanRidge, 300.0),
        ("raise", Mode::Raise, 60.0),
    ] {
        let longest = ridge_shot_stroke(&mut h, mode, radius_km);
        // The save after the stroke, as the frame after pen up starts it.
        let at = Instant::now();
        h.state_mut().save_tick(false, Instant::now());
        let save = ms(at);
        let session = h.state_mut().session.as_mut().unwrap();
        session.wait_for_save();
        let thread = ms(at);
        let stats = session.last_save();
        let at = Instant::now();
        h.state_mut().undo();
        let undo = ms(at);
        let at = Instant::now();
        let mut frames = 0;
        for _ in 0..400 {
            h.step();
            frames += 1;
            let globe = &h.state().globe;
            if !globe.busy() && !globe.loading() {
                break;
            }
        }
        let after = ms(at);
        println!(
            "{name}: longest frame after pen up {longest:.0} ms, save on the UI thread \
             {save:.0} ms, save to its end {thread:.0} ms ({} tiles written), undo {undo:.0} ms, \
             {frames} frames after the undo in {after:.0} ms",
            stats.tiles_written
        );
        h.state_mut().redo();
        h.run_steps(5);
    }
}

/// A harness in the mountains mode on the empty world, with this seed.
fn mountains_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    state.globe.brush.mode = Mode::Mountains;
    h.run_steps(2);
    h
}

/// The radius of the brush of the mountains tests, in radians.
const MOUNTAINS_RADIUS: f64 = 0.05;

/// The samples of a mountains stroke along the equator, from `from` to `to`
/// degrees of longitude.
fn mountains_samples(from: f64, to: f64) -> Vec<vale_app::globe::brush::Sample> {
    let steps = ((to - from).abs() * 2.0).ceil() as usize;
    (0..=steps)
        .map(|k| vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(
                from + (to - from) * k as f64 / steps as f64,
                0.0,
            )),
            flow: 0.5,
            radius: MOUNTAINS_RADIUS,
        })
        .collect()
}

/// Paints a mountains stroke from `from` to `to` degrees of longitude, and
/// waits until its area is held with its last build.
fn mountains_stroke(h: &mut Harness<'static, AppState>, from: f64, to: f64) {
    pen_line_of(h, mountains_samples(from, to), |_| {});
    wait_held(h);
    assert_eq!(h.state().globe.holding(), Some(Mode::Mountains));
}

/// Applies the held area and returns the levels after it.
fn apply_mountains(h: &mut Harness<'static, AppState>) -> Vec<u16> {
    h.state_mut().globe.apply_held();
    settle(h);
    assert!(h.state().globe.holding().is_none());
    all_levels(h)
}

/// Paints a mountains stroke and applies it.
fn applied_mountains(h: &mut Harness<'static, AppState>, from: f64, to: f64) -> Vec<u16> {
    mountains_stroke(h, from, to);
    apply_mountains(h)
}

/// The longitude and the latitude of each texel of `all_levels`, in
/// degrees.
fn texel_places(h: &Harness<'static, AppState>) -> Vec<(f64, f64)> {
    let map = &h.state().globe.map;
    let n = map.face_size();
    (0..6 * n * n)
        .map(|i| vale_terrain::math::dir_to_lonlat(map.texel_dir(i / (n * n), i % n, i / n % n)))
        .collect()
}

#[test]
#[ignore = "gpu"]
fn a_held_mountains_area_goes_into_the_heightmap_at_apply_as_one_undo_step() {
    let _gpu = one_gpu_test();
    let mut h = mountains_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    // The texels of the builds go to the GPU while the pen paints, and the
    // globe shows the outline of the area and the band.
    let mut built = 0;
    pen_line_of(&mut h, mountains_samples(0.0, 20.0), |h| {
        let globe = &h.state().globe;
        built = built.max(globe.stats.last().unwrap().stamps.count);
        assert!(
            !globe
                .area_preview()
                .expect("the outline of the area")
                .band
                .is_empty()
        );
    });
    assert!(built > 0);
    wait_held(&mut h);
    // The held mountains show on the GPU only, and the outline stays.
    let globe = &h.state().globe;
    assert_eq!(globe.holding(), Some(Mode::Mountains));
    let preview = globe.area_preview().expect("the area");
    assert!(!preview.outline.is_empty() && preview.band.is_empty());
    assert!(all_levels(&h) == before.0);
    let held = canvas_image(&mut h);
    assert!(held.as_raw() != before.1.as_raw());
    // A second stroke changes the held area.
    mountains_stroke(&mut h, 18.0, 30.0);
    assert!(all_levels(&h) == before.0);
    let after = apply_mountains(&mut h);
    let changed = after.iter().zip(&before.0).filter(|(a, b)| a != b);
    assert!(changed.count() > 100);
    assert!(h.state().globe.area_preview().is_none());

    // One undo puts back the ground from before the first stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == after);
}

#[test]
#[ignore = "gpu"]
fn discard_or_undo_puts_back_the_ground_of_a_held_mountains_area_with_no_undo_step() {
    let _gpu = one_gpu_test();
    let mut h = mountains_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    mountains_stroke(&mut h, 0.0, 20.0);
    mountains_stroke(&mut h, 18.0, 30.0);
    h.state_mut().globe.discard_held();
    run_until_idle(&mut h);
    assert!(h.state().globe.holding().is_none());
    assert!(h.state().globe.area_preview().is_none());
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
    // An undo discards a held area too.
    mountains_stroke(&mut h, 0.0, 20.0);
    assert!(h.state_mut().globe.undo());
    run_until_idle(&mut h);
    assert!(h.state().globe.holding().is_none());
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
}

/// A harness in the Compress mode over applied mountains, with the levels
/// after the mountains.
fn compress_harness() -> (Harness<'static, AppState>, Vec<u16>) {
    let mut h = mountains_harness(7);
    let raised = applied_mountains(&mut h, 0.0, 20.0);
    let brush = &mut h.state_mut().globe.brush;
    brush.mode = Mode::Compress;
    brush.compress_target_m = 300.0;
    h.run_steps(2);
    (h, raised)
}

/// Paints a compress stroke from `from` to `to` degrees of longitude, and
/// waits until its area is held with its last build.
fn compress_stroke(h: &mut Harness<'static, AppState>, from: f64, to: f64) {
    pen_line_of(h, mountains_samples(from, to), |_| {});
    wait_held(h);
    assert_eq!(h.state().globe.holding(), Some(Mode::Compress));
}

#[test]
#[ignore = "gpu"]
fn a_held_compress_area_goes_into_the_heightmap_at_apply_as_one_undo_step() {
    let _gpu = one_gpu_test();
    let (mut h, raised) = compress_harness();
    let image = canvas_image(&mut h);
    compress_stroke(&mut h, 2.0, 12.0);
    // The held area shows on the GPU only, with its outline.
    let preview = h.state().globe.area_preview().expect("the area");
    assert!(!preview.outline.is_empty() && preview.band.is_empty());
    assert!(all_levels(&h) == raised);
    assert!(canvas_image(&mut h).as_raw() != image.as_raw());
    // A second stroke changes the held area.
    compress_stroke(&mut h, 10.0, 18.0);
    assert!(all_levels(&h) == raised);
    let after = apply_mountains(&mut h);
    // The ground inside goes down, and no texel goes up.
    assert!(lowered(&raised, &after) > 0);
    let changed = after.iter().zip(&raised).filter(|(a, b)| a != b);
    assert!(changed.count() > 100);
    assert!(h.state().globe.area_preview().is_none());

    // One undo puts back the mountains.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == raised);
    assert!(canvas_image(&mut h).as_raw() == image.as_raw());
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == after);
}

#[test]
#[ignore = "gpu"]
fn discard_puts_back_the_ground_of_a_held_compress_area_with_no_undo_step() {
    let _gpu = one_gpu_test();
    let (mut h, raised) = compress_harness();
    let image = canvas_image(&mut h);
    compress_stroke(&mut h, 2.0, 12.0);
    compress_stroke(&mut h, 10.0, 18.0);
    h.state_mut().globe.discard_held();
    run_until_idle(&mut h);
    assert!(h.state().globe.holding().is_none());
    assert!(h.state().globe.area_preview().is_none());
    assert!(all_levels(&h) == raised);
    assert!(canvas_image(&mut h).as_raw() == image.as_raw());
    // The mountains are the one undo step.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(!h.state().globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn a_change_of_the_settings_builds_the_held_compress_area_again() {
    let _gpu = one_gpu_test();
    let lower = |h: &mut Harness<'static, AppState>| {
        let brush = &mut h.state_mut().globe.brush;
        brush.compress_target_m = 100.0;
        brush.compress_curve = 0.9;
        brush.compress_feather_km = 120.0;
    };
    let (mut h, raised) = compress_harness();
    compress_stroke(&mut h, 2.0, 12.0);
    lower(&mut h);
    h.step();
    assert!(h.state().globe.held_updating());
    wait_held(&mut h);
    assert!(all_levels(&h) == raised);
    let rebuilt = apply_mountains(&mut h);
    // One build with the new settings gives the same result.
    drop(h);
    let (mut h, _) = compress_harness();
    lower(&mut h);
    compress_stroke(&mut h, 2.0, 12.0);
    let direct = apply_mountains(&mut h);
    assert!(rebuilt == direct);
    drop(h);
    let (mut h, _) = compress_harness();
    compress_stroke(&mut h, 2.0, 12.0);
    assert!(apply_mountains(&mut h) != direct);
}

/// Prints the times of a large held Compress area: the frames while the
/// pen paints, the last build of each stroke, a change of the settings,
/// and Apply. `VALE_FACE` sets the face size, 8192 by default.
#[test]
#[ignore = "gpu"]
fn manual_times_of_a_large_compress_area() {
    let _gpu = one_gpu_test();
    let mode = Mode::Compress;
    let n: usize = std::env::var("VALE_FACE").map_or(8192, |v| v.parse().unwrap());
    let mut state = state();
    state.globe.set_face_size(n);
    add_height(&mut state);
    let globe = &mut state.globe;
    globe.preview.graticule = false;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.tool = Tool::Brush;
    globe.brush.mode = mode;
    globe.brush.compress_target_m = 300.0;
    // Rolling ground with relief on face 0, from about -25 to 25 degrees.
    let half = (n as f64 * 0.3) as usize;
    let start = std::time::Instant::now();
    for y in n / 2 - half..n / 2 + half {
        for x in n / 2 - half..n / 2 + half {
            let d = globe.map.texel_dir(0, x, y);
            let meters = 1200.0 + 1000.0 * hills(d, 12.0);
            globe.map.set(0, x, y, Elevation::default().level(meters));
        }
    }
    eprintln!("ground {:?}", start.elapsed());
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (1194.0, 834.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(3);
    let samples = |lat: f64| -> Vec<vale_app::globe::brush::Sample> {
        (0..=60)
            .map(|k| vale_app::globe::brush::Sample {
                dir: Some(lonlat_to_dir(-15.0 + 0.5 * k as f64, lat)),
                flow: 0.5,
                radius: MOUNTAINS_RADIUS,
            })
            .collect()
    };
    for lat in [-6.0, -3.0, 0.0, 3.0, 6.0] {
        eprintln!("--- stroke at {lat}");
        let start = std::time::Instant::now();
        let mut frames = Vec::new();
        h.state_mut().globe.pen_down();
        for sample in samples(lat) {
            let t = std::time::Instant::now();
            h.state_mut()
                .globe
                .pen_sample(sample, std::time::Instant::now());
            h.step();
            frames.push(t.elapsed().as_secs_f64() * 1e3);
            // The pen gives a sample each 1/120 s.
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        h.state_mut().globe.pen_up();
        h.step();
        let painted = start.elapsed();
        let t = std::time::Instant::now();
        wait_held(&mut h);
        frames.sort_by(f64::total_cmp);
        eprintln!(
            "STROKE {mode:?} paint {painted:?} frames median {:.1} ms max {:.1} ms, last build {:?}",
            frames[frames.len() / 2],
            frames[frames.len() - 1],
            t.elapsed()
        );
    }
    let t = std::time::Instant::now();
    h.state_mut().globe.brush.compress_target_m = 600.0;
    h.step();
    wait_held(&mut h);
    eprintln!("SETTINGS {mode:?} {:?}", t.elapsed());
    let t = std::time::Instant::now();
    h.state_mut().globe.apply_held();
    settle(&mut h);
    eprintln!("APPLY {mode:?} {:?}", t.elapsed());
}

#[test]
#[ignore = "gpu"]
fn a_change_of_the_settings_builds_the_held_mountains_area_again() {
    let _gpu = one_gpu_test();
    let mut h = mountains_harness(7);
    mountains_stroke(&mut h, 0.0, 20.0);
    let globe = &mut h.state_mut().globe;
    globe.brush.mountains_height_m = 5000.0;
    globe.brush.mountains_plateau = 0.5;
    h.step();
    assert!(h.state().globe.held_updating());
    wait_held(&mut h);
    let rebuilt = apply_mountains(&mut h);
    // One build with the new settings gives the same result.
    drop(h);
    let mut h = mountains_harness(7);
    let globe = &mut h.state_mut().globe;
    globe.brush.mountains_height_m = 5000.0;
    globe.brush.mountains_plateau = 0.5;
    let direct = applied_mountains(&mut h, 0.0, 20.0);
    assert!(rebuilt == direct);
    drop(h);
    let mut h = mountains_harness(7);
    assert!(applied_mountains(&mut h, 0.0, 20.0) != direct);
}

#[test]
#[ignore = "gpu"]
fn a_stroke_on_an_updating_mountains_area_starts_at_once_and_gives_the_same_result() {
    let _gpu = one_gpu_test();
    let taller = |h: &mut Harness<'static, AppState>| {
        let globe = &mut h.state_mut().globe;
        globe.brush.mountains_height_m = 5000.0;
        globe.brush.mountains_plateau = 0.5;
    };
    // The second stroke waits for each build.
    let mut h = mountains_harness(7);
    mountains_stroke(&mut h, 0.0, 20.0);
    taller(&mut h);
    wait_held(&mut h);
    let waited = applied_mountains(&mut h, 18.0, 30.0);
    drop(h);

    // The second stroke starts while the area builds with the new settings.
    let mut h = mountains_harness(7);
    mountains_stroke(&mut h, 0.0, 20.0);
    taller(&mut h);
    h.step();
    assert!(h.state().globe.held_updating());
    pen_line_of(&mut h, mountains_samples(18.0, 30.0), |h| {
        assert!(h.state().globe.holding().is_none());
    });
    wait_held(&mut h);
    assert!(apply_mountains(&mut h) == waited);
    drop(h);

    // The second stroke starts before the last build of the first one.
    let direct = applied_mountains_strokes(&[(0.0, 20.0), (18.0, 30.0)]);
    let mut h = mountains_harness(7);
    pen_line_of(&mut h, mountains_samples(0.0, 20.0), |_| {});
    pen_line_of(&mut h, mountains_samples(18.0, 30.0), |h| {
        assert!(h.state().globe.holding().is_none());
    });
    wait_held(&mut h);
    assert!(apply_mountains(&mut h) == direct);
}

/// The levels after these mountains strokes, applied, on a new harness.
fn applied_mountains_strokes(strokes: &[(f64, f64)]) -> Vec<u16> {
    let mut h = mountains_harness(7);
    for &(from, to) in strokes {
        mountains_stroke(&mut h, from, to);
    }
    apply_mountains(&mut h)
}

/// An undo or a redo of the held mountains area, and the frames until its
/// build arrives.
fn mountain_step(h: &mut Harness<'static, AppState>, redo: bool) {
    let globe = &mut h.state_mut().globe;
    assert!(if redo { globe.redo() } else { globe.undo() });
    wait_held(h);
}

#[test]
#[ignore = "gpu"]
fn undo_and_redo_take_back_and_paint_again_the_strokes_of_a_held_mountains_area() {
    let _gpu = one_gpu_test();
    let strokes = [(0.0, 12.0), (10.0, 20.0), (18.0, 28.0)];
    let two = applied_mountains_strokes(&strokes[..2]);
    let three = applied_mountains_strokes(&strokes);
    let mut h = mountains_harness(7);
    let before = all_levels(&h);
    for &(from, to) in &strokes {
        mountains_stroke(&mut h, from, to);
    }
    // An undo takes back the last stroke, and a redo paints it again. The
    // heightmap and its undo steps do not change.
    assert!(!h.state().globe.can_redo());
    mountain_step(&mut h, false);
    mountain_step(&mut h, false);
    assert!(h.state().globe.can_undo() && h.state().globe.can_redo());
    mountain_step(&mut h, true);
    assert_eq!(h.state().globe.holding(), Some(Mode::Mountains));
    assert!(all_levels(&h) == before && !h.state().globe.map.can_undo());
    // Apply puts the strokes before the undo into the heightmap, as one
    // undo step.
    assert!(apply_mountains(&mut h) == two);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before && !h.state().globe.can_undo());
    drop(h);

    // A redo gives the same texels as the first time.
    let mut h = mountains_harness(7);
    for &(from, to) in &strokes {
        mountains_stroke(&mut h, from, to);
    }
    mountain_step(&mut h, false);
    mountain_step(&mut h, true);
    assert!(!h.state().globe.can_redo());
    assert!(apply_mountains(&mut h) == three);
}

#[test]
#[ignore = "gpu"]
fn an_undo_of_the_first_mountains_stroke_puts_back_the_ground_and_ends_the_area() {
    let _gpu = one_gpu_test();
    let mut h = mountains_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    mountains_stroke(&mut h, 0.0, 20.0);
    assert!(h.state_mut().globe.undo());
    run_until_idle(&mut h);
    let globe = &h.state().globe;
    assert!(globe.holding().is_none() && globe.area_preview().is_none());
    assert!(!globe.can_undo() && !globe.can_redo());
    assert!(all_levels(&h) == before.0);
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
}

#[test]
#[ignore = "gpu"]
fn a_new_mountains_stroke_after_an_undo_drops_the_redo() {
    let _gpu = one_gpu_test();
    let direct = applied_mountains_strokes(&[(0.0, 12.0), (8.0, 4.0)]);
    let mut h = mountains_harness(7);
    mountains_stroke(&mut h, 0.0, 12.0);
    mountains_stroke(&mut h, 10.0, 20.0);
    mountain_step(&mut h, false);
    assert!(h.state().globe.can_redo());
    mountains_stroke(&mut h, 8.0, 4.0);
    assert!(!h.state().globe.can_redo());
    assert!(apply_mountains(&mut h) == direct);
}

#[test]
#[ignore = "gpu"]
fn a_mountains_stroke_with_river_paints_as_add() {
    let _gpu = one_gpu_test();
    let mut h = mountains_harness(7);
    let add = applied_mountains(&mut h, 0.0, 20.0);
    drop(h);
    let mut h = mountains_harness(7);
    h.state_mut().globe.brush.area_paint = AreaPaint::River;
    assert!(applied_mountains(&mut h, 0.0, 20.0) == add);
}

#[test]
#[ignore = "gpu"]
fn another_mode_applies_the_held_mountains_area_first() {
    let _gpu = one_gpu_test();
    let mut h = mountains_harness(7);
    let before = all_levels(&h);
    mountains_stroke(&mut h, 0.0, 20.0);
    // The Range mode is another mode too.
    h.state_mut().globe.brush.mode = Mode::Range;
    run_until_idle(&mut h);
    assert!(h.state().globe.holding().is_none());
    let applied = all_levels(&h);
    assert!(applied != before);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn two_equal_mountains_strokes_give_equal_results() {
    let _gpu = one_gpu_test();
    let mut h = mountains_harness(7);
    let before = all_levels(&h);
    let first = applied_mountains(&mut h, 0.0, 20.0);
    assert!(first != before);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(applied_mountains(&mut h, 0.0, 20.0) == first);

    // A second harness starts from the same ground.
    drop(h);
    let mut h = mountains_harness(7);
    assert!(applied_mountains(&mut h, 0.0, 20.0) == first);

    // Another seed gives another result.
    drop(h);
    let mut h = mountains_harness(8);
    let other = applied_mountains(&mut h, 0.0, 20.0);
    assert!(other != before && other != first);
}

#[test]
#[ignore = "gpu"]
fn a_second_mountains_stroke_extends_the_area_and_keeps_the_far_mountains() {
    let _gpu = one_gpu_test();
    let mut h = mountains_harness(7);
    let before = all_levels(&h);
    let places = texel_places(&h);
    let first = applied_mountains(&mut h, 0.0, 20.0);
    drop(h);
    let mut h = mountains_harness(7);
    mountains_stroke(&mut h, 0.0, 20.0);
    let second = applied_mountains(&mut h, 18.0, 32.0);
    let texels = || places.iter().zip(&before).zip(first.iter().zip(&second));
    // The far part of the first mountains does not change.
    let far = texels().filter(|((p, _), _)| p.0 < 10.0 && p.1.abs() < 6.0);
    assert!(far.clone().all(|(_, (a, b))| a == b));
    assert!(far.filter(|((_, g), (a, _))| a != g).count() > 10);
    // The mountains grows past the end of the first stroke.
    let new = texels().filter(|((p, _), _)| p.0 > 25.0 && p.1.abs() < 6.0);
    assert!(new.filter(|((_, g), (a, b))| a == g && b != g).count() > 10);
}

#[test]
#[ignore = "gpu"]
fn a_subtract_mountains_stroke_puts_back_the_ground_where_it_cuts_the_area() {
    let _gpu = one_gpu_test();
    let mut h = mountains_harness(7);
    let before = all_levels(&h);
    let places = texel_places(&h);
    let first = applied_mountains(&mut h, 0.0, 20.0);
    drop(h);
    let mut h = mountains_harness(7);
    mountains_stroke(&mut h, 0.0, 20.0);
    h.state_mut().globe.brush.area_paint = AreaPaint::Subtract;
    mountains_stroke(&mut h, 13.0, 26.0);
    let cut = apply_mountains(&mut h);
    let texels = || places.iter().zip(&before).zip(first.iter().zip(&cut));
    let gone = texels().filter(|((p, _), _)| (14.0..20.0).contains(&p.0) && p.1.abs() < 1.5);
    assert!(gone.clone().filter(|((_, g), (a, _))| a != g).count() > 0);
    assert!(gone.clone().all(|((_, g), (_, b))| b == g));
    // The rest of the mountains stays.
    let kept = texels().filter(|((p, _), _)| p.0 < 5.0 && p.1.abs() < 6.0);
    assert!(kept.filter(|((_, g), (_, b))| b != g).count() > 10);
}

#[test]
#[ignore = "gpu"]
fn the_desktop_shows_discard_and_apply_while_a_mountains_area_is_held() {
    let _gpu = one_gpu_test();
    let mut h = mountains_harness(7);
    for name in ["Discard", "Apply"] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    mountains_stroke(&mut h, 0.0, 20.0);
    for name in ["Discard", "Apply"] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    // The capsule shows the peak of the held area.
    let peak = h.state().globe.held_peak_m().unwrap();
    let text = vale_app::ui::panels::peak_text(peak);
    assert!(h.query_all_by_label(&text).next().is_some(), "{text}");
    h.get_by_label("Apply").click();
    for _ in 0..400 {
        h.step();
        if !h.state().globe.busy() {
            break;
        }
    }
    assert!(h.state().globe.holding().is_none());
    assert!(h.state().globe.can_undo());
}

/// A harness in the Island mode on the empty world, with this seed.
fn island_area_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    state.globe.brush.mode = Mode::Island;
    h.run_steps(2);
    h
}

/// Paints an island stroke from `from` to `to` degrees of longitude, and
/// waits until its area is held with its island laid.
fn island_area_stroke(h: &mut Harness<'static, AppState>, from: f64, to: f64) {
    pen_line_of(h, mountains_samples(from, to), |_| {});
    wait_held(h);
    assert_eq!(h.state().globe.holding(), Some(Mode::Island));
}

/// Applies the held island, waits for its erosion, and returns the levels
/// after it.
fn apply_island_area(h: &mut Harness<'static, AppState>) -> Vec<u16> {
    h.state_mut().globe.apply_held();
    settle(h);
    assert!(h.state().globe.holding().is_none());
    all_levels(h)
}

/// The levels after these island strokes, applied, on a new harness.
fn applied_island_area(strokes: &[(f64, f64)]) -> Vec<u16> {
    let mut h = island_area_harness(7);
    for &(from, to) in strokes {
        island_area_stroke(&mut h, from, to);
    }
    apply_island_area(&mut h)
}

/// Applies the held island with its erosion held back, and waits until
/// the capsule of the progress shows the erosion.
fn apply_island_area_to_erosion(h: &mut Harness<'static, AppState>) {
    use vale_app::globe::Finish;
    let globe = &mut h.state_mut().globe;
    globe.finish_show = std::time::Duration::ZERO;
    globe.hold_island_erosion(true);
    globe.apply_held();
    for _ in 0..400 {
        h.step();
        if h.state().globe.finishing() == Some(Finish::Eroding) {
            break;
        }
    }
    // The capsule takes its size in the first frame.
    h.run_steps(2);
    let globe = &h.state().globe;
    assert_eq!(globe.finishing(), Some(Finish::Eroding));
    assert!(globe.holding().is_none() && globe.can_cancel_finish());
}

#[test]
#[ignore = "gpu"]
fn a_held_island_area_erodes_at_apply_and_goes_in_as_one_undo_step() {
    let _gpu = one_gpu_test();
    let mut h = island_area_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    // The island shows on the GPU while the pen paints, with the outline of
    // the area and the band.
    let mut laid = 0;
    pen_line_of(&mut h, mountains_samples(0.0, 20.0), |h| {
        let globe = &h.state().globe;
        laid = laid.max(globe.stats.last().unwrap().stamps.count);
        assert!(
            !globe
                .area_preview()
                .expect("the outline of the area")
                .band
                .is_empty()
        );
    });
    assert!(laid > 0);
    wait_held(&mut h);
    let globe = &h.state().globe;
    assert_eq!(globe.holding(), Some(Mode::Island));
    let preview = globe.area_preview().expect("the area");
    assert!(!preview.outline.is_empty() && preview.band.is_empty());
    assert!(all_levels(&h) == before.0);
    assert!(canvas_image(&mut h).as_raw() != before.1.as_raw());
    island_area_stroke(&mut h, 18.0, 30.0);
    assert!(all_levels(&h) == before.0);
    // Apply erodes the island, with the capsule of the progress and Cancel.
    apply_island_area_to_erosion(&mut h);
    assert!(all_levels(&h) == before.0);
    h.state_mut().globe.hold_island_erosion(false);
    settle(&mut h);
    let after = all_levels(&h);
    let changed = after.iter().zip(&before.0).filter(|(a, b)| a != b);
    assert!(changed.count() > 100);
    assert!(h.state().globe.area_preview().is_none());
    // One undo puts back the ground from before the first stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == after);
}

#[test]
#[ignore = "gpu"]
fn discard_or_undo_puts_back_the_ground_of_a_held_island_area() {
    let _gpu = one_gpu_test();
    let mut h = island_area_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    island_area_stroke(&mut h, 0.0, 20.0);
    island_area_stroke(&mut h, 18.0, 30.0);
    h.state_mut().globe.discard_held();
    run_until_idle(&mut h);
    assert!(h.state().globe.holding().is_none());
    assert!(h.state().globe.area_preview().is_none());
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
    // An undo of the first stroke discards the area too.
    island_area_stroke(&mut h, 0.0, 20.0);
    assert!(h.state_mut().globe.undo());
    run_until_idle(&mut h);
    assert!(h.state().globe.holding().is_none());
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
}

#[test]
#[ignore = "gpu"]
fn a_change_of_the_settings_lays_the_held_island_area_again() {
    let _gpu = one_gpu_test();
    let set = |h: &mut Harness<'static, AppState>| {
        let brush = &mut h.state_mut().globe.brush;
        (brush.island_height_m, brush.island_follow) = (4000.0, 0.9);
    };
    let mut h = island_area_harness(7);
    island_area_stroke(&mut h, 0.0, 20.0);
    set(&mut h);
    h.step();
    assert!(h.state().globe.held_updating());
    wait_held(&mut h);
    let rebuilt = apply_island_area(&mut h);
    drop(h);
    let mut h = island_area_harness(7);
    set(&mut h);
    island_area_stroke(&mut h, 0.0, 20.0);
    let direct = apply_island_area(&mut h);
    drop(h);
    assert!(rebuilt == direct);
    assert!(applied_island_area(&[(0.0, 20.0)]) != direct);
}

#[test]
#[ignore = "gpu"]
fn undo_and_redo_take_back_the_strokes_of_a_held_island_area() {
    let _gpu = one_gpu_test();
    let strokes = [(0.0, 12.0), (10.0, 20.0), (18.0, 28.0)];
    let two = applied_island_area(&strokes[..2]);
    let three = applied_island_area(&strokes);
    let mut h = island_area_harness(7);
    let before = all_levels(&h);
    for &(from, to) in &strokes {
        island_area_stroke(&mut h, from, to);
    }
    // An undo takes back the last stroke, and a redo paints it again. The
    // heightmap and its undo steps do not change.
    assert!(!h.state().globe.can_redo());
    mountain_step(&mut h, false);
    mountain_step(&mut h, false);
    assert!(h.state().globe.can_undo() && h.state().globe.can_redo());
    mountain_step(&mut h, true);
    assert_eq!(h.state().globe.holding(), Some(Mode::Island));
    assert!(all_levels(&h) == before && !h.state().globe.map.can_undo());
    assert!(apply_island_area(&mut h) == two);
    drop(h);
    let mut h = island_area_harness(7);
    for &(from, to) in &strokes {
        island_area_stroke(&mut h, from, to);
    }
    mountain_step(&mut h, false);
    mountain_step(&mut h, true);
    assert!(!h.state().globe.can_redo());
    assert!(apply_island_area(&mut h) == three);
}

#[test]
#[ignore = "gpu"]
fn another_mode_applies_the_held_island_area_first() {
    let _gpu = one_gpu_test();
    let direct = applied_island_area(&[(0.0, 20.0)]);
    let mut h = island_area_harness(7);
    let before = all_levels(&h);
    island_area_stroke(&mut h, 0.0, 20.0);
    h.state_mut().globe.brush.mode = Mode::Mountains;
    run_until_idle(&mut h);
    assert!(h.state().globe.holding().is_none());
    // The island erodes, as at Apply.
    assert!(all_levels(&h) == direct);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn two_equal_island_area_strokes_give_equal_results() {
    let _gpu = one_gpu_test();
    let mut h = island_area_harness(7);
    let before = all_levels(&h);
    island_area_stroke(&mut h, 0.0, 20.0);
    let first = apply_island_area(&mut h);
    assert!(first != before);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    island_area_stroke(&mut h, 0.0, 20.0);
    assert!(apply_island_area(&mut h) == first);
    drop(h);
    assert!(applied_island_area(&[(0.0, 20.0)]) == first);
    // Another seed gives another result.
    let mut h = island_area_harness(8);
    island_area_stroke(&mut h, 0.0, 20.0);
    let other = apply_island_area(&mut h);
    assert!(other != before && other != first);
}

#[test]
#[ignore = "gpu"]
fn cancel_during_apply_holds_the_island_area_again() {
    use vale_app::ui::panels::CANCEL_FINISH;
    let _gpu = one_gpu_test();
    let direct = applied_island_area(&[(0.0, 20.0)]);
    let mut h = island_area_harness(7);
    let before = (all_levels(&h), h.state().globe.edits());
    island_area_stroke(&mut h, 0.0, 20.0);
    let held = canvas_image(&mut h);
    apply_island_area_to_erosion(&mut h);
    h.get_by_label(CANCEL_FINISH).click();
    h.step();
    h.state_mut().globe.hold_island_erosion(false);
    wait_held(&mut h);
    // The island is held again, as before Apply, and nothing went into the
    // heightmap.
    let globe = &h.state().globe;
    assert_eq!(globe.holding(), Some(Mode::Island));
    assert!(globe.finishing().is_none() && !globe.can_cancel_finish());
    assert_eq!(globe.edits(), before.1);
    assert!(all_levels(&h) == before.0);
    assert!(canvas_image(&mut h).as_raw() == held.as_raw());
    // Apply erodes it again.
    assert!(apply_island_area(&mut h) == direct);
}

#[test]
#[ignore = "gpu"]
fn the_desktop_shows_discard_and_apply_while_an_island_area_is_held() {
    let _gpu = one_gpu_test();
    let mut h = island_area_harness(7);
    for name in ["Discard", "Apply"] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    island_area_stroke(&mut h, 0.0, 20.0);
    for name in ["Discard", "Apply"] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    h.get_by_label("Apply").click();
    for _ in 0..400 {
        h.step();
        if !h.state().globe.busy() {
            break;
        }
    }
    assert!(h.state().globe.holding().is_none());
    assert!(h.state().globe.can_undo());
}

#[test]
fn the_brush_panel_has_the_island_mode_and_its_settings() {
    use vale_app::ui::panels::{ISLAND, ISLAND_FIDELITY};
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    for name in [ISLAND_FIDELITY, "Subtract", "Erosion"] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    h.get_by_label(ISLAND).click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(brush.mode, Mode::Island);
    assert!(!brush.size_is_fixed() && !brush.area_subtract());
    assert_eq!(
        (brush.island_height_m, brush.island_follow),
        (vale_terrain::ISLANDS_HEIGHT_M, vale_terrain::ISLAND_FOLLOW)
    );
    for name in [
        "Radius",
        "Height",
        "Add",
        "Subtract",
        ISLAND_FIDELITY,
        "Erosion",
        "Branching",
        "Seed",
    ] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    for name in ["Hardness", "Flow", "Strength", "Land", "Wind"] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    set_slider(&mut h, "Height", 4500.0);
    set_slider(&mut h, ISLAND_FIDELITY, 70.0);
    set_slider(&mut h, "Seed", 42.0);
    h.get_by_label("Subtract").click();
    h.run_steps(2);
    let s = h.state();
    assert!((s.globe.brush.island_height_m - 4500.0).abs() < 1.0);
    assert!((s.globe.brush.island_follow - 0.7).abs() < 1e-9);
    assert!(s.globe.brush.area_subtract());
    assert_eq!(s.doc.project.world.seed, 42);
}

#[test]
fn the_brush_panel_has_the_mountains_mode_and_its_settings() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    // The Plateau mode has the label "Plateau" too.
    for name in ["Relief", "Seed", "Subtract"] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    h.get_by_label("Mountains").click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(brush.mode, Mode::Mountains);
    assert_eq!(
        (brush.mountains_valleys, brush.mountains_variance),
        (0.3, 0.5)
    );
    assert!(!brush.size_is_fixed() && !brush.area_subtract());
    assert_eq!(
        (brush.mountains_height_m, brush.mountains_plateau),
        (vale_terrain::MOUNTAINS_HEIGHT_M, 0.0)
    );
    for name in [
        "Radius", "Relief", "Add", "Subtract", "Plateau", "Basins", "Valleys", "Variance", "Seed",
    ] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    for name in [
        "Hardness",
        "Flow",
        "Strength",
        "Spacing",
        "Erosion",
        "Branching",
        "Wind",
        "Rain shadow",
    ] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    // The controls set the height, the plateau, the mode, and the seed of
    // the world.
    set_slider(&mut h, "Relief", 4500.0);
    set_slider(&mut h, "Plateau", 40.0);
    set_slider(&mut h, "Basins", 60.0);
    set_slider(&mut h, "Valleys", 70.0);
    set_slider(&mut h, "Variance", 20.0);
    set_slider(&mut h, "Seed", 42.0);
    h.get_by_label("Subtract").click();
    h.run_steps(2);
    let s = h.state();
    assert!((s.globe.brush.mountains_height_m - 4500.0).abs() < 1.0);
    assert!((s.globe.brush.mountains_plateau - 0.4).abs() < 1e-9);
    assert!((s.globe.brush.mountains_basins - 0.6).abs() < 1e-9);
    assert!((s.globe.brush.mountains_valleys - 0.7).abs() < 1e-9);
    assert!((s.globe.brush.mountains_variance - 0.2).abs() < 1e-9);
    assert!(s.globe.brush.area_subtract());
    assert_eq!(s.doc.project.world.seed, 42);
}

/// Prints the times of a scribble of four seconds at 120 samples a second in
/// the Mountains mode and the Island mode, on a project with faces of 8,192
/// texels, with the workers on their threads: the number of changes of the
/// band and of the outline, the longest time between two changes, and the
/// frame times.
#[test]
#[ignore = "manual"]
fn manual_frame_times_of_an_area_stroke() {
    use std::time::{Duration, Instant};
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let mut h = large_project(dir.path());
    h.state_mut().globe.set_rivers_sync(false);
    {
        let globe = &mut h.state_mut().globe;
        globe.view = GlobeView::centered(0.0, 0.0);
        globe.tool = Tool::Brush;
        globe.brush.size_points = 60.0;
    }
    for (mode, size) in [
        (Mode::Mountains, 16.0),
        (Mode::Island, 16.0),
        (Mode::Mountains, 6.0),
        (Mode::Island, 6.0),
    ] {
        h.state_mut().globe.brush.mode = mode;
        h.run_steps(3);
        let world_km = h.state().globe.world_km;
        let rate = 120.0;
        let seconds = 4.0;
        let count = (rate * seconds) as usize;
        let place = |i: usize| {
            let t = i as f64 / count as f64;
            // A zigzag over a patch of `size` by `size / 2` degrees.
            let lon = size * (((t * 6.0).fract() - 0.5).abs() * 2.0 - 0.5);
            let lat = size * 0.5 * (t - 0.5);
            lonlat_to_dir(lon, lat)
        };
        let mut idle = 0.0f64;
        for _ in 0..30 {
            let at = Instant::now();
            h.step();
            idle += at.elapsed().as_secs_f64() * 1000.0 / 30.0;
        }
        println!("{mode:?}: idle frame mean {idle:.1} ms");
        let mut frames: Vec<f64> = Vec::new();
        let (mut last_band, mut last_outline) = (Vec::new(), Vec::new());
        let (mut band_at, mut outline_at, mut band_gap, mut outline_gap) =
            (0.0, 0.0, 0.0f64, 0.0f64);
        let (mut band_count, mut outline_count) = (0, 0);
        h.state_mut().globe.pen_down();
        let start = Instant::now();
        let mut sent = 0;
        while sent < count {
            let due = ((start.elapsed().as_secs_f64() * rate) as usize + 1).min(count);
            for i in sent..due {
                let sample = vale_app::globe::brush::Sample {
                    dir: Some(place(i)),
                    flow: 0.5,
                    radius: 7.5 * size / world_km,
                };
                h.state_mut().globe.pen_sample(sample, Instant::now());
            }
            sent = due;
            let at = Instant::now();
            h.step();
            frames.push(at.elapsed().as_secs_f64() * 1000.0);
            let preview = h.state().globe.area_preview();
            let (band, outline) = preview.map_or((Vec::new(), Vec::new()), |p| (p.band, p.outline));
            let now = start.elapsed().as_secs_f64() * 1000.0;
            if band != last_band {
                band_gap = band_gap.max(now - band_at);
                (band_at, last_band, band_count) = (now, band, band_count + 1);
            }
            if outline != last_outline {
                outline_gap = outline_gap.max(now - outline_at);
                (outline_at, last_outline, outline_count) = (now, outline, outline_count + 1);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let paint_ms = start.elapsed().as_secs_f64() * 1000.0;
        println!(
            "{mode:?} {size}°: band changed {band_count} times, outline {outline_count} times in \
             {paint_ms:.0} ms; longest time with no change: band {band_gap:.0} ms, outline \
             {outline_gap:.0} ms"
        );
        h.state_mut().globe.pen_up();
        let at = Instant::now();
        let mut after: f64 = 0.0;
        for _ in 0..2000 {
            let f = Instant::now();
            h.step();
            after = after.max(f.elapsed().as_secs_f64() * 1000.0);
            if h.state().globe.held_idle() {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let held = at.elapsed().as_secs_f64() * 1000.0;
        let mean = frames.iter().sum::<f64>() / frames.len() as f64;
        let worst = frames.iter().cloned().fold(0.0, f64::max);
        let slow = frames.iter().filter(|&&f| f > 16.0).count();
        println!(
            "{mode:?} {size}°: {} frames while the pen paints, mean {mean:.1} ms, worst {worst:.1} ms, \
             {slow} over 16 ms; held after pen up in {held:.0} ms, worst frame {after:.1} ms",
            frames.len()
        );
        h.state_mut().globe.discard_held();
        h.run_steps(5);
    }
}

/// Saves a picture of an Add stroke and a Subtract stroke on a held area of
/// the Basin mode and the Mountains mode, while the pen is down.
#[test]
#[ignore = "gpu"]
fn manual_area_band_while_the_pen_is_down() {
    let _gpu = one_gpu_test();
    let sample = |lon: f64, lat: f64| vale_app::globe::brush::Sample {
        dir: Some(lonlat_to_dir(lon, lat)),
        flow: 0.5,
        radius: BASIN_RADIUS,
    };
    for mode in [Mode::Basin, Mode::Mountains] {
        for paint in [AreaPaint::Add, AreaPaint::Subtract] {
            let mut h = basin_harness(7);
            h.state_mut().globe.brush.mode = mode;
            h.run_steps(2);
            basin_stroke(&mut h, AreaPaint::Add, basin_area_samples());
            h.state_mut().globe.brush.area_paint = paint;
            h.state_mut().globe.pen_down();
            for j in 0..=40 {
                let s = sample(40.0, -50.0 + 1.5 * j as f64);
                h.state_mut().globe.pen_sample(s, std::time::Instant::now());
                h.step();
            }
            for _ in 0..50 {
                std::thread::sleep(std::time::Duration::from_millis(10));
                h.step();
            }
            screenshot::save(&mut h, &format!("area-down-{mode:?}-{paint:?}"));
            h.state_mut().globe.pen_up();
        }
    }
}

/// Saves a picture of an Add stroke and a Subtract stroke of the Polygon
/// brush on a polygon layer, while the pen is down.
#[test]
#[ignore = "gpu"]
fn manual_polygon_brush_band_while_the_pen_is_down() {
    use vale_app::globe::combine::PolygonMode;
    use vale_store::{Feature, Geometry, GeometryKind};
    let _gpu = one_gpu_test();
    for mode in [PolygonMode::Add, PolygonMode::Subtract] {
        let mut doc = Document::sample();
        let id = doc.add_layer(GeometryKind::Polygon);
        for lon in [0.0, 45.0] {
            let ring = vec![
                [lon - 15.0, -15.0],
                [lon + 15.0, -15.0],
                [lon + 15.0, 15.0],
                [lon - 15.0, 15.0],
                [lon - 15.0, -15.0],
            ];
            let feature = Feature::new(Geometry::Polygons(vec![vec![ring]]), Default::default());
            assert!(doc.project.add_feature(id, feature));
        }
        let mut state = AppState::new(doc).unwrap();
        state.headless = true;
        state.select(Some(LayerRef::Vector(id)));
        let mut h = headless::ui_harness_on(state, (640.0, 480.0), 1.0, render_state());
        h.set_render_every_step(true);
        h.run_steps(3);
        let globe = &mut h.state_mut().globe;
        globe.view = GlobeView::centered(15.0, 0.0);
        globe.tool = Tool::PolygonBrush;
        h.run_steps(3);
        h.get_by_label(&format!("{mode:?}")).click();
        h.run_steps(3);
        assert_eq!(h.state().globe.line.polygon_mode, mode);
        h.state_mut().globe.line_down();
        for i in 0..=60 {
            let dir = lonlat_to_dir(5.0, -30.0 + f64::from(i) * 0.75);
            let globe = &mut h.state_mut().globe;
            let pos = globe.project(dir).unwrap();
            globe.line_sample(pos, Some(dir), 1.0);
            h.step();
        }
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(10));
            h.step();
        }
        screenshot::save(&mut h, &format!("polygon-brush-down-{mode:?}"));
        h.state_mut().globe.line_up();
    }
}

/// Adds a height layer with its rivers on.
fn add_height(state: &mut AppState) -> vale_store::RasterId {
    let id = state.add_height();
    state.set_raster_rivers(id, true);
    id
}

/// Each mode paints a layer with no sea or no land, and its stroke has one
/// undo step.
#[test]
#[ignore = "gpu"]
fn each_mode_paints_a_range_with_no_sea_or_no_land() {
    use vale_terrain::Mode::*;
    let _gpu = one_gpu_test();
    let modes = [
        Raise,
        Lower,
        Smooth,
        Flatten,
        Paint,
        Terrace,
        Shape,
        Carve,
        Ridge,
        Deposit,
        Erode,
        Weather,
        Uplift,
        Warp,
        OceanRidge,
        Range,
        Mountains,
        Island,
        Compress,
        Push,
        Noise,
        Basin,
        Seamounts,
        AbyssalHills,
        Margin,
        Hotspot,
        IslandChain,
        Plateau,
        Trench,
        Scarp,
        Coastline,
    ];
    for (min, max) in [(0.0, 3000.0), (200.0, 3000.0), (-6000.0, -200.0)] {
        let range = Elevation::new(min, max).unwrap();
        let mut h = gpu_harness();
        let id = h.state().doc.project.rasters()[0].id;
        let keep = vale_terrain::RangeMode::Keep;
        h.state_mut().set_raster_range(id, range, keep).unwrap();
        h.state_mut().globe.tool = Tool::Brush;
        // The ground is in the middle of the range, with a hill on it.
        let globe = &mut h.state_mut().globe;
        globe.map.fill(range.level((min + max) / 2.0));
        globe.map.set_undo_steps(false);
        globe.map.set_undo_steps(true);
        h.run_steps(3);
        choose_mode(&mut h, Raise);
        pen_stroke_on_the_equator(&mut h);
        let mut still = Vec::new();
        for mode in modes {
            let what = format!("{mode:?} on {min}..{max}");
            choose_mode(&mut h, mode);
            assert_eq!(h.state().globe.brush.mode, mode, "{what}");
            let before = all_levels(&h);
            let after = pen_stroke_on_the_equator(&mut h);
            if after == before {
                still.push(mode);
                continue;
            }
            assert!(h.state_mut().globe.undo(), "{what}");
            settle(&mut h);
            assert!(all_levels(&h) == before, "{what}");
        }
        eprintln!("{min}..{max}: no change from {still:?}");
    }
}

/// The levels of each tile of a heightmap, with the base level in a tile
/// that has no memory.
fn tile_levels(map: &vale_terrain::Heightmap) -> Vec<Vec<u16>> {
    let side = map.face_size().div_ceil(map.tile_size());
    let len = map.tile_size() * map.tile_size();
    (0..vale_terrain::FACES * side * side)
        .map(|i| {
            map.tile(i)
                .map_or_else(|| vec![map.base(); len], <[u16]>::to_vec)
        })
        .collect()
}

/// The tiles of `now` that differ from `want`, as keys.
fn differing_tiles(
    map: &vale_terrain::Heightmap,
    now: &[Vec<u16>],
    want: &[Vec<u16>],
) -> Vec<(usize, usize, usize)> {
    (0..now.len())
        .filter(|&i| now[i] != want[i])
        .map(|i| map.tile_key(i))
        .collect()
}

/// The heightmap of the globe equals `want`, and the project file holds
/// the same tiles.
fn assert_tiles(h: &Harness<'static, AppState>, want: &[Vec<u16>], what: &str) {
    let state = h.state();
    let map = &state.globe.map;
    let wrong = differing_tiles(map, &tile_levels(map), want);
    assert!(wrong.is_empty(), "{what}: tiles {wrong:?} differ");
    let session = state.session.as_ref().unwrap();
    session.wait_for_save();
    let file = session.load_map(&state.doc.project.rasters()[0]).unwrap();
    let wrong = differing_tiles(map, &tile_levels(&file), want);
    assert!(
        wrong.is_empty(),
        "{what}: tiles {wrong:?} of the file differ"
    );
}

/// The globe on the screen equals the globe after a new upload of the
/// heightmap.
fn assert_canvas_matches_map(h: &mut Harness<'static, AppState>, what: &str) {
    settle_canvas(h);
    let shown = lines::canvas_image(h);
    h.state_mut().globe.map.mark_reset();
    settle_canvas(h);
    let fresh = lines::canvas_image(h);
    let wrong = shown
        .pixels()
        .zip(fresh.pixels())
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(wrong, 0, "{what}: {wrong} pixels differ from a new upload");
}

/// A stroke of `mode` along an arc from `lon0`, across many tiles.
fn stroke_across_tiles(h: &mut Harness<'static, AppState>, mode: Mode, lon0: f64) {
    h.state_mut().globe.brush.mode = mode;
    h.run_steps(2);
    let world_km = h.state().globe.world_km;
    h.state_mut().globe.pen_down();
    for i in 0..=40 {
        let t = f64::from(i) / 40.0;
        let (lon, lat) = (lon0 + 30.0 * t, 10.0 * (std::f64::consts::PI * t).sin());
        let sample = vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(lon, lat)),
            flow: 0.5,
            radius: 250.0 / world_km,
        };
        h.state_mut()
            .globe
            .pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    settle(h);
    h.state_mut().save_tick(false, std::time::Instant::now());
    h.state().session.as_ref().unwrap().wait_for_save();
    h.run_steps(2);
}

/// An undo, or with `redo` a redo, of the project file.
fn file_step(h: &mut Harness<'static, AppState>, redo: bool) {
    if redo {
        h.state_mut().redo();
    } else {
        h.state_mut().undo();
    }
    for _ in 0..50 {
        h.state_mut().save_tick(false, std::time::Instant::now());
        h.step();
        if !h.state().stepping() && !h.state().globe.busy() {
            break;
        }
    }
    h.run_steps(3);
}

/// The readback at the end of a stroke brings back each tile of its
/// rectangle, so the strokes, their undo, and their redo keep the heights,
/// in the heightmap, in the project file, and on the globe.
#[test]
#[ignore = "gpu"]
fn strokes_across_tiles_keep_their_heights_through_undo_and_redo() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let mut state = state();
    state.session = Some(Session::open(&dir.path().join("project.gpkg"), &mut state.doc).unwrap());
    let spec = RasterSpec {
        name: "Height".to_string(),
        unit: vale_store::HEIGHT_UNIT.to_string(),
        min: -6000.0,
        max: 6000.0,
        face_size: 2048,
    };
    let id = state.add_raster(spec).unwrap();
    state.select(Some(LayerRef::Raster(id)));
    state.save_waiting().unwrap();
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (1400.0, 1000.0), 1.0, setup);
    h.set_render_every_step(true);
    load(&mut h);
    h.state_mut().globe.tool = Tool::Brush;
    h.state_mut().globe.set_zoom(2.0);
    h.state_mut().globe.view.rot = GlobeView::centered(0.0, 0.0).rot;

    let before = tile_levels(&h.state().globe.map);
    stroke_across_tiles(&mut h, Mode::Raise, -20.0);
    let first = tile_levels(&h.state().globe.map);
    assert_ne!(first, before, "the stroke changes the heightmap");
    assert_tiles(&h, &first, "after the first stroke");
    stroke_across_tiles(&mut h, Mode::Erode, -5.0);
    let second = tile_levels(&h.state().globe.map);
    assert_tiles(&h, &second, "after the second stroke");

    file_step(&mut h, false);
    assert_tiles(&h, &first, "after an undo");
    assert_canvas_matches_map(&mut h, "after an undo");
    file_step(&mut h, false);
    assert_tiles(&h, &before, "after two undos");
    file_step(&mut h, true);
    assert_tiles(&h, &first, "after a redo");
    file_step(&mut h, true);
    assert_tiles(&h, &second, "after two redos");
    assert_canvas_matches_map(&mut h, "after two redos");
}

/// Makes sure that the coarse levels of the smooth field keep the mean of
/// the ground. A tail of texels one level above sea level, with less than
/// half of the texels raised, is sea at each level. A far zoom reads the
/// coarse levels. `VALE_SCREENSHOTS` saves the far and the near view.
#[test]
#[ignore = "gpu"]
fn a_far_zoom_keeps_a_sparse_tail_of_raised_texels_below_the_coast() {
    let _gpu = one_gpu_test();
    let mut h = gpu_harness_of(render_state(), 1.0, 4096);
    show_as(h.state_mut(), RasterDisplay::Bands);
    hide_rivers(h.state_mut());
    h.state_mut().globe.preview.graticule = false;
    let elevation = Elevation::default();
    let sea = elevation.level(0.0);
    let land = h
        .state()
        .globe
        .map
        .bands
        .color_at(elevation.meters(sea + 1));
    let map = &mut h.state_mut().globe.map;
    let n = map.face_size();
    let middle = lonlat_to_dir(4.0, 0.0);
    for face in 0..6 {
        for y in 0..n {
            for x in 0..n {
                let a = angle(map.texel_dir(face, x, y), middle).to_degrees() / 12.0;
                // Up to 35 % of the texels one level above sea level.
                let p = 0.35 * (-a * a).exp();
                let mut z = ((face * n + y) * n + x) as u64;
                z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
                let r = ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64;
                map.set(face, x, y, sea + u16::from(r < p));
            }
        }
    }
    for zoom in [1.0, 16.0] {
        let globe = &mut h.state_mut().globe;
        globe.view = GlobeView::centered(4.0, 0.0);
        globe.view.zoom = zoom;
        load(&mut h);
        screenshot::save(&mut h, &format!("sparse-tail-zoom-{zoom}"));
    }
    let globe = &mut h.state_mut().globe;
    globe.view.zoom = 1.0;
    load(&mut h);
    let img = canvas_image(&mut h);
    let raised = img
        .pixels()
        .filter(|p| close([p[0], p[1], p[2]], land))
        .count();
    assert!(raised < 20, "{raised} pixels of land");
}
