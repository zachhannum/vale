//! The input of the Android build: the touches and the soft keyboard.

use crate::*;
use winit::android_input::{TextBuffer, TextEdit};

/// The size of an Android phone and its safe area (top, right, bottom,
/// left), in dp: portrait and landscape with gesture navigation, and
/// landscape with the three buttons at the right.
const ANDROID_PHONES: [((f32, f32), [f32; 4]); 3] = [
    ((412.0, 915.0), [50.0, 0.0, 24.0, 0.0]),
    ((915.0, 412.0), [28.0, 0.0, 24.0, 50.0]),
    ((915.0, 412.0), [28.0, 48.0, 0.0, 50.0]),
];

/// An Android tablet: the device can have a pen, and no pen queue tells a
/// pen from a finger.
fn tablet() -> Pad {
    let h = pad((1280.0, 800.0));
    assert!(!h.state().globe.nav.no_pen);
    h
}

#[test]
fn a_pinch_zooms_the_globe_and_the_flat_view_on_an_android_tablet() {
    let mut h = tablet();
    let zoom = h.state().globe.view.zoom;
    pinch(&mut h, 1);
    let after = h.state().globe.view.zoom;
    assert!((after / zoom - 2.0).abs() < 0.05, "globe: {after}");

    h.state_mut().globe.world_view = vale_app::globe::WorldView::Flat;
    h.run_steps(2);
    let zoom = h.state().globe.flat.zoom;
    pinch(&mut h, 1);
    let after = h.state().globe.flat.zoom;
    assert!((after / zoom - 2.0).abs() < 0.05, "flat: {after}");
}

#[test]
fn a_stylus_has_its_pressure_and_a_finger_has_no_force() {
    use winit::android_input::touch_force;
    use winit::event::Force;
    assert_eq!(touch_force(true, 0.5), Some(Force::Normalized(0.5)));
    assert_eq!(touch_force(false, 0.5), None);
}

/// Android can change the configuration before it gives the first surface.
#[test]
fn an_event_of_the_window_does_not_reach_the_app_before_the_window() {
    use winit::android_input::WindowGate;
    use winit::event::{Event, StartCause, WindowEvent};
    let focused = Event::<()>::WindowEvent {
        window_id: winit::window::WindowId::dummy(),
        event: WindowEvent::Focused(true),
    };
    let mut gate = WindowGate::default();
    assert!(gate.lets_through(&Event::<()>::NewEvents(StartCause::Init)));
    assert!(!gate.lets_through(&focused));
    assert!(gate.lets_through(&Event::<()>::Resumed));
    assert!(gate.lets_through(&focused));
    // The window stays open for the app while it has no surface.
    assert!(gate.lets_through(&Event::<()>::Suspended));
    assert!(gate.lets_through(&focused));
}

/// A text field, and the buffer that the soft keyboard edits.
struct Typing {
    h: Harness<'static, String>,
    buffer: TextBuffer,
}

impl Typing {
    fn new(text: &str) -> Typing {
        let mut h = Harness::new_ui_state(
            |ui, text: &mut String| {
                ui.text_edit_singleline(text);
            },
            text.to_owned(),
        );
        h.run();
        h.get_by_role(egui::accesskit::Role::TextInput).focus();
        h.run();
        h.key_press(egui::Key::End);
        h.run();
        let buffer = TextBuffer::default();
        Typing { h, buffer }
    }

    /// Sends a state of the buffer of Android with the caret at its end, as
    /// winit and egui-winit do. Returns the text of the field.
    fn state(&mut self, text: &str, composition: Option<(usize, usize)>) -> String {
        self.state_at(text, text.encode_utf16().count(), composition)
    }

    fn state_at(&mut self, text: &str, at: usize, composition: Option<(usize, usize)>) -> String {
        for edit in self.buffer.update(text, at, composition) {
            self.edit(edit);
        }
        self.h.run();
        self.h.state().clone()
    }

    fn edit(&mut self, edit: TextEdit) {
        use egui::ImeEvent::{Commit, Preedit};
        match edit {
            TextEdit::Left => self.h.key_press(egui::Key::ArrowLeft),
            TextEdit::Right => self.h.key_press(egui::Key::ArrowRight),
            TextEdit::Backspace => self.h.key_press(egui::Key::Backspace),
            TextEdit::Preedit(text, caret) => {
                let chars = |at: usize| text[..at].chars().count();
                let active_range_chars = caret.map(|(a, b)| chars(a)..chars(b));
                self.h.event(egui::Event::Ime(Preedit {
                    text,
                    active_range_chars,
                }));
            }
            TextEdit::Commit(text) => self.h.event(egui::Event::Ime(Commit(text))),
        }
    }
}

