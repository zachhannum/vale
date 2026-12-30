//! The world menu, its sheets, the banner, and the View popover of the
//! desktop layout.

use eframe::egui::{self, Rect};
use egui_kittest::kittest::Queryable;
use vale_app::build_info::BuildInfo;
use vale_app::globe::WorldView;
use vale_app::projects::Locations;
use vale_app::session::Session;
use vale_app::ui::desk::command::{Command, Item, Menu};
use vale_app::ui::desk::menu::{ITEM, MENU_PAD};
use vale_app::ui::desk::{Platform, Theme, frame, sheets, view_control};
use vale_app::ui::pad::readout::SAVE_FAILED;
use vale_app::ui::pad::{
    GRATICULE, OVERLAY_OPACITY, OVERLAY_SETTINGS, PLAIN_ROCK, PROJECTION, RECENTER, RESET,
    ROCK_OVERLAY,
};
use vale_app::ui::world_form::{self, FormMode};
use vale_app::ui::{Action, Workspace};
use vale_app::ui::{about, export_form};
use vale_shell::pad::widgets::HIGHLIGHT_INSET;

use crate::{Desk, WINDOW, desk, desk_with, painted_texts, state};

/// The worlds of the folder of the projects of `world_menu`.
const WORLDS: [&str; 3] = ["Aldmere", "Pebble", "Thessaly"];

/// A sample world in a folder with three world files. The first file is
/// the open world.
fn world_menu(dir: &tempfile::TempDir) -> Desk {
    let mut s = state();
    for name in WORLDS {
        let path = dir.path().join(format!("{name}.gpkg"));
        drop(Session::open(&path, &mut s.doc).unwrap());
    }
    s.projects = Locations::single(dir.path());
    let path = dir.path().join("Aldmere.gpkg");
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    s.desk.menu.toggle_world();
    desk_with(s, WINDOW)
}

/// Clicks the item of the menu with the name `name`.
fn click(h: &mut Desk, name: &str) {
    h.get_by_label(name).click();
    h.run_steps(3);
}

#[test]
fn the_world_menu_holds_the_worlds_and_the_commands_of_the_world() {
    let dir = tempfile::tempdir().unwrap();
    let h = world_menu(&dir);
    let card = h.state().desk.menu.rects[0];
    let mut names: Vec<String> = WORLDS.iter().map(|w| w.to_string()).collect();
    let commands = [
        Command::NewWorld,
        Command::WorldProperties,
        Command::Save,
        Command::AllWorlds,
        Command::OpenWorld,
        Command::Export,
    ];
    names.extend(commands.iter().map(|c| c.name().to_string()));
    let mut last = card.top();
    for name in &names {
        let row = h.get_by_label(name).rect();
        assert!(card.contains_rect(row), "{name}: {row:?} {card:?}");
        assert!(row.top() >= last, "{name} is in order");
        last = row.bottom();
    }
    let texts = painted_texts(&h);
    for command in commands {
        let key = command.key().expect("each command has a key");
        assert!(
            texts.contains(&key.label(Platform::default())),
            "{command:?}"
        );
    }
    assert_eq!(
        Menu::World.items(Workspace::Globe).first(),
        Some(&Item::Worlds)
    );
}

#[test]
fn the_items_of_a_menu_have_padding_and_fit_in_the_card() {
    for theme in [Theme::Stone, Theme::Fog] {
        let dir = tempfile::tempdir().unwrap();
        let mut h = world_menu(&dir);
        h.state_mut().desk.theme = theme;
        h.run_steps(2);
        let card = h.state().desk.menu.rects[0];
        let inner = card.shrink(MENU_PAD);
        let export = h.get_by_label(Command::Export.name()).rect();
        assert_eq!(export.height(), ITEM);
        assert_eq!(export.left(), inner.left(), "{theme:?}");
        assert_eq!(export.right(), inner.right(), "{theme:?}");
        assert!((export.bottom() - inner.bottom()).abs() < 0.5, "{theme:?}");
        let first = h.get_by_label(WORLDS[0]).rect();
        assert!((first.top() - inner.top()).abs() < 0.5, "{theme:?}");
    }
}

#[test]
fn the_item_under_the_pointer_has_a_capsule_highlight() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = world_menu(&dir);
    let row = h.get_by_label(Command::Export.name()).rect();
    h.event(egui::Event::PointerMoved(row.center()));
    h.run_steps(2);
    let capsule = highlights(&h)
        .into_iter()
        .find(|(rect, _)| *rect == row)
        .expect("a highlight at the item");
    assert_eq!(capsule.1, row.height() / 2.0);
}

