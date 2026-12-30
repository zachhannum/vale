//! The rivers, the erosion state, and the sync of the heightmaps of the globe.

use std::f64::consts::PI;
use std::sync::Arc;
use std::time::Instant;

use vale_globe::gpu::{self, Op};
use vale_globe::preview::RiverStyle;
use vale_terrain::{ChannelMap, ChannelWindow, Window, WindowHeights};

use super::erode::Ground;
use super::rivers::{Device, choose_window};
use super::{Globe, WorldView};

impl Globe {
    /// True until the rivers of the last change of the heightmap arrive.
    pub fn rivers_pending(&self) -> bool {
        let layers = self.layers.iter().filter_map(|layer| layer.rivers.as_ref());
        self.rivers.pending() || layers.into_iter().any(|rivers| rivers.rivers.pending())
    }

    /// With `sync`, a change of the heightmap waits for its rivers, and an
    /// erode stroke waits for each step. Without it, worker threads compute
    /// them.
    /// Whether the GPU runs the particles of the erode brush. With false, the
    /// CPU runs them. `None`: the device cannot run them.
    pub fn particles_on_gpu(&self) -> Option<bool> {
        let gpu = &self.eroder.particle_gpu;
        gpu.supported().then_some(!gpu.off)
    }

    pub fn set_particles_on_gpu(&mut self, on: bool) {
        self.eroder.particle_gpu.off = !on;
    }

    pub fn set_rivers_sync(&mut self, sync: bool) {
        self.rivers.set_sync(sync);
        let layers = self.layers.iter_mut();
        for rivers in layers.filter_map(|layer| layer.rivers.as_mut()) {
            rivers.rivers.set_sync(sync);
        }
        self.eroder.set_sync(sync);
        self.basiner.set_sync(sync);
        self.islander.set_sync(sync);
        self.mountaineer.set_sync(sync);
        self.folder.set_sync(sync);
    }

    /// The pen places and the seconds of each step of the last seamounts
    /// or plateau stroke, so a test can make the stroke again on the CPU.
    #[doc(hidden)]
    pub fn pen_steps(&self) -> &[(Vec<vale_terrain::PenPlace>, f64)] {
        &self.pen_steps.1
    }

    /// With `hold`, an island chain stroke waits before its last texels
    /// until a call with `false`, so a test sees its erosion.
    #[doc(hidden)]
    pub fn hold_island_erosion(&mut self, hold: bool) {
        self.islander.hold_last(hold);
    }

    /// True until the basin of the last basin stroke arrives.
    pub fn basin_pending(&self) -> bool {
        self.basiner.pending()
    }

    /// True until each step that the erode stroke asked for arrives.
    pub fn erode_pending(&self) -> bool {
        self.eroder.pending()
    }

    /// The window of the brush of the erode stroke in work. `None`: no
    /// erode stroke is in work, or the stroke works on the cells of the
    /// view.
    pub fn erode_window(&self) -> Option<Window> {
        self.stroke.as_ref()?.erode.as_ref()?.window
    }

    /// The ground of an erode stroke in the view of this frame. With
    /// `brush`, the cells are those of that window, and the water of the
    /// view comes in. Without it, the cells are those of the view: the
    /// cells of the window of small rivers, or the cells of the global map
    /// in a far view.
    pub(super) fn erode_ground(&self, brush: Option<Window>) -> Ground {
        let global = self.rivers.coarse().clone();
        let view = self.chosen.map(|view| WindowHeights::new(&self.map, view));
        match (brush, view) {
            (Some(brush), view) => Ground::Nested {
                heights: WindowHeights::new(&self.map, brush),
                view,
                global,
            },
            (None, Some(heights)) => Ground::Window { heights, global },
            (None, None) => Ground::Global {
                heights: global,
                face_size: self.map.face_size(),
            },
        }
    }

    /// The newest channel map of the rivers that went to the GPU.
    pub fn channels(&self) -> Option<&ChannelMap> {
        self.channels.as_deref()
    }

    /// The newest window of small rivers that went to the GPU. A near view
    /// has one. Its rivers come before the rivers of `channels` on the ground
    /// that it covers.
    pub fn window(&self) -> Option<&ChannelWindow> {
        self.window.as_deref()
    }

