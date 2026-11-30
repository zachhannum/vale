//! The dock of the pad layout with the panels Legend, Layers, Point, and
//! Run, and the Panels menu. The sheet of a compact screen and the desktop
//! column use the same panel bodies.

use eframe::egui::{self, Align2, Rect, Sense, pos2, vec2};
use eframe::egui_wgpu::wgpu;
use vale_shell::compact::{SheetHost, SheetState};
use vale_shell::dock::menu::{self, Pick, Place, Tile, TileGroup};
use vale_shell::dock::{self, Dock, DockArea, DockHost, DockUi, Head};
use vale_shell::pad::icons::Icon;
use vale_shell::pad::metrics::{PAD, TOUCH};
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, Controls, PANEL_ROW};

use super::{IsothermApp, PANELS, QUALITY_NAMES, segments_fill};
use crate::explore::{self, Flow, GROUPS, Layer};
use crate::run::Phase;

/// A panel of the dock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, clap::ValueEnum)]
pub enum Panel {
    Legend,
    Layers,
    Point,
    Run,
}

impl Panel {
    /// The panels in the order of the dock.
    pub const ALL: [Panel; 4] = [Panel::Legend, Panel::Layers, Panel::Point, Panel::Run];

    pub fn name(self) -> &'static str {
        match self {
            Panel::Legend => "Legend",
            Panel::Layers => "Layers",
            Panel::Point => "Point",
            Panel::Run => "Run",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Panel::Legend => Icon::Legend,
            Panel::Layers => Icon::Layers,
            Panel::Point => Icon::Point,
            Panel::Run => Icon::Run,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Panel::Legend => "legend",
            Panel::Layers => "layers",
            Panel::Point => "point",
            Panel::Run => "run",
        }
    }
}

pub const PLACE: &str = "Place";
pub const HEIGHT: &str = "Height";
pub const GLOBAL_MEAN: &str = "Global mean";
pub const ENERGY_BALANCE: &str = "Energy balance";
pub const ABSORBED: &str = "Absorbed sunlight";
pub const OUTGOING: &str = "Outgoing heat";
/// The heading of the switches of the overlays in the Layers panel.
pub const OVERLAYS: &str = "Overlays";
/// The switch of the overlay of the rivers.
pub const RIVERS: &str = "Rivers";
/// The text of a value that does not exist yet.
pub const NO_VALUE: &str = "—";
/// The id of the yearly chart of the global mean.
pub const CHART: &str = "mean-chart";
/// The id of the rect that dims the globe while the result is out of date.
pub const DIM: &str = "dim";
/// The id of the bar of the legend while it has stripes.
pub const STRIPES: &str = "legend-stripes";
/// The id of the point marker on the globe.
pub const MARKER: &str = "marker";

/// The height of a heading of a group of rows.
const HEADING: f32 = 30.0;
/// The height of a row with a name and a value.
const VALUE_ROW: f32 = 36.0;
/// The height of the chart of the global mean.
const CHART_HEIGHT: f32 = 120.0;
/// The alpha of the canvas over a globe that is out of date.
const DIM_ALPHA: u8 = 110;
/// The radius of the ring of the point marker.
const MARKER_RADIUS: f32 = 10.0;

/// The dock of the first start: each panel in its own pane, in order, with
/// the Legend open and the others folded to their headers. The sheet of a
/// compact screen shows the Legend.
pub fn first_dock() -> Dock<Panel> {
    let mut dock = Dock::new();
    for panel in Panel::ALL {
        dock.open(panel);
    }
    for pane in dock.panes.iter_mut().skip(1) {
        pane.folded = true;
    }
    dock.show_in_sheet(Panel::Legend);
    dock
}

impl DockHost for IsothermApp {
    type Panel = Panel;
    type Page = ();

    fn dock(&self) -> &Dock<Panel> {
        &self.dock
    }