/// The filled rectangles of the last frame, with their corner radius.
fn highlights(h: &Desk) -> Vec<(Rect, f32)> {
    fn visit(shape: &egui::Shape, out: &mut Vec<(Rect, f32)>) {
        match shape {
            egui::Shape::Rect(r) if r.fill != egui::Color32::TRANSPARENT => {
                out.push((r.rect, f32::from(r.corner_radius.nw)));
            }
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| visit(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in &h.output().shapes {
        visit(&clipped.shape, &mut out);
    }
    out
}

#[test]
fn new_world_and_world_properties_open_the_world_form_as_a_sheet() {
    for (command, mode) in [
        (Command::NewWorld, FormMode::New),
        (Command::WorldProperties, FormMode::Properties),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut h = world_menu(&dir);
        click(&mut h, command.name());
        assert!(!h.state().desk.menu.world);
        let form = h.state().world_form.as_ref().expect("the world form");
        assert_eq!(form.mode, mode);
        let card = h.ctx.memory(|m| m.area_rect(egui::Id::new("world-form")));
        let card = card.expect("the sheet of the form");
        let rects = h.state().desk.rects.unwrap();
        assert!(card.top() > rects.title_bar.bottom(), "{card:?}");
        assert!((card.center().x - WINDOW.0 / 2.0).abs() < 1.0, "{card:?}");
    }
}

#[test]
fn save_saves_the_world_and_all_worlds_shows_the_start_screen() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = world_menu(&dir);
    click(&mut h, Command::Save.name());
    assert_eq!(h.state().actions.last(), Some(&Action::Save));
    h.state_mut().desk.menu.toggle_world();
    h.run_steps(2);
    click(&mut h, Command::AllWorlds.name());
    assert_eq!(h.state().actions.last(), Some(&Action::ShowProjects));

    // With no file of the world, there is nothing to save.
    let h = desk();
    assert!(!Command::Save.enabled(h.state()));
}

#[test]
fn a_world_of_the_menu_opens() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = world_menu(&dir);
    click(&mut h, "Pebble");
    let path = dir.path().join("Pebble.gpkg");
    assert_eq!(h.state().actions.last(), Some(&Action::OpenWorld(path)));
    assert!(!h.state().desk.menu.world);
}

#[test]
fn open_world_opens_the_list_of_the_worlds() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = world_menu(&dir);
    click(&mut h, Command::OpenWorld.name());
    assert!(!h.state().desk.menu.world);
    assert!(h.state().desk.menu.open_list.is_some());
    assert!(
        painted_texts(&h)
            .iter()
            .any(|t| t == sheets::OPEN_WORLD_TITLE)
    );
    for name in WORLDS {
        assert!(h.query_by_label(name).is_some(), "{name}");
    }
    click(&mut h, "Thessaly");
    let path = dir.path().join("Thessaly.gpkg");
    assert_eq!(h.state().actions.last(), Some(&Action::OpenWorld(path)));
    assert!(h.state().desk.menu.open_list.is_none());

    // Command+O opens the list too.
    let mut h = desk();
    assert!(Command::OpenWorld.run(h.state_mut()));
    h.run_steps(2);
    assert!(h.state().desk.menu.open_list.is_some());
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(h.state().desk.menu.open_list.is_none());
}

#[test]
fn export_opens_the_export_form_as_a_sheet() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = world_menu(&dir);
    click(&mut h, Command::Export.name());
    assert!(h.state().export_form.is_some());
    let card = h.ctx.memory(|m| m.area_rect(egui::Id::new("export-form")));
    let card = card.expect("the sheet of the form");
    let rects = h.state().desk.rects.unwrap();
    assert!(card.top() > rects.title_bar.bottom(), "{card:?}");
    assert!(card.bottom() <= WINDOW.1, "{card:?}");
}

#[test]
fn the_banner_of_a_failed_save_shows() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = world_menu(&dir);
    h.state_mut().desk.menu.world = false;
    h.run_steps(2);
    assert!(!painted_texts(&h).iter().any(|t| t == SAVE_FAILED));
    h.state_mut().fail_save();
    h.run_steps(2);
    assert!(painted_texts(&h).iter().any(|t| t == SAVE_FAILED));
    let banner = h.state().pad.banner.expect("the banner");
    let rects = h.state().desk.rects.unwrap();
    assert!(banner.top() > rects.title_bar.bottom());
    assert!(rects.free.contains_rect(banner), "{banner:?}");
}