#[test]
fn the_soft_keyboard_types_english_with_a_correction() {
    let mut t = Typing::new("The ");
    assert_eq!(t.state("h", Some((0, 1))), "The h");
    assert_eq!(t.state("helo", Some((0, 4))), "The helo");
    // A space takes the suggestion and ends the composition.
    assert_eq!(t.state("hello ", None), "The hello ");
    assert_eq!(t.state("hello w", Some((6, 7))), "The hello w");
    assert_eq!(t.state("hello world", None), "The hello world");
    // A backspace, and then the keyboard composes the word again.
    assert_eq!(t.state("hello worl", Some((6, 10))), "The hello worl");
    assert_eq!(t.state("hello ", None), "The hello ");
    // The keyboard replaces a word that is not at the caret.
    assert_eq!(t.state("hallo ", None), "The hallo ");
    // A drag on the space bar moves the caret.
    assert_eq!(t.state_at("hallo ", 5, None), "The hallo ");
    assert_eq!(t.state_at("hallo! ", 6, None), "The hallo! ");
}

#[test]
fn the_soft_keyboard_composes_japanese_and_korean() {
    let mut t = Typing::new("");
    assert_eq!(t.state("k", Some((0, 1))), "k");
    assert_eq!(t.state("か", Some((0, 1))), "か");
    assert_eq!(t.state("かわ", Some((0, 2))), "かわ");
    assert_eq!(t.state("川", Some((0, 1))), "川");
    assert_eq!(t.state("川", None), "川");
    assert_eq!(t.state("川한", Some((1, 2))), "川한");
    // One character of the buffer and the start of the next one.
    assert_eq!(t.state("川한그", Some((2, 3))), "川한그");
    // An emoji has two UTF-16 units.
    assert_eq!(t.state("川한그😀", None), "川한그😀");
    assert_eq!(t.state("川한그😀a", Some((5, 6))), "川한그😀a");
    assert_eq!(t.state("川한그😀", None), "川한그😀");
    assert_eq!(t.state("川한그", None), "川한그");
}

#[test]
fn a_composition_shows_its_text_and_its_caret() {
    let mut buffer = TextBuffer::default();
    let preedit = |text: &str, at| TextEdit::Preedit(text.to_owned(), Some((at, at)));
    assert_eq!(buffer.update("かわ", 1, Some((0, 2))), [preedit("かわ", 3)]);
    // The same state again gives no edit.
    assert_eq!(buffer.update("かわ", 1, Some((0, 2))), []);
    // The user cancels the composition.
    assert_eq!(
        buffer.update("", 0, None),
        [TextEdit::Preedit(String::new(), None)]
    );
}

#[test]
fn a_touch_ends_the_composition_and_empties_the_buffer() {
    let mut t = Typing::new("");
    t.state("ab", Some((0, 2)));
    let edit = t.buffer.finish().expect("no composition");
    assert_eq!(edit, TextEdit::Commit("ab".to_owned()));
    t.edit(edit);
    t.buffer.reset();
    t.h.run();
    t.h.key_press(egui::Key::Home);
    t.h.run();
    // A state from before the reset comes late.
    assert_eq!(t.state("ab", Some((0, 2))), "ab");
    assert_eq!(t.state("", None), "ab");
    assert_eq!(t.state("c", Some((0, 1))), "cab");
}

#[test]
fn the_keyboard_does_not_cover_the_focused_field_of_the_raster_form() {
    let mut h = safe_pad((915.0, 412.0), [28.0, 0.0, 24.0, 50.0]);
    open_panel(&mut h, "Layers");
    open_raster_form(&mut h);
    let name = vale_app::ui::raster_form::HIGHEST;
    form_tap(&mut h, name);
    vale_app::keyboard::set_cover(Some(260.0));
    // A frame with no text input hides the keyboard again.
    for frame in 0..5 {
        h.step();
        let ime = h.output().platform_output.ime;
        assert!(ime.is_some(), "frame {frame}");
    }
    let field = control(&h, name).expect(name);
    assert!(field.bottom() <= 412.0 - 260.0, "{field:?}");
    assert!(field.top() >= 28.0, "{field:?}");
    h.ctx.memory_mut(|m| m.stop_text_input());
    h.run_steps(2);
    assert_eq!(h.output().platform_output.ime, None);
    vale_app::keyboard::set_cover(None);
}

#[test]
fn a_finger_draws_on_an_android_phone_and_a_stylus_is_still_a_pen() {
    finger_and_stylus_draw(safe_pad((412.0, 915.0), ANDROID_PHONES[0].1));
}

#[test]
fn a_finger_draws_on_an_android_tablet_and_a_stylus_is_still_a_pen() {
    finger_and_stylus_draw(tablet());
}