    fn dock_mut(&mut self) -> &mut Dock<Panel> {
        &mut self.dock
    }

    fn dock_ui(&self) -> &DockUi<Panel> {
        &self.dock_ui
    }

    fn dock_ui_mut(&mut self) -> &mut DockUi<Panel> {
        &mut self.dock_ui
    }

    fn title(&self, panel: Panel) -> String {
        panel.name().to_owned()
    }

    fn icon(&self, panel: Panel) -> Icon {
        panel.icon()
    }

    fn head(&mut self, panel: Panel) -> Head<IsothermApp> {
        let mut head = Head::new(panel.key(), panel, ());
        // Only a closed header shows a summary.
        head.summary = self.dock.folded(panel).then(|| self.summary(panel));
        head
    }

    fn body(&mut self, ui: &mut egui::Ui, controls: &mut Controls, head: &mut Head<IsothermApp>) {
        self.panel_body(ui, controls, head.panel);
    }

    fn placed(&mut self, panel: Panel, rect: Rect) {
        self.cards.push((panel.key(), rect));
    }

    fn popover(
        &self,
        ctx: &egui::Context,
        key: &str,
        anchor: Rect,
        width: f32,
        contents: &mut dyn FnMut(&mut egui::Ui),
    ) -> bool {
        let id = egui::Id::new(key).with("height");
        let height = ctx.data(|d| d.get_temp::<f32>(id)).unwrap_or(PANEL_ROW);
        let inset = widgets::menu_inset();
        let screen = ctx.viewport_rect();
        let left = anchor
            .left()
            .clamp(screen.left() + 8.0, screen.right() - 8.0 - width);
        let size = vec2(width, height + 2.0 * inset.y);
        let rect = Rect::from_min_size(pos2(left, anchor.bottom() + 8.0), size);
        let pressed = ctx.input(|i| {
            i.pointer
                .any_pressed()
                .then(|| i.pointer.interact_pos())
                .flatten()
        });
        let origin = anchor.center().clamp(rect.min, rect.max);
        widgets::menu_card(ctx, self.globe.backdrop(), key, rect, origin, |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            let top = ui.cursor().top();
            contents(ui);
            let used = ui.cursor().top() - top;
            if used > 0.0 && (used - height).abs() > 0.5 {
                ui.ctx().data_mut(|d| d.insert_temp(id, used));
                ui.ctx().request_repaint();
            }
        });
        pressed.is_some_and(|p| !rect.contains(p) && !anchor.contains(p))
    }

    fn backdrop(&self) -> Option<wgpu::TextureFormat> {
        self.globe.backdrop()
    }
}

impl SheetHost for IsothermApp {
    fn sheet_state(&mut self) -> &mut SheetState {
        &mut self.sheet
    }
}

impl IsothermApp {
    /// Shows a panel in the dock, and the dock. On the desktop, the
    /// legend is a card, and another panel gets its tab. On a compact
    /// screen, the panel shows in the sheet, and a sheet that showed
    /// another panel opens at its half height.
    pub fn open_panel(&mut self, panel: Panel) {
        if self.dock.sheet_panel() != Some(panel) {
            self.sheet.offset = 0.0;
        }
        self.dock.open(panel);
        if panel != Panel::Legend {
            self.dock_tab = panel;
        }
        self.dock_open = true;
    }

    /// Puts back the dock of the first start.
    pub fn reset_dock(&mut self) {
        let width = dock::WIDTH;
        self.dock = first_dock();
        self.dock.width = width;
        self.dock_open = true;
    }

    /// The dock of the pad layout in `area`, with its width handle. The
    /// Dock button shows and hides it.
    pub(super) fn show_dock(
        &mut self,
        ctx: &egui::Context,
        controls: &mut Controls,
        area: &DockArea,
    ) {
        self.dock.collapsed = !self.dock_open;
        let grip = !self.panels_menu;
        dock::show(ctx, self, controls, area, grip);
        dock::handle(ctx, self, controls, area);
        self.dock_open = !self.dock.collapsed;
    }