#[test]
fn the_view_popover_shows_and_hides_the_rock_overlay() {
    let mut h = desk();
    click(&mut h, view_control::VIEW);
    assert!(h.query_by_label(ROCK_OVERLAY).is_none());
    let state = h.state_mut();
    let id = state.add_height();
    assert_eq!(state.set_rock_detail(id, Some(2)), Ok(true));
    h.run_steps(2);
    let popover = h.state().desk.view.popover.unwrap();
    assert!(popover.contains_rect(h.get_by_label(ROCK_OVERLAY).rect()));
    assert!(!h.state().globe.rock_overlay());
    click(&mut h, ROCK_OVERLAY);
    assert!(h.state().globe.rock_overlay());
    assert!(h.query_by_label(PLAIN_ROCK).is_none());
    click(&mut h, OVERLAY_SETTINGS);
    let card = h.state().desk.view.list.unwrap();
    for name in [OVERLAY_OPACITY, PLAIN_ROCK] {
        assert!(card.contains_rect(h.get_by_label(name).rect()), "{name}");
    }
    click(&mut h, PLAIN_ROCK);
    assert!(h.state().globe.preview.rock_look.plain);
    crate::screenshot::save(&mut h, "desk-overlay-settings");
    click(&mut h, ROCK_OVERLAY);
    assert!(!h.state().globe.rock_overlay());
}

#[test]
fn the_view_control_opens_the_view_popover() {
    let mut h = desk();
    click(&mut h, view_control::VIEW);
    assert!(h.state().pad.view_menu);
    assert!(h.query_by_label(GRATICULE).is_some());
    for name in [PROJECTION, RECENTER, RESET] {
        assert!(h.query_by_label(name).is_none(), "{name} on the globe");
    }
    let before = h.state().globe.preview.graticule;
    click(&mut h, GRATICULE);
    assert_ne!(h.state().globe.preview.graticule, before);

    h.state_mut().globe.world_view = WorldView::Flat;
    h.run_steps(2);
    for name in [GRATICULE, PROJECTION, RECENTER, RESET] {
        assert!(h.query_by_label(name).is_some(), "{name} in the flat view");
    }
    let popover = h.state().desk.view.popover.unwrap();
    let control = h.state().desk.view.button.unwrap();
    assert!(popover.bottom() < control.top());
    click(&mut h, PROJECTION);
    assert!(h.state().pad.view_list.is_some());
    assert!(h.state().desk.view.list.is_some());

    // The row closes its list again.
    click(&mut h, PROJECTION);
    assert!(h.state().pad.view_list.is_none() && h.state().pad.view_menu);
    click(&mut h, PROJECTION);
    assert!(h.state().pad.view_list.is_some());

    // A click on the canvas closes the list, and the next one closes the
    // popover.
    let free = h.state().desk.rects.unwrap().free;
    let button = |pressed| egui::Event::PointerButton {
        pos: free.center(),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    for open in [true, false] {
        h.event(egui::Event::PointerMoved(free.center()));
        h.event(button(true));
        h.step();
        h.event(button(false));
        h.run_steps(2);
        assert!(h.state().pad.view_list.is_none());
        assert_eq!(h.state().pad.view_menu, open);
    }
}

#[test]
fn the_world_menu_is_in_the_title_bar() {
    let mut h = desk();
    click(&mut h, frame::WORLD_MENU);
    assert!(h.state().desk.menu.world);
    for command in [Command::NewWorld, Command::OpenWorld, Command::Export] {
        assert!(h.query_by_label(command.name()).is_some(), "{command:?}");
    }
}

/// The rects of the paint callbacks of the last frame: the glass and its
/// markers.
fn glass_rects(h: &Desk) -> Vec<Rect> {
    let shapes = &h.output().shapes;
    shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Callback(c) => Some(c.rect),
            _ => None,
        })
        .collect()
}

