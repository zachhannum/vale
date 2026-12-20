//! The glass of the cards and the veil of a scrolled pane.

use crate::*;

/// The red values of a row of pixels near the bottom of a card, inside its
/// round corners. No control is there.
fn card_row(image: &image::RgbaImage, card: Rect) -> Vec<i32> {
    let y = card.bottom() as u32 - 3;
    let (left, right) = (card.left() as u32 + 16, card.right() as u32 - 16);
    let red = |x| i32::from(image.get_pixel(x, y).0[0]);
    (left..right).map(red).collect()
}

fn difference(a: &[i32], b: &[i32]) -> i32 {
    a.iter().zip(b).map(|(a, b)| (a - b).abs()).sum()
}

#[test]
#[ignore = "gpu"]
fn each_card_shows_the_canvas_through_its_glass_and_follows_the_globe() {
    let _gpu = one_gpu_test();
    // Light and dark stripes along the meridians, each 6 degrees wide, so
    // that the edge of a stripe is below each card.
    let mut h = glass_pad(|lon| match (lon / 6.0).floor().rem_euclid(2.0) {
        0.0 => u16::MAX,
        _ => 0,
    });
    let cards = cards(&h);
    assert!(cards.len() >= 6);
    let glass = h.render().unwrap();
    std::fs::create_dir_all("../../target/app").unwrap();
    glass.save("../../target/app/test-pad-glass.png").unwrap();
    h.state_mut().globe.glass = false;
    h.run_steps(2);
    let plain = h.render().unwrap();
    h.state_mut().globe.glass = true;
    h.state_mut().globe.view = GlobeView::centered(3.0, 0.0);
    h.state_mut().globe.view.zoom = 3.0;
    h.run_steps(2);
    let turned = h.render().unwrap();

    for card in cards {
        let row = card_row(&glass, card);
        let width = row.len() as i32;
        assert!(
            difference(&row, &card_row(&plain, card)) > width * 2,
            "{card:?}"
        );
        // A turn of half a stripe moves the stripes below the card.
        assert!(
            difference(&row, &card_row(&turned, card)) > width * 2,
            "{card:?}"
        );
    }
}

#[test]
#[ignore = "gpu"]
fn a_form_and_the_banner_show_the_canvas_through_their_glass() {
    let _gpu = one_gpu_test();
    let mut h = glass_pad(|lon| match (lon / 6.0).floor().rem_euclid(2.0) {
        0.0 => u16::MAX,
        _ => 0,
    });
    let text = "Not enough memory to paint Height".to_string();
    h.state_mut().memory_note = Some((RasterId(0), text));
    h.run_steps(2);
    let banner = h.state().pad.banner.expect("a banner");
    let glass = h.render().unwrap();
    h.state_mut().world_form = Some(WorldForm::properties(&World::default()));
    h.run_steps(3);
    let form = h.ctx.memory(|m| m.area_rect(egui::Id::new("world-form")));
    let form = form.expect("the form");
    let form_glass = h.render().unwrap();
    h.state_mut().globe.glass = false;
    h.run_steps(2);
    let form_plain = h.render().unwrap();
    h.state_mut().world_form = None;
    h.run_steps(3);
    let plain = h.render().unwrap();
    h.state_mut().globe.glass = true;
    h.state_mut().globe.view = GlobeView::centered(3.0, 0.0);
    h.state_mut().globe.view.zoom = 3.0;
    h.run_steps(2);
    let turned = h.render().unwrap();

    let row = card_row(&glass, banner);
    let width = row.len() as i32;
    assert!(difference(&row, &card_row(&plain, banner)) > width * 2);
    assert!(difference(&row, &card_row(&turned, banner)) > width * 2);
    let row = card_row(&form_glass, form);
    let width = row.len() as i32;
    assert!(difference(&row, &card_row(&form_plain, form)) > width * 2);
}

/// The count of the paint callbacks in the last frame. Each glass card has
/// two: its marker and its glass.
fn glass_shapes(h: &Pad) -> usize {
    let shapes = &h.output().shapes;
    let callback = |s: &&egui::epaint::ClippedShape| matches!(s.shape, egui::Shape::Callback(_));
    shapes.iter().filter(callback).count()
}