    /// The tiles of the Panels menu.
    fn tile_groups(&self) -> Vec<TileGroup<Panel>> {
        let tiles = Panel::ALL
            .into_iter()
            .map(|panel| Tile {
                entry: panel,
                name: panel.name(),
                control: panel.name(),
                icon: panel.icon(),
                open: self.dock.is_open(panel),
            })
            .collect();
        vec![TileGroup { heading: "", tiles }]
    }

    /// The Panels menu at the right edge, from `top` down. A tap outside the
    /// menu and the Panels button closes it.
    pub(super) fn panels_menu_card(
        &mut self,
        ctx: &egui::Context,
        controls: &mut Controls,
        screen: Rect,
        safe: Rect,
        top: f32,
    ) {
        let groups = self.tile_groups();
        let band_right = screen.right() - safe.right();
        let size = vec2(menu::WIDTH + band_right, menu::height(&groups));
        let rect = Rect::from_min_size(pos2(screen.right() - size.x, top), size);
        let bands = (safe.left() - screen.left(), band_right);
        self.panels_menu_at(ctx, controls, screen, bands, rect);
    }

    /// The height of the Panels menu.
    pub(super) fn panels_menu_height(&self) -> f32 {
        menu::height(&self.tile_groups())
    }

    /// The Panels menu in `rect`. `bands`: the bands of the system at the
    /// left and the right edge. On a compact screen, a tile shows its panel
    /// in the sheet, and a tile of the panel of the sheet closes it.
    pub(super) fn panels_menu_at(
        &mut self,
        ctx: &egui::Context,
        controls: &mut Controls,
        screen: Rect,
        bands: (f32, f32),
        rect: Rect,
    ) {
        let groups = self.tile_groups();
        self.cards.push(("panels-menu", rect));
        let place = Place {
            rect,
            screen,
            band_left: bands.0,
            band_right: bands.1,
            button: controls.iter().find(|c| c.name == PANELS).map(|c| c.rect),
        };
        let collapsed = !self.dock_open;
        let compact = self.is_compact(ctx);
        let pick = menu::show(ctx, controls, self.globe.backdrop(), &place, &groups);
        match pick {
            Some(Pick::Tile(tile)) if compact => {
                if self.dock.sheet_panel() == Some(tile.entry) {
                    self.dock.close(tile.entry);
                } else {
                    self.open_panel(tile.entry);
                }
            }
            Some(Pick::Tile(tile)) => {
                // A tile of an open panel of a hidden dock shows the panel.
                if collapsed && tile.open {
                    self.open_panel(tile.entry);
                } else {
                    self.dock.collapsed = collapsed;
                    self.dock.toggle(tile.entry);
                    self.dock_open = !self.dock.collapsed;
                }
            }
            Some(Pick::CloseAll) => self.dock.close_all(),
            Some(Pick::ResetLayout) => self.reset_dock(),
            Some(Pick::Outside) | None => {}
        }
        if pick.is_some() {
            self.panels_menu = false;
        }
    }

    /// The body of a panel.
    pub fn panel_body(&mut self, ui: &mut egui::Ui, controls: &mut Controls, panel: Panel) {
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        match panel {
            Panel::Legend => self.legend_body(ui),
            Panel::Layers => self.layers_body(ui, controls),
            Panel::Point => self.point_body(ui),
            Panel::Run => self.run_body(ui, controls),
        }
    }

    /// The text of the header of a closed panel.
    pub fn summary(&self, panel: Panel) -> String {
        match panel {
            Panel::Legend => self.legend_name(false),
            Panel::Layers => self.shown_layer().name().to_owned(),
            Panel::Point => self.point_value().unwrap_or_else(|| NO_VALUE.to_owned()),
            Panel::Run => match self.years().last() {
                Some(year) => explore::celsius_text(year.mean_c as f32),
                None => self.capsule().text(),
            },
        }
    }

