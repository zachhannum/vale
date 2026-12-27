//! The rock stacks of the prototype on the globe: the switch, and a picture
//! that colors the land by the rock at the surface. The picture is not in the
//! project.

use std::collections::BTreeSet;
use std::f64::consts::{PI, TAU};

use vale_store::{BlendMode, ImageId};
use vale_terrain::{Heightmap, ROCK_STACK_COLORS};

use super::gpu::{ImageKey, ImageUpload};
use super::{Globe, StackItem};

/// The picture has an ID that no image of a project gets.
const ROCK_IMAGE: ImageId = ImageId(u32::MAX);
/// One side of a part of the picture, in pixels.
const PART: u32 = 512;
const MIPS: u32 = 5;
/// The most parts that one frame draws.
const PARTS: usize = 16;
const WIDTH: u32 = 16384;

/// The picture of the rock at the surface.
pub(super) struct RockView {
    key: ImageKey,
    /// The parts to draw again, by row and column.
    wait: BTreeSet<(u32, u32)>,
    /// The parts that show land.
    filled: BTreeSet<(u32, u32)>,
}

impl RockView {
    /// Adds the parts that a tile of the heightmap touches.
    fn add_tile(&mut self, map: &Heightmap, index: usize) {
        const STEPS: usize = 8;
        let (face, rect) = map.tile_rect(index);
        for i in 0..=STEPS {
            for j in 0..=STEPS {
                let x = rect.x0 + (rect.x1 - 1 - rect.x0) * i / STEPS;
                let y = rect.y0 + (rect.y1 - 1 - rect.y0) * j / STEPS;
                let d = map.texel_dir(face, x, y);
                let u = d[1].atan2(d[0]) / TAU + 0.5;
                let v = 0.5 - d[2].clamp(-1.0, 1.0).asin() / PI;
                // A pixel of space on each side reaches the next part.
                for (du, dv) in [(-1.5, -1.5), (1.5, -1.5), (-1.5, 1.5), (1.5, 1.5)] {
                    let w = f64::from(self.key.width);
                    let h = f64::from(self.key.height);
                    let x = (u * w + du).rem_euclid(w) as u32;
                    let y = (v * h + dv).clamp(0.0, h - 1.0) as u32;
                    self.wait.insert((y / PART, x / PART));
                }
            }
        }
    }
}

/// The premultiplied pixels of a part, with the shade of the relief. A pixel is
/// the mean of 4 places, because it can be larger than a rock cell. `None`: the
/// part has no land.
fn paint_part(map: &Heightmap, key: &ImageKey, row: u32, column: u32) -> Option<Vec<u8>> {
    let (w, h) = (f64::from(key.width), f64::from(key.height));
    // The half places of the pixels, with one more pixel to the south-east.
    let count = PART as usize * 2 + 2;
    let along = |first: u32, i: usize| f64::from(first * PART) + (i as f64 + 0.5) / 2.0;
    let across: Vec<(f64, f64)> = (0..count)
        .map(|i| (along(column, i) / w - 0.5) * TAU)
        .map(f64::sin_cos)
        .collect();
    let down: Vec<(f64, f64)> = (0..count)
        .map(|i| (0.5 - along(row, i) / h) * PI)
        .map(f64::sin_cos)
        .collect();
    let place = |x: usize, y: usize| {
        let ((s, c), (sin, cos)) = (across[x], down[y]);
        [cos * c, cos * s, sin]
    };
    let elevation = map.elevation();
    let ground = |x, y| elevation.meters(map.sample(place(x, y))).max(0.0);
    // Meters along the diagonal of a pixel, on a world as large as the Earth.
    let run = 40_000_000.0 / w * 1.4;
    let mut rgba = vec![0; (PART * PART * 4) as usize];
    let mut land = false;
    for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i % PART as usize * 2, i / PART as usize * 2);
        let (mut sum, mut hits) = ([0.0; 3], 0.0);
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            if let Some(kind) = map.rock_stack_type_at(place(x + dx, y + dy)) {
                let color = ROCK_STACK_COLORS[usize::from(kind)];
                (0..3).for_each(|c| sum[c] += f64::from(color[c]));
                hits += 1.0;
            }
        }
        if hits == 0.0 {
            continue;
        }
        // The light comes from the north-west.
        let slope = (ground(x + 2, y + 2) - ground(x, y)) / run;
        let shade = (1.0 - 3.0 * slope).clamp(0.45, 1.35);
        for c in 0..3 {
            pixel[c] = (sum[c] * shade / 4.0).min(255.0 * hits / 4.0) as u8;
        }
        pixel[3] = (255.0 * hits / 4.0) as u8;
        land = true;
    }
    land.then_some(rgba)
}

/// The picture at half the size.
fn halve(rgba: &[u8], side: usize) -> Vec<u8> {
    let half = side / 2;
    let mut out = Vec::with_capacity(half * half * 4);
    for y in 0..half {
        for x in 0..half {
            for c in 0..4 {
                let at = |dx, dy| u32::from(rgba[((2 * y + dy) * side + 2 * x + dx) * 4 + c]);
                out.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8);
            }
        }
    }
    out
}

