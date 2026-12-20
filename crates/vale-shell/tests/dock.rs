//! The dock and the Panels menu with panels that the app gives.

use eframe::egui::{self, Rect, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use vale_shell::dock::menu::{self, Pick, Place, Tile, TileGroup};
use vale_shell::dock::{self, Dock, DockArea, DockHost, DockUi, Head, fold_name};
use vale_shell::pad::icons::Icon;
use vale_shell::pad::widgets::Controls;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Panel {
    Legend,
    Run,
}

#[derive(Default)]
struct App {
    dock: Dock<Panel>,
    ui: DockUi<Panel>,
    controls: Controls,
    placed: Vec<(Panel, Rect)>,
    picks: Vec<Pick<Panel>>,
    menu: bool,
}

impl DockHost for App {
    type Panel = Panel;
    type Page = ();

    fn dock(&self) -> &Dock<Panel> {
        &self.dock
    }

    fn dock_mut(&mut self) -> &mut Dock<Panel> {
        &mut self.dock
    }

    fn dock_ui(&self) -> &DockUi<Panel> {
        &self.ui
    }

    fn dock_ui_mut(&mut self) -> &mut DockUi<Panel> {
        &mut self.ui
    }

    fn title(&self, panel: Panel) -> String {
        format!("{panel:?}")
    }

    fn icon(&self, panel: Panel) -> Icon {
        match panel {
            Panel::Legend => Icon::Layers,
            Panel::Run => Icon::Properties,
        }
    }

    fn head(&mut self, panel: Panel) -> Head<App> {
        let key = match panel {
            Panel::Legend => "legend",
            Panel::Run => "run",
        };
        let mut head = Head::new(key, panel, ());
        head.summary = (panel == Panel::Legend).then(|| "Temperature".to_owned());
        head
    }

    fn body(&mut self, ui: &mut egui::Ui, _controls: &mut Controls, head: &mut Head<App>) {
        ui.label(format!("{:?} body", head.panel));
    }

    fn placed(&mut self, panel: Panel, rect: Rect) {
        self.placed.push((panel, rect));
    }

    fn popover(
        &self,
        ctx: &egui::Context,
        key: &str,
        anchor: Rect,
        _width: f32,
        contents: &mut dyn FnMut(&mut egui::Ui),
    ) -> bool {
        egui::Area::new(egui::Id::new(key))
            .fixed_pos(anchor.left_bottom())
            .show(ctx, contents);
        false
    }
}

const SCREEN: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1194.0, 834.0));

fn area() -> DockArea {
    DockArea {
        screen: SCREEN,
        dock: Rect::from_min_max(pos2(854.0, 90.0), pos2(1194.0, 834.0)),
        band_left: 0.0,
        band_right: 0.0,
        fold: None,
        column_right: 80.0,
    }
}

fn groups(app: &App) -> Vec<TileGroup<Panel>> {
    let tile = |entry, name| Tile {
        entry,
        name,
        control: name,
        icon: app.icon(entry),
        open: app.dock.is_open(entry),
    };
    vec![TileGroup {
        heading: "",
        tiles: vec![tile(Panel::Legend, "Legend"), tile(Panel::Run, "Run")],
    }]
}

fn harness(panels: &[Panel]) -> Harness<'static, App> {
    let mut app = App::default();
    for panel in panels {
        app.dock.open(*panel);
    }
    Harness::builder().with_size(SCREEN.size()).build_ui_state(
        |ui, app: &mut App| {
            let ctx = &ui.ctx().clone();
            let mut controls = Controls::new();
            app.placed.clear();
            dock::show(ctx, app, &mut controls, &area(), true);
            dock::handle(ctx, app, &mut controls, &area());
            if app.menu {
                let size = vec2(menu::WIDTH, menu::height(ctx, menu::WIDTH, &groups(app)));
                let place = Place {
                    rect: Rect::from_min_size(pos2(SCREEN.right() - size.x, 90.0), size),
                    screen: SCREEN,
                    band_left: 0.0,
                    band_right: 0.0,
                    button: None,
                };
                let groups = groups(app);
                if let Some(pick) = menu::show(ctx, &mut controls, None, &place, &groups) {
                    app.picks.push(pick);
                }
            }
            app.controls = controls;
        },
        app,
    )
}

#[test]
fn each_open_panel_shows_its_title_and_its_body_in_a_pane() {
    let mut h = harness(&[Panel::Legend, Panel::Run]);
    h.run_steps(60);
    h.get_by_label("Legend body");
    h.get_by_label("Run body");
    let placed: Vec<Panel> = h.state().placed.iter().map(|p| p.0).collect();
    assert_eq!(placed, vec![Panel::Legend, Panel::Run]);
    assert!(h.state().ui.rect.is_some());
    assert!(
        h.state()
            .controls
            .iter()
            .any(|c| c.name == dock::DOCK_WIDTH)
    );
}

#[test]
fn a_collapsed_pane_shows_only_its_header() {
    let mut h = harness(&[Panel::Legend]);
    h.run_steps(60);
    h.get_by_label(&fold_name("Legend", false)).click();
    h.run_steps(60);
    assert!(h.state().dock.folded(Panel::Legend));
    assert!(h.query_by_label("Legend body").is_none());
    h.get_by_label(&fold_name("Legend", true));
}

#[test]
fn the_panels_menu_gives_the_tile_that_the_user_taps() {
    let mut h = harness(&[]);
    h.state_mut().menu = true;
    h.run_steps(60);
    h.get_by_label("Run").click();
    h.run_steps(60);
    h.get_by_label(menu::CLOSE_ALL).click();
    h.run_steps(60);
    let picks: Vec<String> = h.state().picks.iter().map(|p| format!("{p:?}")).collect();
    assert_eq!(picks.len(), 2, "{picks:?}");
    assert!(matches!(
        h.state().picks[0],
        Pick::Tile(Tile {
            entry: Panel::Run,
            ..
        })
    ));
    assert_eq!(h.state().picks[1], Pick::CloseAll);
}