#[test]
#[ignore = "gpu"]
fn a_lifted_row_is_glass() {
    let _gpu = one_gpu_test();
    let mut h = glass_pad(|_| u16::MAX);
    h.run_steps(30);
    let still = glass_shapes(&h);
    let at = hold(&mut h, "Layer Land");
    assert!(layer_list(&h).lift.is_some());
    h.step();
    // The lifted row adds a marker and its glass.
    assert_eq!(glass_shapes(&h), still + 2);
    touch(&mut h, egui::TouchPhase::End, at, None);
    h.run_steps(3);
}

/// The red values of the bottom row of each card, over a canvas of
/// `level`. `glass`: the cards are glass, else they have a plain fill.
fn glass_rows(glass: bool, level: impl Fn(f64) -> u16) -> (Pad, Vec<Vec<i32>>) {
    let mut h = glass_pad(level);
    h.state_mut().globe.glass = glass;
    h.run_steps(2);
    let image = h.render().unwrap();
    let rows = cards(&h).iter().map(|&c| card_row(&image, c)).collect();
    (h, rows)
}

#[test]
#[ignore = "gpu"]
fn on_glass_the_handle_of_the_dock_joins_the_dock_with_a_smooth_outline() {
    let _gpu = one_gpu_test();
    let mut h = glass_pad(|_| u16::MAX);
    let image = h.render().unwrap();
    std::fs::create_dir_all("../../target/app").unwrap();
    image
        .save("../../target/app/test-pad-glass-handle.png")
        .unwrap();
    let dock = h.state().pad.dock_ui.rect.unwrap();
    let red = |x: f32, y: f32| image.get_pixel(x as u32, y as u32).0[0];
    let (left, middle) = (dock.left(), dock.center().y);
    // The white canvas is grey below the glass.
    assert!(red(left - 40.0, middle) > 240);
    // The capsule of the handle stands out of the left edge of the dock.
    assert!(red(left - 6.0, middle - 20.0) < 160);
    // Past the end of the capsule, the outline curves into the dock.
    assert!(red(left - 1.0, middle + 41.0) < 160);
    // The shadow of the dock darkens the canvas a little there.
    assert!(red(left - 6.0, middle + 60.0) > 200);
}

#[test]
#[ignore = "gpu"]
fn a_glass_card_maps_the_canvas_into_a_band_of_grey() {
    let _gpu = one_gpu_test();
    let (_, plain_black) = glass_rows(false, |_| 0);
    let (_, glass_black) = glass_rows(true, |_| 0);
    let (_, glass_white) = glass_rows(true, |_| u16::MAX);
    for i in 0..glass_black.len() {
        let (plain_black, black, white) = (
            mean(&plain_black[i]),
            mean(&glass_black[i]),
            mean(&glass_white[i]),
        );
        // A dark canvas gets lighter, as the glass has no dark fill. A
        // white canvas stays a mid grey.
        assert!(black > plain_black + 10, "{black} over {plain_black}");
        assert!(white > black + 40 && white < 140, "{white} over {black}");
    }
}

#[test]
#[ignore = "gpu"]
fn a_glass_card_shows_the_canvas_with_a_light_blur() {
    let _gpu = one_gpu_test();
    let stripes = |lon: f64| match (lon / 6.0).floor().rem_euclid(2.0) {
        0.0 => u16::MAX,
        _ => 0,
    };
    let (_, glass) = glass_rows(true, stripes);
    // The stripes show below a card, and the largest step between two
    // pixels is a large part of the range of the row, as the blur is light.
    let sharp = glass
        .iter()
        .filter(|row| {
            let step = row.windows(2).map(|w| (w[0] - w[1]).abs()).max().unwrap();
            let range = row.iter().max().unwrap() - row.iter().min().unwrap();
            range > 30 && step as f32 > 0.08 * range as f32
        })
        .count();
    // A card can be too small for an edge of a stripe below its rim.
    assert!(sharp * 2 > glass.len(), "{sharp} of {}", glass.len());
}

/// The layout on the GPU with 16 more line layers and the Layers panel
/// open, after a drag of `dy` points on the list, on a screen of `size`.
/// `glass`: the cards are glass.
fn scrolled_layers(size: (f32, f32), glass: bool, dy: f32) -> Pad {
    let mut h = gpu_pad(size);
    h.state_mut().globe.glass = glass;
    for _ in 0..16 {
        h.state_mut().doc.add_layer(vale_store::GeometryKind::Line);
    }
    h.run_steps(2);
    open_panel(&mut h, "Layers");
    let mut left = dy;
    while left > 0.0 {
        let card = panel(&h, Panel::Layers).unwrap();
        let step = left.min(card.height() * 0.5);
        let from = pos2(card.center().x, card.bottom() - 60.0);
        drag(&mut h, from, from - vec2(0.0, step), None);
        left -= step;
    }
    for _ in 0..30 {
        h.step();
    }
    h
}