    /// A layer that the globe can show: the terrain, or an output that the
    /// result has.
    pub fn available(&self, layer: Layer) -> bool {
        layer
            .outputs()
            .iter()
            .all(|output| self.has_output(*output))
    }

    /// True if the result has the maps of `output`.
    fn has_output(&self, output: isotherm_fields::Output) -> bool {
        (self.maps.as_ref()).is_some_and(|maps| maps.outputs.contains(&output))
    }

    /// An overlay that the globe can show: a flow whose outputs the result
    /// has.
    pub fn flow_available(&self, flow: Flow) -> bool {
        flow.outputs().iter().all(|output| self.has_output(*output))
    }

    /// True if the result has the runoff that the rivers carry.
    pub fn rivers_available(&self) -> bool {
        self.has_output(isotherm_fields::Output::Runoff)
    }

    /// The layer on the globe: the chosen layer, or the terrain while the
    /// result has no map of the chosen layer.
    pub fn shown_layer(&self) -> Layer {
        match self.available(self.explore.layer) {
            true => self.explore.layer,
            false => Layer::Terrain,
        }
    }

    /// The name of the legend, for example "Temperature · July". With
    /// `year`, a run that goes on adds its year, for example
    /// "Temperature · July · year 14".
    pub fn legend_name(&self, year: bool) -> String {
        let layer = self.shown_layer();
        if layer.output().is_none() {
            return layer.name().to_owned();
        }
        let month = explore::period_title(self.explore.period);
        let mut name = format!("{} · {month}", layer.name());
        if year && matches!(self.phase(), Phase::Running | Phase::Paused) {
            name += &format!(" · year {}", self.run_year());
        }
        name
    }

    /// The Legend panel: the name of the layer and the month, and the ramp
    /// with its unit. The ramp of a result that is out of date has stripes.
    /// The slim legend card of a compact screen uses it too.
    pub fn legend_body(&mut self, ui: &mut egui::Ui) {
        let name = self.legend_name(true);
        text_row(ui, &name, theme::body(), theme::TEXT);
        let layer = self.shown_layer();
        match layer {
            Layer::Terrain => {
                let bands = self.doc.world.terrain.bands();
                let mut ticks = vec![bands.min()];
                if bands.min() < 0.0 && bands.max() > 0.0 {
                    ticks.push(0.0);
                }
                ticks.push(bands.max());
                explore::legend(ui, &bands, (layer.unit(), 1.0), Some(&ticks), false);
            }
            _ => {
                let striped = self.stale();
                let bands = layer.legend_bands();
                let unit = (layer.unit(), layer.legend_factor());
                let ticks = layer.ticks();
                let bar = explore::legend(ui, &bands, unit, ticks.as_deref(), striped);
                if striped {
                    self.cards.push((STRIPES, bar));
                }
            }
        }
    }

    /// The Layers panel: a heading and a row for each group with a layer
    /// that the result has, with a highlight on the layer of the globe.
    pub fn layers_body(&mut self, ui: &mut egui::Ui, controls: &mut Controls) {
        let shown = self.shown_layer();
        for group in GROUPS {
            let layers: Vec<Layer> = (group.layers.iter().copied())
                .filter(|&layer| self.available(layer))
                .collect();
            if layers.is_empty() {
                continue;
            }
            heading(ui, group.name);
            for layer in layers {
                let on = layer == shown;
                let resp = widgets::text_row_as(
                    ui,
                    controls,
                    &layer_control(layer),
                    layer.name(),
                    theme::ROW_INSET,
                    on,
                    true,
                );
                if resp.clicked() {
                    self.explore.layer = layer;
                }
            }
        }
        let flows: Vec<Flow> = (Flow::ALL.into_iter())
            .filter(|&flow| self.flow_available(flow))
            .collect();
        let rivers = self.rivers_available();
        if flows.is_empty() && !rivers {
            return;
        }
        heading(ui, OVERLAYS);
        for flow in flows {
            let name = flow.name();
            widgets::switch_row(ui, controls, name, name, self.explore.flow_mut(flow));
        }
        if rivers {
            widgets::switch_row(ui, controls, RIVERS, RIVERS, &mut self.explore.rivers);
        }
    }