impl Globe {
    /// Turns the rock stacks of the height layer that the brush paints on or
    /// off, and shows or hides their colors.
    pub fn set_rock(&mut self, on: bool, colors: bool) {
        let want = on && self.height;
        if want != self.map.has_rock_stack() {
            self.map
                .set_rock_stack(want.then_some(u64::from(self.world_seed)));
        }
        if !on {
            for map in self.layers.iter_mut().filter_map(|l| l.full.as_mut()) {
                map.set_rock_stack(None);
            }
        }
        let show = (want && colors).then_some(self.raster).flatten();
        if self.rock_shown != show {
            self.rock_shown = show;
            self.rock_view = None;
            if let Some(stack) = self.stack.take() {
                self.stack = Some(self.with_rock(stack));
            }
        }
    }

    /// The seed of the rock of the stroke that starts.
    pub(super) fn rock_seed(&self) -> u64 {
        u64::from(self.world_seed) << 32 ^ self.strokes
    }

    /// The layers with the picture of the rock above its height layer.
    pub(super) fn with_rock(&self, mut stack: Vec<StackItem>) -> Vec<StackItem> {
        stack.retain(|item| !matches!(item, StackItem::Image { id, .. } if *id == ROCK_IMAGE));
        let at = stack.iter().position(
            |item| matches!(item, StackItem::Raster { id, .. } if Some(*id) == self.rock_shown),
        );
        if let Some(at) = at {
            let item = StackItem::Image {
                id: ROCK_IMAGE,
                opacity: 0.85,
                blend: BlendMode::Normal,
            };
            stack.insert(at + 1, item);
        }
        stack
    }

    /// Makes the copy of the picture on the GPU new, for example after the GPU
    /// lost it.
    pub(super) fn reset_rock_view(&mut self) {
        self.rock_view = None;
    }

    pub(super) fn rock_key(&self) -> Option<ImageKey> {
        self.rock_view.as_ref().map(|view| view.key)
    }

    pub(super) fn is_rock_image(id: ImageId) -> bool {
        id == ROCK_IMAGE
    }

    /// Draws the parts of the picture that changed. True while parts wait.
    pub(super) fn paint_rock(&mut self) -> bool {
        if self.rock_shown.is_none() || !self.map.has_rock_stack() {
            return false;
        }
        let tiles = self.map.take_rock_stack_dirty();
        if self.rock_view.is_none() {
            let limit = self.max_face_size.min(WIDTH as usize) as u32;
            // One pixel for each rock cell at the equator, if the device can.
            let width = (self.map.face_size() as u32 * 2).clamp(2048, limit.max(2048));
            self.generations += 1;
            let key = ImageKey {
                image: ROCK_IMAGE,
                generation: self.generations,
                level: 0,
                width,
                height: width / 2,
                mips: MIPS,
            };
            let rows = 0..key.height / PART;
            let all = rows.flat_map(|row| (0..key.width / PART).map(move |column| (row, column)));
            self.rock_view = Some(RockView {
                key,
                wait: all.collect(),
                filled: BTreeSet::new(),
            });
        } else if let Some(view) = &mut self.rock_view {
            for index in tiles {
                view.add_tile(&self.map, index);
            }
        }
        let Some(view) = &mut self.rock_view else {
            return false;
        };
        if view.wait.is_empty() {
            return false;
        }
        let room = PARTS.saturating_sub(self.link.image_queue() / MIPS as usize);
        let parts: Vec<(u32, u32)> = view.wait.iter().copied().take(room).collect();
        let _span = tracing::info_span!("globe.paint_rock", parts = parts.len()).entered();
        let (map, key) = (&self.map, view.key);
        let done: Vec<Option<Vec<u8>>> = std::thread::scope(|scope| {
            let work = |&(row, column): &(u32, u32)| {
                scope.spawn(move || paint_part(map, &key, row, column))
            };
            let threads: Vec<_> = parts.iter().map(work).collect();
            let join = threads.into_iter().map(|t| t.join().unwrap_or_default());
            join.collect()
        });
        for (part, rgba) in parts.into_iter().zip(done) {
            view.wait.remove(&part);
            let rgba = match rgba {
                Some(rgba) => {
                    view.filled.insert(part);
                    rgba
                }
                // The texture starts transparent.
                None if !view.filled.remove(&part) => continue,
                None => vec![0; (PART * PART * 4) as usize],
            };
            let mut rgba = rgba;
            for mip in 0..MIPS {
                let side = PART >> mip;
                let next = halve(&rgba, side as usize);
                self.link.push_image(ImageUpload {
                    key,
                    mip,
                    x: part.1 * side,
                    y: part.0 * side,
                    width: side,
                    height: side,
                    rgba: std::mem::replace(&mut rgba, next),
                });
            }
        }
        !view.wait.is_empty()
    }
}