/// The largest step between two pixels side by side in the row of the
/// layer `name`, over the middle of its height. The pixels are between the
/// title of the header and its buttons, from 100 to 200 points from the
/// left of the card, where the name of the layer is.
fn row_step(h: &Pad, image: &image::RgbaImage, name: &str) -> i32 {
    let row = layer_row(h, name).unwrap();
    let card = panel(h, Panel::Layers).unwrap();
    let y = row.center().y as u32;
    let x = (card.left() + 100.0) as u32..(card.left() + 200.0) as u32;
    let red = |x: u32| i32::from(image.get_pixel(x, y).0[0]);
    x.clone()
        .zip(x.skip(1))
        .map(|(a, b)| (red(a) - red(b)).abs())
        .max()
        .unwrap()
}

#[test]
#[ignore = "gpu"]
fn a_scrolled_pane_blurs_and_fades_its_content_under_the_header() {
    let _gpu = one_gpu_test();
    let mut h = scrolled_layers(BOARDS[0], true, 0.0);
    let still = h.render().unwrap();
    // Without a scroll, the first rows are sharp below the header.
    assert!(row_step(&h, &still, "Lines 16") > 60);

    let mut h = scrolled_layers(BOARDS[0], true, 140.0);
    let image = h.render().unwrap();
    std::fs::create_dir_all("../../target/app").unwrap();
    image.save("../../target/app/test-pad-veil.png").unwrap();
    // Between the title of the header and its buttons, the row below the
    // header has no sharp edge.
    let card = panel(&h, Panel::Layers).unwrap();
    let strip = |image: &image::RgbaImage| {
        let y = (card.top() + 26.0) as u32;
        let x = (card.left() + 100.0) as u32..(card.left() + 200.0) as u32;
        let red: Vec<i32> = x.map(|x| i32::from(image.get_pixel(x, y).0[0])).collect();
        let step = red.windows(2).map(|w| (w[0] - w[1]).abs()).max().unwrap();
        let range = red.iter().max().unwrap() - red.iter().min().unwrap();
        (step, range)
    };
    let (still_step, still_range) = strip(&still);
    assert!(
        still_step < 4 && still_range < 6,
        "{still_step} {still_range}"
    );
    let (step, _) = strip(&image);
    assert!(step < 25, "{step}");
    // The rows lower in the pane stay sharp.
    let names: Vec<String> = layer_names(&h);
    let low = names
        .iter()
        .find(|name| {
            layer_row(&h, name)
                .is_some_and(|r| r.center().y > card.top() + 160.0 && r.bottom() < card.bottom())
        })
        .unwrap();
    assert!(row_step(&h, &image, low) > 60);
}

/// Pictures of the veil over the panel of the layer Places, in
/// `target/app`.
#[test]
#[ignore = "gpu"]
fn manual_the_veil_over_the_panel_of_a_layer() {
    let _gpu = one_gpu_test();
    std::fs::create_dir_all("../../target/app").unwrap();
    for size in [BOARDS[0], BOARDS[3]] {
        for dy in [0.0f32, 120.0, 240.0, 360.0] {
            let mut h = gpu_pad(size);
            h.state_mut().globe.glass = true;
            h.run_steps(2);
            open_panel(&mut h, "Layers");
            tap(&mut h, "Open Places");
            let mut left = dy;
            while left > 0.0 {
                let card = panel(&h, Panel::Layers).unwrap();
                let step = left.min(card.height() * 0.4);
                let from = pos2(card.left() + 20.0, card.bottom() - 60.0);
                drag(&mut h, from, from - vec2(0.0, step), None);
                left -= step;
            }
            for _ in 0..30 {
                h.step();
            }
            let image = h.render().unwrap();
            let name = format!("veil-layer-{}-{dy}", size.0);
            image.save(format!("../../target/app/{name}.png")).unwrap();
        }
    }
}