    /// The lines of the rivers on the globe in the shown period, with
    /// their widths.
    pub fn river_lines(&self) -> Vec<([egui::Pos2; 2], f32)> {
        if !self.explore.rivers || !self.rivers_available() {
            return Vec::new();
        }
        let globe = &self.globe;
        crate::rivers::lines(&self.rivers.segments, globe.rect, |d| globe.project(d))
    }

    /// The value of the layer at the point marker in the chosen month, as
    /// text, or `None` with no marker or no value.
    pub fn point_value(&self) -> Option<String> {
        let place = self.explore.pin?;
        let layer = self.shown_layer();
        match layer {
            Layer::Terrain => Some(super::meters_text(explore::height_at(
                &self.doc.world.terrain,
                place,
            ))),
            _ => {
                let value = self.value_at(place)?;
                Some(layer.value_text(value))
            }
        }
    }

    /// The Point panel: the place of the point marker, its height, and the
    /// value of the layer in the chosen month.
    pub fn point_body(&mut self, ui: &mut egui::Ui) {
        let pin = self.explore.pin;
        let place = pin.map_or_else(|| NO_VALUE.to_owned(), explore::place_text);
        value_row(ui, PLACE, &place);
        let height = pin.map_or_else(
            || NO_VALUE.to_owned(),
            |d| super::meters_text(explore::height_at(&self.doc.world.terrain, d)),
        );
        value_row(ui, HEIGHT, &height);
        let layer = self.shown_layer();
        if layer != Layer::Terrain {
            let value = self.point_value().unwrap_or_else(|| NO_VALUE.to_owned());
            let name = format!(
                "{} · {}",
                layer.name(),
                explore::period_name(self.explore.period)
            );
            value_row(ui, &name, &value);
        }
    }

    /// The summary of each finished year of the run.
    fn years(&self) -> Vec<isotherm_sim::YearSummary> {
        self.run
            .borrow()
            .sim
            .as_ref()
            .map_or_else(Vec::new, |sim| sim.years().to_vec())
    }

