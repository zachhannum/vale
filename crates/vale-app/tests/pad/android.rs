//! The input of the Android build: the touches and the soft keyboard.

use crate::*;
use winit::android_input::{TextBuffer, TextEdit};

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