/// Pictures of the veil over the tiles of the Toolbox panel, in
/// `target/app`.
#[test]
#[ignore = "gpu"]
fn manual_the_veil_over_the_tiles_of_the_toolbox() {
    let _gpu = one_gpu_test();
    std::fs::create_dir_all("../../target/app").unwrap();
    for size in [(1194.0, 560.0), BOARDS[3]] {
        for dy in [50.0, 110.0, 170.0] {
            let mut h = gpu_pad(size);
            h.state_mut().globe.glass = true;
            h.run_steps(2);
            open_panel(&mut h, "Toolbox");
            let card = panel(&h, Panel::Toolbox).unwrap();
            let from = pos2(card.center().x, card.bottom() - 40.0);
            drag(&mut h, from, from - vec2(0.0, dy), None);
            for _ in 0..30 {
                h.step();
            }
            let image = h.render().unwrap();
            let name = format!("veil-toolbox-{}-{dy}", size.0);
            image.save(format!("../../target/app/{name}.png")).unwrap();
        }
    }
}

/// Pictures of the veil in the dock and in the sheet, on glass and on a
/// plain fill, in `target/app`.
#[test]
#[ignore = "gpu"]
fn manual_the_veil_of_a_scrolled_pane() {
    let _gpu = one_gpu_test();
    std::fs::create_dir_all("../../target/app").unwrap();
    for size in [BOARDS[0], BOARDS[3]] {
        for glass in [true, false] {
            // The last scroll puts the card of the collection World under
            // the header.
            for dy in [70.0, 140.0, 780.0] {
                let mut h = scrolled_layers(size, glass, dy);
                let image = h.render().unwrap();
                let name = format!(
                    "veil-{}-{}-{dy}",
                    size.0,
                    ["plain", "glass"][usize::from(glass)]
                );
                image.save(format!("../../target/app/{name}.png")).unwrap();
            }
        }
    }
}

#[test]
#[ignore = "gpu"]
fn the_glass_of_a_card_shows_the_visible_vector_layers_in_the_draw_order() {
    use vale_store::{Feature, Geometry};
    let _gpu = one_gpu_test();
    let mut h = glass_pad(|_| 0);
    // A red polygon covers the side of the globe that faces the view.
    let state = h.state_mut();
    let polygon = state.doc.add_layer(GeometryKind::Polygon);
    let ring = vec![[-80.0, -70.0], [80.0, -70.0], [80.0, 70.0], [-80.0, 70.0]];
    let feature = Feature::new(Geometry::Polygons(vec![vec![ring]]), Default::default());
    assert!(state.doc.project.add_feature(polygon, feature));
    let style = &mut state.doc.entry_mut(polygon).unwrap().style;
    style.set_fill(Some(vale_style::Color::rgb(255, 0, 0)));
    state.touch();
    h.run_steps(2);
    let cards = cards(&h);
    // The red values below the cards, with the polygon shown and hidden.
    let reds = |h: &mut Pad, shown: bool| {
        h.state_mut().set_layer_visible(polygon, shown);
        h.run_steps(2);
        let image = h.render().unwrap();
        let rows: Vec<_> = cards.iter().map(|card| card_row(&image, *card)).collect();
        rows.concat()
    };
    let (red, plain) = (reds(&mut h, true), reds(&mut h, false));
    let width = red.len() as i32;
    assert!(difference(&red, &plain) > width * 20);
    assert!(red.iter().zip(&plain).all(|(r, p)| r >= p));

    // The flat view has the polygon in the glass too. A close view puts
    // the polygon below the cards.
    h.state_mut().globe.world_view = WorldView::Flat;
    h.state_mut().globe.flat.zoom = 3.0;
    let (red, plain) = (reds(&mut h, true), reds(&mut h, false));
    assert!(difference(&red, &plain) > width * 2);
    h.state_mut().globe.flat.zoom = 1.0;
    h.state_mut().globe.world_view = WorldView::Globe;

    // A raster mask cuts the polygon in the glass too. The whole world is
    // below sea level, so a mask of the sea keeps the polygon, and a mask
    // of the land leaves nothing.
    let raster = (h.state().doc.project.layers().iter())
        .find(|l| matches!(l.kind, LayerKind::Raster(_)))
        .unwrap()
        .id;
    let mask = |h: &mut Pad, min, max| {
        let state = h.state_mut();
        let style = &mut state.doc.entry_mut(polygon).unwrap().style.style;
        style.mask = Some(vale_style::Mask::Raster {
            layer: raster,
            min,
            max,
            offset: 0.0,
        });
        state.sync_globe();
    };
    let (red, plain) = (reds(&mut h, true), reds(&mut h, false));
    mask(&mut h, None, Some(0.0));
    let sea = reds(&mut h, true);
    assert!(difference(&sea, &plain) > width * 20);
    assert!(difference(&sea, &red) <= width * 2);
    mask(&mut h, Some(0.0), None);
    assert!(difference(&reds(&mut h, true), &plain) <= width);
    let state = h.state_mut();
    state.doc.entry_mut(polygon).unwrap().style.style.mask = None;
    state.sync_globe();

    // A raster layer above the polygon hides it.
    let world = h.state().doc.project.world_collection();
    let top = h.state().doc.project.layers().len() - 1;
    assert!(h.state_mut().move_in_collection(world, raster, top));
    let (red, plain) = (reds(&mut h, true), reds(&mut h, false));
    assert!(difference(&red, &plain) <= width);
}