    /// The Run panel: the quality, the global mean with a chart of each
    /// year, and the energy balance of the last year. A quality whose grid
    /// does not fit in the memory of the device, or whose model year takes
    /// more than a minute, is off.
    pub fn run_body(&mut self, ui: &mut egui::Ui, controls: &mut Controls) {
        heading(ui, super::QUALITY);
        let items: Vec<(&str, bool)> = QUALITY_NAMES
            .iter()
            .map(|&(size, name)| (name, self.qualities.contains(&size)))
            .collect();
        let active = QUALITY_NAMES
            .iter()
            .position(|&(size, _)| size == self.quality)
            .unwrap_or(usize::MAX);
        let (row, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), TOUCH + 2.0 * PAD),
            Sense::hover(),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(row));
        if let Some(i) = segments_fill(&mut child, controls, &items, active) {
            self.set_quality(QUALITY_NAMES[i].0);
        }
        let years = self.years();
        let mean = years.last().map_or_else(
            || NO_VALUE.to_owned(),
            |year| explore::celsius_text(year.mean_c as f32),
        );
        ui.add_space(8.0);
        value_row(ui, GLOBAL_MEAN, &mean);
        let means: Vec<f64> = years.iter().map(|y| y.mean_c).collect();
        let chart = chart(ui, &means);
        // A chart that the panel scrolls out of view is not on the screen.
        if ui.is_rect_visible(chart) {
            self.cards.push((CHART, chart));
        }
        ui.add_space(4.0);
        heading(ui, ENERGY_BALANCE);
        let watts =
            |w: Option<f64>| w.map_or_else(|| NO_VALUE.to_owned(), |w| format!("{w:.1} W/m²"));
        value_row(ui, ABSORBED, &watts(years.last().map(|y| y.absorbed_w)));
        value_row(ui, OUTGOING, &watts(years.last().map(|y| y.outgoing_w)));
        if let Some(text) = &self.status {
            ui.add_space(4.0);
            let text = egui::RichText::new(text)
                .font(theme::hint())
                .color(theme::WARN);
            ui.add(egui::Label::new(text).wrap());
        }
    }

    /// The arrows of the overlay of `flow` on the globe in the shown
    /// period. The currents have arrows only over the sea.
    pub fn flow_arrows(&self, flow: Flow) -> Vec<crate::arrows::Arrow> {
        let period = self.explore.period;
        let Some(maps) = self.maps.as_ref().filter(|_| self.flow_available(flow)) else {
            return Vec::new();
        };
        let [east, north] = flow.outputs();
        let (Some(east), Some(north)) = (maps.field(east), maps.field(north)) else {
            return Vec::new();
        };
        let face_size = east.face_size;
        let (Some(e), Some(n)) = (east.get(period), north.get(period)) else {
            return Vec::new();
        };
        let land = match flow {
            Flow::Wind => None,
            Flow::Currents => match self.land_for(face_size) {
                Some(land) => Some(land.as_slice()),
                None => return Vec::new(),
            },
        };
        let globe = &self.globe;
        let project = |d| globe.project(d);
        crate::arrows::arrows(
            flow,
            e,
            n,
            face_size,
            land,
            globe.radius(),
            globe.rect,
            project,
        )
    }

    /// The globe is dim while the result is out of date.
    pub fn dimmed(&self) -> bool {
        self.stale()
    }

    /// Dims the globe in `rect` while the result is out of date, and paints
    /// the point marker.
    pub(super) fn paint_over_globe(&mut self, ui: &egui::Ui, rect: Rect) {
        if self.dimmed() {
            let [r, g, b, _] = theme::CANVAS.to_array();
            let fill = egui::Color32::from_rgba_unmultiplied(r, g, b, DIM_ALPHA);
            ui.painter().rect_filled(rect, 0.0, fill);
            self.cards.push((DIM, rect));
        }
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        crate::rivers::paint(&painter, &self.river_lines());
        for flow in Flow::ALL {
            if self.explore.flow_on(flow) {
                let arrows = self.flow_arrows(flow);
                let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
                crate::arrows::paint(&painter, flow, &arrows);
            }
        }
        let Some(at) = self.explore.pin.and_then(|d| self.globe.project(d)) else {
            return;
        };
        if !rect.contains(at) {
            return;
        }
        let painter = ui.painter();
        let shadow = egui::Stroke::new(1.0, egui::Color32::from_black_alpha(150));
        painter.circle(
            at,
            MARKER_RADIUS,
            egui::Color32::from_black_alpha(90),
            egui::Stroke::new(2.5, egui::Color32::WHITE),
        );
        painter.circle_stroke(at, MARKER_RADIUS + 1.8, shadow);
        painter.circle_filled(at, 2.6, egui::Color32::WHITE);
        let size = vec2(2.0, 2.0) * (MARKER_RADIUS + 2.0);
        self.cards.push((MARKER, Rect::from_center_size(at, size)));
    }
}

/// A row with a text, which does not take a tap.
fn text_row(ui: &mut egui::Ui, text: &str, font: egui::FontId, color: egui::Color32) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), VALUE_ROW), Sense::hover());
    let at = pos2(row.left() + theme::ROW_INSET, row.center().y);
    ui.painter()
        .with_clip_rect(row.intersect(ui.clip_rect()))
        .text(at, Align2::LEFT_CENTER, text, font, color);
}