#[test]
fn the_docks_the_rail_the_view_control_the_title_bar_and_the_menus_are_glass() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = world_menu(&dir);
    h.state_mut().globe.format = Some(eframe::wgpu::TextureFormat::Bgra8Unorm);
    h.state_mut().globe.glass = true;
    h.state_mut().pad.view_menu = true;
    h.run_steps(3);
    let glass = glass_rects(&h);
    let state = h.state();
    let rects = state.desk.rects.unwrap();
    let mut surfaces = vec![
        ("left dock", rects.left_dock.unwrap()),
        ("right dock", rects.right_dock.unwrap()),
        ("rail", state.desk.rail.rect.unwrap()),
        ("world menu", state.desk.menu.rects[0]),
        ("View popover", state.desk.view.popover.unwrap()),
    ];
    for (name, rect) in surfaces.drain(..) {
        assert!(glass.contains(&rect), "{name}: {rect:?} {glass:?}");
    }
    let view = state.desk.view.button.unwrap();
    assert!(
        glass
            .iter()
            .any(|g| g.contains_rect(view) && g.height() == rects.view_control.height()),
        "view control"
    );
    // One capsule below the controls at the left, and one below the button
    // of the right dock.
    let mut title: Vec<Rect> = glass
        .iter()
        .filter(|g| rects.title_bar.contains_rect(**g) && g.height() == 32.0)
        .copied()
        .collect();
    title.dedup();
    assert_eq!(title.len(), 2, "the controls of the title bar: {title:?}");
    let world = state.desk.frame.world_menu_rect.unwrap();
    assert!(title[0].contains_rect(world));
}

/// The pictures of each menu and popover in both themes, with an item under
/// the pointer, on the GPU. They go to `target/app/test-desk-*.png` with
/// `VALE_SCREENSHOTS` set.
#[test]
#[ignore = "gpu"]
fn manual_the_menus_in_both_themes() {
    use vale_app::headless;
    let dir = tempfile::tempdir().unwrap();
    for theme in [Theme::Stone, Theme::Fog] {
        let name = format!("{theme:?}").to_lowercase();
        let shot = |prepare: &dyn Fn(&mut vale_app::ui::AppState), hover: &str, file: &str| {
            let mut s = state();
            for world in WORLDS {
                let path = dir.path().join(format!("{world}.gpkg"));
                if !path.exists() {
                    drop(Session::open(&path, &mut s.doc).unwrap());
                }
            }
            s.projects = Locations::single(dir.path());
            let path = dir.path().join("Aldmere.gpkg");
            s.session = Some(Session::open(&path, &mut s.doc).unwrap());
            s.desk.theme = theme;
            prepare(&mut s);
            let setup = egui_kittest::wgpu::default_wgpu_setup();
            let mut h =
                headless::ui_harness(s, (f64::from(WINDOW.0), f64::from(WINDOW.1)), 2.0, setup);
            h.run_steps(4);
            let at = (!hover.is_empty())
                .then(|| {
                    h.query_all_by_label(hover)
                        .last()
                        .map(|n| n.rect().center())
                })
                .flatten();
            if let Some(at) = at {
                h.event(egui::Event::PointerMoved(at));
            }
            h.run_steps(8);
            crate::screenshot::save(&mut h, &format!("desk-{file}-{name}"));
        };
        shot(
            &|s| s.desk.menu.toggle_world(),
            Command::OpenWorld.name(),
            "world-menu",
        );
        shot(
            &|s| s.desk.menu.toggle_world(),
            Command::Export.name(),
            "world-menu-last",
        );
        for menu in Menu::ALL {
            let hover = match menu {
                Menu::World => Command::NewWorld.name(),
                Menu::Edit => Command::Clear.name(),
                Menu::View => "Hide left dock",
                Menu::Tools => "Measure",
                Menu::Panels => "Reset panels",
                Menu::Help => Command::About.name(),
            };
            let file = format!("menu-{}", menu.name().to_lowercase());
            shot(
                &|s| {
                    s.desk.platform = Platform::Linux;
                    s.desk.menu.toggle();
                    s.desk.menu.menu = Some(menu);
                },
                hover,
                &file,
            );
        }
        shot(&|s| s.pad.view_menu = true, GRATICULE, "view-globe");
        shot(
            &|s| {
                s.globe.world_view = WorldView::Flat;
                s.pad.view_menu = true;
            },
            RECENTER,
            "view-flat",
        );
        shot(
            &|s| {
                s.desk.menu.open_worlds([
                    dir.path().join("Pebble.gpkg"),
                    dir.path().join("Thessaly.gpkg"),
                    dir.path().join("Aldmere.gpkg"),
                ])
            },
            "Pebble",
            "open-world",
        );
        shot(
            &|s| s.export_form = Some(vale_app::ui::export_form::ExportForm::new(s)),
            "",
            "export",
        );
        shot(
            &|s| {
                s.world_form = Some(vale_app::ui::world_form::WorldForm::properties(
                    &s.doc.project.world,
                ))
            },
            "",
            "world-form",
        );
        shot(&|s| s.fail_save(), "", "banner");
    }
}