fn finger_and_stylus_draw(mut h: Pad) {
    assert!(!h.state().finger_paints());
    h.state_mut().finger_first = true;
    let lines = h.state_mut().doc.add_layer(GeometryKind::Line);
    h.state_mut().select(Some(LayerRef::Vector(lines)));
    h.state_mut().globe.tool = Tool::Line;
    h.run_steps(2);
    assert!(h.state().finger_paints());
    let view = h.state().globe.view;
    let c = h.state().globe.rect.center();
    for (count, force) in [(1, None), (2, Some(0.5))] {
        let y = 50.0 * count as f32;
        drag(&mut h, c + vec2(-60.0, y), c + vec2(60.0, y), force);
        h.run_steps(5);
        assert_eq!(line_features(&h, lines).len(), count, "force: {force:?}");
    }
    assert!(h.state().globe.nav.is_pen(1, Some(0.5)));
    assert_eq!(h.state().globe.view, view);
}

#[test]
#[ignore = "gpu"]
fn the_screenshots_of_an_android_phone_keep_the_controls_in_the_safe_area() {
    let _gpu = one_gpu_test();
    std::fs::create_dir_all("../../target/app").unwrap();
    for (name, ((width, height), [top, right, bottom, left])) in
        ["portrait", "landscape", "three-buttons"]
            .into_iter()
            .zip(ANDROID_PHONES)
    {
        let mut state = state();
        state.globe.set_face_size(64);
        state.add_height();
        let insets = egui::epaint::MarginF32 {
            left,
            right,
            top,
            bottom,
        };
        let safe = Some(egui::SafeAreaInsets(insets));
        let size = (width as f64, height as f64);
        let (image, state) = headless::ui_png_safe(state, size, 1.0, safe, |_| Ok(())).unwrap();
        image
            .save(format!(
                "../../target/app/test-pad-android-phone-{name}.png"
            ))
            .unwrap();
        let controls = &state.pad.controls;
        assert!(controls.len() >= 7, "{name}: {} controls", controls.len());
        let safe = Rect::from_min_max(pos2(left, top), pos2(width - right, height - bottom));
        for c in controls {
            assert!(
                safe.contains_rect(c.rect),
                "{name}: {} is {:?}",
                c.name,
                c.rect
            );
        }
    }
}

/// A pad with the fonts of the app and Silkscreen, which stands for a font
/// of the system, and with the open font picker of the layer Places.
fn font_pad(mut h: Pad) -> (Pad, vale_store::LayerId) {
    let mut fonts = vale_app::fonts::bundled().unwrap();
    let silkscreen = include_bytes!("../data/fonts/Silkscreen-Regular.ttf");
    fonts.register(silkscreen.to_vec()).unwrap();
    h.state_mut().set_fonts(fonts);
    let places = vector(&h, "Places");
    open_fonts(&mut h, places);
    (h, places)
}

fn open_fonts(h: &mut Pad, layer: vale_store::LayerId) {
    let dialog = vale_app::ui::font_dialog::FontDialog::new(FontTarget::Layer(layer));
    h.state_mut().font_dialog = Some(dialog);
    h.run_steps(3);
}

fn font_of(h: &Pad, layer: vale_store::LayerId) -> Option<String> {
    let entry = h.state().doc.entry(layer).unwrap();
    entry.style.label.font.clone()
}

#[test]
fn the_font_picker_lists_the_fonts_of_the_system_and_of_the_project() {
    use vale_app::ui::pad::font_picker::{IN_PROJECT, IN_SYSTEM, row_name};
    let system = |family: &str| row_name(IN_SYSTEM, family);
    let project = |family: &str| row_name(IN_PROJECT, family);
    let tablets = BOARDS.map(|size| (size, [24.0, 0.0, 20.0, 0.0]));
    for (size, safe) in tablets.into_iter().chain(ANDROID_PHONES) {
        let (mut h, places) = font_pad(safe_pad(size, safe));
        let screen = h.ctx.viewport_rect();
        let what = format!("{:?}", screen.size());
        assert!(control(&h, &system("Noto Sans")).is_some(), "{what}");
        assert_eq!(control(&h, &project("Silkscreen")), None, "{what}");
        for c in &h.state().pad.controls {
            let size = c.rect.size();
            assert!(size.x >= 44.0 && size.y >= 44.0, "{what}: {}", c.name);
            assert!(screen.contains_rect(c.rect), "{what}: {}", c.name);
        }
        screenshot::save(&mut h, &format!("pad-font-picker-{}", screen.width()));

        // A pick closes the picker, and the labels take the font.
        tap(&mut h, &system("Silkscreen"));
        assert!(h.state().font_dialog.is_none(), "{what}");
        assert_eq!(font_of(&h, places).as_deref(), Some("Silkscreen"), "{what}");
        open_fonts(&mut h, places);
        assert!(control(&h, &project("Silkscreen")).is_some(), "{what}");
    }
}