    /// The channel map and the window that the brush on the GPU follows.
    pub fn brush_rivers(&self) -> (Option<Arc<ChannelMap>>, Option<Arc<ChannelWindow>>) {
        (self.channels.clone(), self.window.clone())
    }

    /// The angle that the canvas covers on the world along its larger side,
    /// in radians.
    fn span(&self) -> f64 {
        let side = f64::from(self.rect.width().max(self.rect.height()));
        let radius = self.radius();
        match self.world_view {
            // The canvas shows one half of the globe at most.
            WorldView::Globe if side >= 2.0 * radius => PI,
            WorldView::Globe => 2.0 * (side / (2.0 * radius)).asin(),
            WorldView::Flat => side / radius,
        }
    }

    /// The window of small rivers for the view of this frame.
    fn view_window(&self) -> Option<Window> {
        if !self.height || self.rect.width() <= 0.0 || self.rect.height() <= 0.0 {
            return None;
        }
        let middle = self.unproject(self.rect.center())?;
        choose_window(middle, self.span(), self.map.face_size(), self.chosen)
    }

    /// The solid angle of the smallest lake, in steradians.
    pub(super) fn lake_area(&self) -> f64 {
        self.preview.lake_km2 / (self.world_km * self.world_km)
    }

    /// Asks for the rivers of the heightmap as it is now. A heightmap with
    /// no heights in meters has no rivers.
    #[tracing::instrument(name = "globe.request_rivers", skip_all)]
    pub(super) fn request_rivers(&mut self) {
        if !self.height {
            return;
        }
        self.rivers.set_world_km(self.world_km);
        self.rivers.request();
        if let Some(window) = self.chosen {
            let water = self.flow.on.then(|| self.water_device());
            self.rivers.request_window(&self.map, window, water);
        }
    }

    /// Takes the changes of the whole heightmap of each raster layer to its
    /// reduced heightmap. With a renderer, the changes also go to the queues
    /// of the GPU and to the rivers. `attach` gives a new renderer each
    /// texel.
    #[tracing::instrument(name = "globe.sync_maps", skip_all)]
    pub fn sync_maps(&mut self) {
        if self.map.elevation() != self.range {
            self.range_changed();
        }
        let gpu = self.format.is_some();
        let budget = self.uploads.budget;
        let changes = gpu::take_changes(&mut self.map);
        if changes.reset || !changes.rects.is_empty() {
            self.forget_fields();
        }
        if gpu {
            if changes.reset {
                self.uploads.restart();
                self.rivers.rebuild(&self.map);
            }
            for &(face, rect) in &changes.rects {
                self.uploads.add(face, rect, 1, budget, false);
                if !changes.reset {
                    self.rivers.update(&self.map, face, rect);
                }
            }
            // The rivers of an import follow its last band of rows.
            let importing = self.import.as_ref().is_some_and(|job| job.started);
            if (changes.reset || !changes.rects.is_empty()) && !importing {
                self.request_rivers();
            }
        }
        let active = self.raster;
        for layer in &mut self.layers {
            if Some(layer.id) == active {
                layer.changed(Some(&self.map), &changes, budget);
            } else if let Some(map) = &mut layer.full {
                let changes = gpu::take_changes(map);
                if changes.reset || !changes.rects.is_empty() {
                    self.fields
                        .get_mut()
                        .expect("no panic holds the lock")
                        .clear();
                }
                layer.changed(None, &changes, budget);
            }
        }
    }

    /// Sends the next texels to the GPU, at most `budget` in one frame. The
    /// full heightmap comes first. While a copy waits for texels, the full
    /// heightmap gets one half of the budget.
    fn send_texels(&mut self, budget: usize) {
        let copies = self.layers.iter().filter_map(|layer| layer.copy.as_ref());
        let waiting = copies.into_iter().any(|copy| !copy.uploads.is_empty());
        let mut room = budget;
        let mut first = true;
        match self.full {
            Some(key) => {
                let part = if waiting { budget / 2 } else { budget };
                let sent = self.uploads.send(&self.map, key, &self.link, part, true);
                room = room.saturating_sub(sent);
                first = sent == 0;
                self.full_loaded |= self.uploads.is_empty();
            }
            None => self.uploads.clear(),
        }
        for layer in &mut self.layers {
            let own = layer.reduced.as_ref().or(layer.full.as_ref());
            let map = own.unwrap_or(&self.map);
            let Some(copy) = &mut layer.copy else {
                continue;
            };
            let sent = copy.uploads.send(map, copy.key, &self.link, room, first);
            room = room.saturating_sub(sent);
            first &= sent == 0;
            // The copy of a layer that loads shows its texels as they come.
            // The first send gives the GPU the base level.
            copy.loaded |= copy.uploads.is_empty() || layer.loading;
            if copy.loaded {
                layer.old_copy = None;
            }
        }
    }