/// The space that the highlight of each control of a card keeps from each
/// edge of the card.
const INSET: f32 = 6.0;

/// Checks that the highlight of each control of `names` in `card` is
/// `INSET` inside it. A highlight is `HIGHLIGHT_INSET` inside the touch area.
fn controls_are_inside(h: &Desk, card: Rect, names: &[&str], what: &str) {
    for name in names {
        let nodes: Vec<Rect> = (h.query_all_by_label(name))
            .map(|n| n.rect())
            .filter(|r| card.intersects(*r))
            .collect();
        assert!(!nodes.is_empty(), "{what}: {name} is in the card");
        for r in nodes {
            assert!(
                card.shrink(INSET - HIGHLIGHT_INSET - 0.5).contains_rect(r),
                "{what}: {name} {r:?} is not {INSET} inside {card:?}"
            );
        }
    }
}

#[test]
fn no_control_of_a_sheet_a_menu_or_a_popover_touches_the_edge_of_its_card() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = world_menu(&dir);
    let card = h.state().desk.menu.rects[0];
    let mut names = WORLDS.to_vec();
    names.extend([Command::NewWorld.name(), Command::Export.name()]);
    controls_are_inside(&h, card, &names, "world menu");

    let units = ["Kilometers", "Miles"];
    let new = [
        &units[..],
        &["Close New world", world_form::NAME, world_form::CREATE],
    ]
    .concat();
    let properties = [&units[..], &["Close World", world_form::NAME]].concat();
    let export = [
        export_form::CANCEL,
        export_form::EXPORT,
        export_form::FORMATS[0],
        export_form::FORMATS[1],
    ];
    for (command, id, names) in [
        (Command::NewWorld, "world-form", &new[..]),
        (Command::WorldProperties, "world-form", &properties[..]),
        (Command::Export, "export-form", &export[..]),
    ] {
        let mut h = world_menu(&dir);
        click(&mut h, command.name());
        h.run_steps(3);
        let card = h.ctx.memory(|m| m.area_rect(egui::Id::new(id))).unwrap();
        controls_are_inside(&h, card, names, command.name());
    }

    h.state_mut().desk.menu.world = false;
    assert!(Command::OpenWorld.run(h.state_mut()));
    h.run_steps(3);
    let card = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::new("desk-open-world")));
    let mut names = WORLDS.to_vec();
    names.push("Close Open world");
    controls_are_inside(&h, card.unwrap(), &names, "Open world");
    h.state_mut().desk.menu.open_list = None;

    for view in [WorldView::Globe, WorldView::Flat] {
        h.state_mut().globe.world_view = view;
        h.state_mut().pad.view_menu = true;
        h.run_steps(3);
        let card = h.state().desk.view.popover.unwrap();
        let names: &[&str] = match view {
            WorldView::Globe => &[GRATICULE],
            WorldView::Flat => &[GRATICULE, PROJECTION, RECENTER, RESET],
        };
        controls_are_inside(&h, card, names, &format!("View popover {view:?}"));
    }
}

#[test]
fn the_highlight_of_an_item_is_concentric_with_the_menu() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = world_menu(&dir);
    let card = h.state().desk.menu.rects[0];
    let row = h.get_by_label(Command::Export.name()).rect();
    h.event(egui::Event::PointerMoved(row.center()));
    h.run_steps(2);
    let shapes = highlights(&h);
    let radius = |rect: Rect| shapes.iter().find(|(r, _)| *r == rect).map(|s| s.1);
    let outer = radius(card).expect("the fill of the menu");
    let inner = radius(row).expect("the highlight of the item");
    assert_eq!(outer, vale_app::ui::desk::geometry::SURFACE_RADIUS);
    assert_eq!(outer - MENU_PAD, inner);
}

