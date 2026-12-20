//! The order and the drawing of the layers on the globe.

use crate::*;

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