    /// Moves the changes of each CPU heightmap to the GPU: to the full
    /// heightmap that the brush paints, and to the reduced copy of each
    /// visible layer. One call sends the texels of one budget. Asks for the
    /// rivers of the changes. Asks for the window of the view if the view
    /// left the last one. Sends the rivers that arrived to the GPU.
    pub(super) fn queue_changes(&mut self) {
        self.follow_river_style();
        self.queue_maps();
        if let Some(water) = self.rivers.poll_water() {
            self.flow.show(water);
        }
        if let Some((slot, water)) = self.flow.step(Instant::now(), self.rivers.sync()) {
            self.link.push(self.tag(), Op::Water(slot, water));
        }
    }

    /// The device that runs the water of the rivers. `None`: the CPU.
    fn water_device(&mut self) -> Device {
        self.eroder.particle_gpu.for_rivers(self.rivers.sync())
    }

    /// Asks for the water when the rivers get the flow style, and fades to the
    /// lines when they lose it.
    fn follow_river_style(&mut self) {
        let flow = self.preview.river_style == RiverStyle::Flow;
        let on = flow && self.height && self.format.is_some() && self.river_layer().is_some();
        if on == self.flow.on {
            return;
        }
        self.flow.on = on;
        if !on {
            self.rivers.drop_water();
            self.flow.show(None);
        } else if let Some(window) = self.chosen {
            let device = self.water_device();
            self.rivers.request_water(&self.map, window, device);
        }
    }

    /// The window of the flow style that the picture has, or `None` if it has
    /// the lines.
    pub fn flow_window(&self) -> Option<Window> {
        self.flow.window()
    }

    /// The part of `queue_changes` for the heightmaps and the river maps.
    fn queue_maps(&mut self) {
        let tag = self.tag();
        let budget = self.uploads.budget;
        self.sync_maps();
        let lake_area = self.lake_area();
        if self.rivers.set_lake_area(lake_area) {
            self.request_rivers();
        }
        for layer in &mut self.layers {
            if let Some(rivers) = &mut layer.rivers
                && rivers.rivers.set_lake_area(lake_area)
            {
                rivers.rivers.request();
            }
            // The rivers of the layer that arrived.
            if let Some(rivers) = &mut layer.rivers
                && let Some(channels) = rivers.rivers.poll()
            {
                rivers.channels = Some(channels);
                rivers.sent = false;
            }
        }

        // The texels stay in the heightmaps until the GPU can take them.
        if self.link.takes_changes() {
            self.send_texels(budget);
        }

        // A stroke with inlets keeps the rivers on the GPU until its end.
        if self
            .stroke
            .as_ref()
            .is_some_and(|active| active.keeps_rivers)
        {
            return;
        }
        let window = self.view_window();
        if window != self.chosen {
            self.chosen = window;
            match window {
                Some(window) => {
                    self.rivers.set_world_km(self.world_km);
                    let water = self.flow.on.then(|| self.water_device());
                    self.rivers.request_window(&self.map, window, water);
                }
                None => {
                    self.rivers.drop_window();
                    self.flow.show(None);
                    // The window on the GPU stays until the next one
                    // arrives. A far view has no next one.
                    if self.window.take().is_some() {
                        self.link.push(tag, Op::Window(None));
                    }
                }
            }
        }
        if let Some(channels) = self.rivers.poll() {
            self.link.push(tag, Op::Channels(channels.clone()));
            self.channels = Some(channels);
            self.channels_sent = false;
        }
        if let Some(window) = self.rivers.poll_window() {
            self.link.push(tag, Op::Window(Some(window.clone())));
            self.window = Some(window);
        }
    }
}