#[test]
fn a_sheet_does_not_dim_the_window() {
    let mut h = desk();
    assert!(Command::WorldProperties.run(h.state_mut()));
    h.run_steps(8);
    // The dark fill that a sheet had before.
    let dark = egui::Color32::from_black_alpha(120);
    let dim = h.output().shapes.iter().any(|c| match &c.shape {
        egui::Shape::Rect(r) => r.fill == dark,
        _ => false,
    });
    assert!(!dim, "the dark fill of a sheet");
    // A click outside the sheet does not reach the canvas.
    let view = h.state().globe.view;
    let at = egui::pos2(700.0, 700.0);
    h.event(egui::Event::PointerMoved(at));
    h.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    h.event(egui::Event::PointerMoved(at + egui::vec2(120.0, 40.0)));
    h.step();
    h.event(egui::Event::PointerButton {
        pos: at + egui::vec2(120.0, 40.0),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(2);
    assert_eq!(h.state().globe.view, view);
    assert!(h.state().world_form.is_some());
}

#[test]
fn a_sheet_takes_clicks_after_a_layer_of_its_name_showed_before() {
    let mut h = desk();
    // An older layer with the name of the card, as a dialog of the start
    // screen made, is in the order of the layers before the sheet opens.
    let old = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("world-form"));
    h.ctx.memory_mut(|m| m.areas_mut().move_to_top(old));
    h.run_steps(2);
    assert!(Command::WorldProperties.run(h.state_mut()));
    h.run_steps(4);
    let miles = h.get_by_label("Miles").rect().center();
    let button = |pressed| egui::Event::PointerButton {
        pos: miles,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.event(egui::Event::PointerMoved(miles));
    h.step();
    h.event(button(true));
    h.step();
    h.event(button(false));
    h.run_steps(3);
    let units = h.state().world_form.as_ref().map(|f| f.units);
    assert_eq!(units, Some(vale_store::Units::Imperial));
}

#[test]
fn export_layer_opens_the_layer_export_form_as_a_sheet() {
    use vale_app::ui::pad::{EXPORT_LAYER, LayerRef};
    use vale_app::ui::raster_export_form::{self as form, choice_name};
    let mut h = desk_with(state(), WINDOW);
    let id = h.state_mut().add_height();
    h.run_steps(2);
    h.get_by_label("Open Height").click();
    h.run_steps(3);
    assert_eq!(h.state().pad.layer, Some(LayerRef::Raster(id)));
    h.get_by_label(EXPORT_LAYER).click();
    h.run_steps(3);
    assert_eq!(
        h.state().raster_export_form.as_ref().map(|f| f.id),
        Some(id)
    );
    let card = h.ctx.memory(|m| m.area_rect(egui::Id::new(form::CARD)));
    let card = card.expect("the sheet of the form");
    let rects = h.state().desk.rects.unwrap();
    assert!(card.top() > rects.title_bar.bottom(), "{card:?}");
    assert!(card.bottom() <= WINDOW.1, "{card:?}");
    assert_eq!(card.center().x, rects.canvas.center().x);
    let names = [
        form::CANCEL.to_string(),
        form::EXPORT.to_string(),
        choice_name(form::IMAGE, "Grayscale"),
        choice_name(form::IMAGE, "Colors"),
        choice_name(form::FORMAT, "GeoTIFF"),
        choice_name(form::FORMAT, "RAW"),
        vale_app::ui::pad::atlas::PROJECTION.to_string(),
    ];
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    controls_are_inside(&h, card, &names, "layer export");
    h.get_by_label(form::CANCEL).click();
    h.run_steps(3);
    assert!(h.state().raster_export_form.is_none());
}

#[test]
fn the_help_menu_opens_the_about_card() {
    let mut s = state();
    s.desk.platform = Platform::Linux;
    s.desk.menu.toggle();
    s.desk.menu.menu = Some(Menu::Help);
    let mut h = desk_with(s, WINDOW);
    click(&mut h, Command::About.name());
    assert!(h.state().about);
    let card = h.ctx.memory(|m| m.area_rect(egui::Id::new(about::CARD)));
    let card = card.expect("the About card");
    let rects = h.state().desk.rects.unwrap();
    assert!(card.top() > rects.title_bar.bottom(), "{card:?}");
    assert!((card.center().x - WINDOW.0 / 2.0).abs() < 1.0, "{card:?}");

    let info = BuildInfo::current();
    let texts = painted_texts(&h);
    for text in [&info.version, &info.build, &info.commit] {
        assert!(texts.contains(text), "{text} {texts:?}");
    }
    click(&mut h, about::COPY_VERSION);
    assert_eq!(vale_app::clipboard::get(), Some(info.line()));
    click(&mut h, about::SHOW_LOG);
    assert_eq!(h.state().actions.last(), Some(&Action::ShowLog));
    assert!(h.query_by_label(about::SHARE_LOG).is_none());
}