/// The contrast ratio of two colors, as WCAG defines it.
fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let luminance = |c: [u8; 3]| {
        let linear = c.map(|v| {
            let v = f64::from(v) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
#[ignore = "gpu"]
fn text_on_a_card_is_easy_to_read_over_a_white_canvas() {
    let _gpu = one_gpu_test();
    let mut h = glass_pad(|_| u16::MAX);
    let image = h.render().unwrap();
    let c = h.state().globe.rect.center();
    let canvas = image.get_pixel(c.x as u32, c.y as u32).0;
    assert!(canvas[..3].iter().all(|v| *v > 240), "{canvas:?}");
    for card in cards(&h) {
        // The glass behind the text: the median of the row through the
        // middle of the card, where the text is. Text is a small part of
        // the row.
        let y = card.center().y as u32;
        let mut row: Vec<[u8; 3]> = (card.left() as u32 + 16..card.right() as u32 - 16)
            .map(|x| {
                let p = image.get_pixel(x, y).0;
                [p[0], p[1], p[2]]
            })
            .collect();
        row.sort_by_key(|p| p[0]);
        let fill = row[row.len() / 2];
        // The canvas shows through the card.
        assert!(fill[0] > 55, "{card:?}: {fill:?}");
        for text in [theme::TEXT, theme::MUTE, theme::WARN] {
            let ratio = contrast([text.r(), text.g(), text.b()], fill);
            assert!(ratio >= 4.5, "{card:?}: {ratio:.2} for {text:?}");
        }
    }
}

#[test]
#[ignore = "gpu"]
fn manual_the_glass_knob_of_a_held_slider() {
    // A phone has 3 pixels per point.
    for (board, scale, tag) in [(BOARDS[0], 1.0, ""), (BOARDS[3], 3.0, "-phone")] {
        let mut h = gpu_pad_at(board, scale);
        tap(&mut h, "Brush settings");
        h.run_steps(3);
        screenshot::save(&mut h, &format!("slider-rest{tag}"));
        for (name, step) in [
            ("Brush size", vec2(-30.0, 0.0)),
            (STRIP_SIZE, vec2(0.0, 30.0)),
        ] {
            let from = control(&h, name).unwrap().center();
            touch(&mut h, egui::TouchPhase::Start, from, None);
            h.step();
            touch(&mut h, egui::TouchPhase::Move, from + step, None);
            h.run_steps(12);
            let file = if name == STRIP_SIZE {
                "slider-held-card"
            } else {
                "slider-held"
            };
            screenshot::save(&mut h, &format!("{file}{tag}"));
            touch(&mut h, egui::TouchPhase::End, from + step, None);
            h.run_steps(12);
        }
    }
}

#[test]
#[ignore = "gpu"]
fn manual_the_glass_thumb_of_a_dragged_segmented_control() {
    use vale_app::ui::pad::height_range::MODES;
    let mut h = gpu_pad(BOARDS[0]);
    open_range(&mut h);
    screenshot::save(&mut h, "segments-rest");
    let from = control(&h, MODES[0]).unwrap().center();
    let to = control(&h, MODES[1]).unwrap().center();
    touch(&mut h, egui::TouchPhase::Start, from, None);
    h.step();
    screenshot::save(&mut h, "segments-held");
    for i in 1..=3 {
        touch(
            &mut h,
            egui::TouchPhase::Move,
            from.lerp(to, i as f32 / 6.0),
            None,
        );
        h.step();
    }
    h.run_steps(2);
    screenshot::save(&mut h, "segments-drag");
    touch(&mut h, egui::TouchPhase::Move, to, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, to, None);
    h.run_steps(30);
    screenshot::save(&mut h, "segments-chosen");
}
