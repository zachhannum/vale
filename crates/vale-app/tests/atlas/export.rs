//! The export form of the atlas.

use crate::*;

/// The rect of the card of the export form on the screen.
fn export_card(h: &Pad) -> Rect {
    let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new(export_form::CARD));
    let rect = h.ctx.memory(|m| m.area_rect(layer.id)).expect("the card");
    h.ctx.layer_transform_to_global(layer).unwrap_or_default() * rect
}

#[test]
fn the_export_form_grows_from_its_middle_and_shows_at_once_with_no_motion() {
    let mut h = pad_with(default_state(), BOARDS[0]);
    let open = |h: &mut Pad| {
        let form = ExportForm::new(h.state());
        h.state_mut().export_form = Some(form);
        h.step();
        export_card(h)
    };
    let first = open(&mut h);
    h.run_steps(20);
    let last = export_card(&h);
    assert_eq!((first.top(), first.width()), (last.top(), last.width()));

    // With motion, the card starts at 90 percent of its width.
    h.state_mut().export_form = None;
    h.state_mut().headless = false;
    h.run_steps(20);
    let first = open(&mut h);
    assert!(first.width() < last.width() * 0.95, "{first:?} {last:?}");
    assert!((first.center().x - last.center().x).abs() < 1.0);
    h.run_steps(40);
    let rest = export_card(&h);
    assert_eq!((rest.top(), rest.width()), (last.top(), last.width()));
}

#[test]
fn export_asks_for_the_file_of_the_spec_of_the_form() {
    let mut h = export_pad(3, 1);
    tap(&mut h, export_form::FORMATS[1]);
    tap(&mut h, export_form::PAGE_CHOICES[1]);
    h.state_mut().actions.clear();
    tap(&mut h, export_form::EXPORT);
    let form = export_form(&h).clone();
    assert_eq!(form.format, ExportFormat::Png);
    let spec = form.spec();
    assert_eq!(spec.pages, [h.state().doc.project.atlas.pages[1].id]);
    assert_eq!(h.state().actions, [Action::ExportDialog(spec)]);
    assert_eq!(h.state().export_options.format, ExportFormat::Png);
}

#[test]
fn an_export_error_shows_in_the_form() {
    let mut h = export_pad(1, 0);
    let s = h.state_mut();
    let pages = s.doc.project.atlas.pages.clone();
    // A folder that does not exist makes the write fail.
    let path = std::path::PathBuf::from("/nonexistent/folder/atlas.pdf");
    let options = ExportOptions::default();
    s.atlas_export = Some(PdfExport::new(s.doc.clone(), path, pages, options).unwrap());
    h.run_steps(4);
    assert!(h.state().atlas_export.is_none());
    assert!(export_form(&h).error.is_some());
}