#[test]
fn the_font_picker_searches_above_the_keyboard_and_closes_with_no_pick() {
    use vale_app::ui::font_dialog::SEARCH;
    use vale_app::ui::pad::font_picker::{IN_SYSTEM, row_name};
    let (mut h, places) = font_pad(tablet());
    vale_app::keyboard::set_cover(Some(400.0));
    type_text(&mut h, SEARCH, "silk");
    let row = control(&h, &row_name(IN_SYSTEM, "Silkscreen")).unwrap();
    assert!(row.bottom() <= 400.0, "{row:?}");
    assert_eq!(control(&h, &row_name(IN_SYSTEM, "Noto Sans")), None);
    vale_app::keyboard::set_cover(None);

    // The back key, and a tap outside the card.
    vale_app::ui::pad::back(&h.ctx.clone(), h.state_mut());
    assert!(h.state().font_dialog.is_none());
    open_fonts(&mut h, places);
    assert!(h.state().font_dialog.is_some());
    let at = pos2(20.0, 700.0);
    touch(&mut h, egui::TouchPhase::Start, at, None);
    touch(&mut h, egui::TouchPhase::End, at, None);
    h.run_steps(2);
    assert!(h.state().font_dialog.is_none());
    assert_eq!(font_of(&h, places), None);
}

#[test]
fn a_banner_shows_the_copy_of_a_picked_file_and_its_error() {
    use vale_app::files::FileNote;
    let mut h = tablet();
    let system = h.state().system.clone();
    let banner = |h: &mut Pad, note: Option<FileNote>| {
        system.set_file_note(note);
        h.state_mut().poll_system();
        h.run_steps(2);
        h.state().pad.banner
    };
    let copying = FileNote::Copying("Terra.png".into());
    assert!(banner(&mut h, Some(copying)).is_some());
    screenshot::save(&mut h, "pad-file-banner");
    assert!(banner(&mut h, None).is_none());
    assert!(banner(&mut h, Some(FileNote::ImportFailed)).is_some());
    // The error goes after its time.
    let (_, at) = h.state_mut().file_note.as_mut().unwrap();
    *at -= std::time::Duration::from_secs(6);
    h.run_steps(2);
    assert!(h.state().pad.banner.is_none());
    assert_eq!(h.state().file_note, None);
}

/// The iPad has only "Export…", which opens the Files app.
#[test]
fn an_export_form_has_a_button_that_saves_and_a_button_that_shares() {
    use vale_app::ui::export_form::{self, CANCEL, EXPORT, ExportForm, SHARE};
    let tablets = [(1280.0, 800.0), (800.0, 1280.0)].map(|size| (size, [24.0, 0.0, 20.0, 0.0]));
    let small = ((360.0, 740.0), [24.0, 0.0, 24.0, 0.0]);
    let devices = tablets.into_iter().chain(ANDROID_PHONES).chain([small]);
    for (size, safe) in devices {
        for layer in [false, true] {
            let what = format!("{size:?}, layer: {layer}");
            let mut h = safe_pad(size, safe);
            let id = h.state_mut().add_height();
            let open = |h: &mut Pad| {
                let state = h.state_mut();
                if layer {
                    state.open_raster_export(id);
                } else {
                    state.export_form = Some(ExportForm::new(state));
                }
                h.run_steps(3);
            };
            open(&mut h);
            assert_eq!(control(&h, SHARE), None, "{what}");
            h.state_mut().share_button = true;
            h.run_steps(3);

            let export = control(&h, EXPORT).unwrap();
            let share = control(&h, SHARE).unwrap();
            assert!(share.width() >= 44.0 && share.height() >= 44.0, "{what}");
            assert!(share.right() <= export.left(), "{what}");
            let title = match layer {
                true => raster_export_form::TITLE,
                false => export_form::TITLE,
            };
            let texts = painted_texts(&h);
            let at = texts
                .iter()
                .find(|(t, r)| t == title && (r.center().y - share.center().y).abs() < 4.0);
            let at = at.unwrap_or_else(|| panic!("{what}: no title")).1;
            assert!(at.right() <= share.left(), "{what}: {at:?} {share:?}");
            assert!(at.left() >= control(&h, CANCEL).unwrap().right(), "{what}");
            let kind = if layer { "layer" } else { "atlas" };
            screenshot::save(&mut h, &format!("pad-android-export-{kind}-{}", size.0));

            for (name, shares) in [(SHARE, true), (EXPORT, false)] {
                h.state_mut().actions.clear();
                tap(&mut h, name);
                let action = match h.state().actions.as_slice() {
                    [Action::ExportRasterDialog(_)] => Some(true),
                    [Action::ExportDialog(_)] => Some(false),
                    _ => None,
                };
                assert_eq!(action, Some(layer), "{what}: {name}");
                assert_eq!(h.state().to_share_sheet, shares, "{what}: {name}");
            }
        }
    }
}
