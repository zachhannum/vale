//! The Settings page of the iPad layout.

use vale_app::settings::{Feature, GraphicsBackend, Settings};
use vale_app::ui::pad::widgets::choice_row_name;
use vale_app::ui::settings_page::{BACKEND, CARD, COPY, SETTINGS};

use crate::*;

#[test]
fn the_worlds_menu_opens_the_page() {
    for size in BOARDS {
        let mut h = pad(size);
        h.state_mut().settings = Settings::start(None, true, false);
        open_worlds(&mut h);
        tap(&mut h, SETTINGS);
        assert!(h.state().pad.worlds.is_none(), "{size:?}");
        assert!(h.state().settings_page.is_some(), "{size:?}");
        let screen = h.state().pad.rects.unwrap().screen;
        for name in [BACKEND, COPY] {
            let rect = control(&h, name).unwrap_or_else(|| panic!("{size:?}: no {name}"));
            assert!(screen.contains_rect(rect), "{size:?}: {name}");
            assert!(rect.width() >= 44.0 && rect.height() >= 44.0, "{name}");
        }
        {
            let _clipboard = one_clipboard_test();
            tap(&mut h, COPY);
            let report = h.state().gpu.report();
            assert_eq!(vale_app::clipboard::get(), Some(report));
        }
        tap(&mut h, BACKEND);
        for backend in GraphicsBackend::ALL {
            let name = choice_row_name(BACKEND, backend.name());
            let rect = control(&h, &name).unwrap_or_else(|| panic!("{size:?}: no {name}"));
            assert!(screen.contains_rect(rect), "{size:?}: {name}");
            assert!(rect.height() >= 44.0, "{name}");
        }
        screenshot::save(&mut h, &format!("settings-menu-{}", size.0));
        tap(
            &mut h,
            &choice_row_name(BACKEND, GraphicsBackend::OpenGl.name()),
        );
        assert_eq!(h.state().settings.backend(), GraphicsBackend::OpenGl);
        assert!(!h.state().settings_page.as_ref().unwrap().menu);
    }
}

#[test]
fn the_start_screen_opens_the_page_and_the_back_key_closes_it() {
    for size in BOARDS {
        let mut h = pad(size);
        h.state_mut().screen = Screen::Browser;
        h.run_steps(2);
        let (settings, new) = (control(&h, SETTINGS), control(&h, NEW_WORLD));
        assert!(!settings.unwrap().intersects(new.unwrap()), "{size:?}");
        tap(&mut h, SETTINGS);
        assert!(h.state().settings_page.is_some(), "{size:?}");
        h.key_press(egui::Key::BrowserBack);
        h.run_steps(2);
        assert!(h.state().settings_page.is_none(), "{size:?}");
        assert_eq!(h.state().screen, Screen::Browser);
    }
}

#[test]
fn a_long_driver_text_wraps_in_the_card() {
    for size in BOARDS {
        let mut h = pad(size);
        let driver = "Adreno Vulkan Driver ".repeat(8).trim().to_owned();
        h.state_mut().gpu.driver = driver.clone();
        h.state_mut().settings_page = Some(Default::default());
        h.run_steps(3);
        let card = h.ctx.memory(|m| m.area_rect(egui::Id::new(CARD))).unwrap();
        let texts = painted_texts(&h);
        let (_, rect) = texts.iter().find(|(text, _)| *text == driver).unwrap();
        assert!(card.contains_rect(*rect), "{size:?}: {rect:?} {card:?}");
        let copy = control(&h, COPY).unwrap();
        assert!(rect.bottom() < copy.top(), "{size:?}");
        assert!(card.contains_rect(copy), "{size:?}");
    }
}

#[test]
fn the_settings_page_has_a_switch_for_each_feature() {
    let rock = Feature::RockLayers;
    for size in BOARDS {
        let mut h = pad(size);
        h.state_mut().settings_page = Some(Default::default());
        h.run_steps(3);
        assert!(!h.state().settings.feature(rock), "{size:?}");
        let rect = control(&h, rock.name()).unwrap();
        assert!(rect.height() >= 44.0, "{size:?}");
        tap(&mut h, rock.name());
        assert!(h.state().settings.feature(rock), "{size:?}");
        h.run_steps(3);
        tap(&mut h, rock.name());
        assert!(!h.state().settings.feature(rock), "{size:?}");
    }
}

#[test]
fn a_short_screen_scrolls_the_page() {
    let ((w, h), safe) = IPHONES[1];
    let mut h = safe_pad((w as f32, h as f32), safe);
    h.state_mut().settings_page = Some(Default::default());
    h.run_steps(3);
    let rock = Feature::RockLayers;
    let screen = h.state().pad.rects.unwrap().screen;
    let from = screen.center() + vec2(0.0, 60.0);
    drag(&mut h, from, from - vec2(0.0, 200.0), None);
    h.run_steps(3);
    let rect = control(&h, rock.name()).unwrap();
    assert!(screen.contains_rect(rect), "{rect:?}");
    tap(&mut h, rock.name());
    assert!(h.state().settings.feature(rock));
}