/// The heading of a group of rows.
fn heading(ui: &mut egui::Ui, text: &str) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEADING), Sense::hover());
    let at = pos2(row.left() + theme::ROW_INSET, row.bottom() - 6.0);
    ui.painter()
        .text(at, Align2::LEFT_BOTTOM, text, theme::hint(), theme::MUTE);
}

/// A row with a name at the left and a value at the right.
fn value_row(ui: &mut egui::Ui, name: &str, value: &str) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), VALUE_ROW), Sense::hover());
    let painter = ui.painter();
    let y = row.center().y;
    painter.text(
        pos2(row.left() + theme::ROW_INSET, y),
        Align2::LEFT_CENTER,
        name,
        theme::body(),
        theme::TEXT,
    );
    painter.text(
        pos2(row.right() - theme::ROW_INSET, y),
        Align2::RIGHT_CENTER,
        value,
        theme::body(),
        theme::MUTE,
    );
}

/// The chart of the global mean of each year: a line with a dot for each
/// year, with the temperatures at the left and the years below. Returns
/// its rect.
fn chart(ui: &mut egui::Ui, means: &[f64]) -> Rect {
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), CHART_HEIGHT), Sense::hover());
    let painter = ui.painter();
    let font = theme::small();
    let plot = Rect::from_min_max(
        pos2(rect.left() + 36.0, rect.top() + 8.0),
        pos2(rect.right() - theme::ROW_INSET, rect.bottom() - 20.0),
    );
    // The scale is whole steps of 2 °C around the values, at least 4 °C.
    let (low, high) = means
        .iter()
        .fold((f64::MAX, f64::MIN), |(lo, hi), &m| (lo.min(m), hi.max(m)));
    let (low, high) = match means.is_empty() {
        true => (10.0, 16.0),
        false => {
            let low = (low / 2.0).floor() * 2.0;
            let high = ((high / 2.0).ceil() * 2.0).max(low + 4.0);
            (low, high)
        }
    };
    let y = |t: f64| plot.bottom() - plot.height() * ((t - low) / (high - low)) as f32;
    let mut t = low;
    while t <= high + 1e-9 {
        let at = y(t);
        painter.hline(plot.x_range(), at, egui::Stroke::new(1.0, theme::divider()));
        let label = format!("{}", t.round() as i64).replace('-', "−");
        painter.text(
            pos2(plot.left() - 6.0, at),
            Align2::RIGHT_CENTER,
            label,
            font.clone(),
            theme::MUTE,
        );
        t += ((high - low) / 4.0).max(2.0);
    }
    let span = (means.len().max(2) - 1) as f32;
    let x = |i: usize| plot.left() + plot.width() * i as f32 / span;
    if !means.is_empty() {
        painter.text(
            pos2(plot.left(), rect.bottom() - 2.0),
            Align2::LEFT_BOTTOM,
            "1",
            font.clone(),
            theme::MUTE,
        );
    }
    if means.len() > 1 {
        painter.text(
            pos2(plot.right(), rect.bottom() - 2.0),
            Align2::RIGHT_BOTTOM,
            means.len().to_string(),
            font,
            theme::MUTE,
        );
    }
    let points: Vec<egui::Pos2> = (means.iter().enumerate())
        .map(|(i, &m)| pos2(x(i), y(m)))
        .collect();
    painter.add(egui::Shape::line(
        points.clone(),
        egui::Stroke::new(2.0, theme::TEXT),
    ));
    for p in &points {
        painter.circle_filled(*p, 1.8, theme::TEXT);
    }
    if let Some(p) = points.last() {
        painter.circle(
            *p,
            4.5,
            theme::TEXT,
            egui::Stroke::new(2.0, egui::Color32::from_gray(42)),
        );
    }
    rect
}

/// The control name of the row of a layer in the Layers panel, for example
/// "Terrain layer".
pub fn layer_control(layer: Layer) -> String {
    format!("{} layer", layer.name())
}
