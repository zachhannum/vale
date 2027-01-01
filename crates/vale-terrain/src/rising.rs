//! The strokes that raise land and erode it with particles: the uplift brush
//! and the range brush.
//!
//! A stroke does its work in groups of stamps or in parts of the line. Only
//! the stamps and the line set the groups, the windows, and the number of
//! steps. Thus equal strokes give equal ground, and the speed of the device
//! has no effect.

use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;

use crate::erode::{ErodeBrush, ErodeStep, Erosion, FineErosion, ParticleBrush, Uneven};
use crate::flow::{Window, WindowHeights};
use crate::heightmap::{Heightmap, Limits, Mode, Stamp};
use crate::math::{V3, dot};
use crate::particles::{ParticleSettings, RunWater};
use crate::range::{RangeLine, raise_range};
use crate::strata::Strata;

/// The time of one step of the particles for an erosion setting of 1, in
/// million years.
const STEP_MYR: f64 = 0.2;

/// The number of stamps of a group of an uplift.
const GROUP: usize = 4;

/// The stamps of a group are nearer to its first stamp than this number of
/// brush radii.
const GROUP_REACH: f64 = 0.5;

/// The number of steps of the particles after each stamp of an uplift, and
/// after the last one.
const STAMP_RUNS: usize = 3;
const LAST_RUNS: usize = 16;

/// The particles of an uplift erode the stamps up to this distance behind the
/// newest one, in brush radii.
const TRAIL: f64 = 1.5;

/// An uplift makes one weather stamp for this number of its stamps.
const WEATHER_EVERY: usize = 4;

/// The length of a part of a range, in brush radii, and the number of steps of
/// the particles after each part.
const PART: f64 = 0.25;
const PART_RUNS: usize = 3;

/// The distance from the middle of the window to its sides, in brush radii.
const UPLIFT_ROOM: f64 = 2.4;
const RANGE_ROOM: f64 = 2.3;

/// The distance of the middle of the window behind the open end of a range,
/// in brush radii.
const RANGE_MIDDLE: f64 = 1.75;

/// The valleys of the land of a stroke.
struct Valleys {
    /// Rivers cut rising land faster than old land by this factor.
    cut: f32,
    /// The settings of the particles with these names.
    rise_km: f32,
    deep: f32,
    hold: f32,
}

/// Hard rock of an uplift stays as tall peaks, and the valleys open in soft
/// rock.
const UPLIFT_VALLEYS: Valleys = Valleys {
    cut: 2.0,
    rise_km: 70.0,
    deep: 0.2,
    hold: 0.7,
};
const RANGE_VALLEYS: Valleys = Valleys {
    cut: 2.5,
    rise_km: 75.0,
    deep: 0.0,
    hold: 0.0,
};

/// The largest part of the rise that a place loses for an erosion setting of
/// 1, and the size of the blocks that rise by different amounts, in
/// kilometers. Without them, the rivers of an uplift are parallel, and the
/// ridges of a range close off the ground between them.
const UPLIFT_UNEVEN: (f64, f64) = (0.75, 45.0);
const RANGE_UNEVEN: (f64, f64) = (0.7, 55.0);

/// No place loses more than this part of its rise.
const MOST_UNEVEN: f64 = 0.8;

/// Keeps this noise apart from the noise that turns the water.
const SALT_UNEVEN: u32 = 0x5bd1;

/// The hidden rock of an uplift on a layer without rock: the difference in
/// hardness between the hardest and the softest places, and the size of the
/// places, in kilometers.
const HIDDEN_ROCK: (f64, f64) = (0.5, 25.0);
const SALT_ROCK: u32 = 0x3c6e;

/// The largest size of these blocks, in brush radii.
const UNEVEN_REACH: f64 = 0.7;

/// The largest cell of a stroke with particles, in kilometers. The rivers are
/// some cells wide.
const CELL_KM: f64 = 1.6;

/// The least and the most cells along one side of the window of a stroke with
/// particles.
const LEAST_CELLS: usize = 128;
const MOST_CELLS: usize = 768;

impl Window {
    pub(crate) const LEAST_PARTICLE_CELLS: usize = LEAST_CELLS;
    pub(crate) const MOST_PARTICLE_CELLS: usize = MOST_CELLS;

    /// The width of the cells of a small brush with particles, in texels.
    pub fn particle_cell(face_size: usize, world_km: f64) -> usize {
        let texel_km = world_km * FRAC_PI_2 / face_size as f64;
        let mut cell = 1;
        while 2 * cell <= face_size / LEAST_CELLS && (2 * cell) as f64 * texel_km <= CELL_KM {
            cell *= 2;
        }
        cell
    }

    /// The window of a stroke with particles around `center`, with the
    /// distance `reach` to its sides, in radians. The size of its cells comes
    /// from the world and not from the brush, so the rivers do not follow the
    /// size of the brush. Only a reach that is too large for `MOST_CELLS`
    /// cells gets larger ones.
    pub fn of_particles(center: V3, reach: f64, face_size: usize, world_km: f64) -> Window {
        let texel_km = world_km * FRAC_PI_2 / face_size as f64;
        let mut cell = Window::particle_cell(face_size, world_km);
        let texels = 2.0 * reach * world_km / texel_km;
        while texels / cell as f64 > MOST_CELLS as f64 && 2 * cell <= face_size / LEAST_CELLS {
            cell *= 2;
        }
        let across = texels / cell as f64;
        let cells = (across.ceil() as usize).next_multiple_of(8);
        let cells = cells.clamp(LEAST_CELLS, MOST_CELLS).min(face_size / cell);
        Window::centered(center, face_size, cell, cells).within_reach()
    }

    /// The window, moved so that it does not go too far past an edge of its
    /// face.
    pub fn within_reach(mut self) -> Window {
        let (n, cell, cells) = (self.face_size, self.cell, self.cells);
        // The window ends less than half a face past the face edge.
        let step = cell as i64;
        let past = (n as i64 / 2 - 1) / step * step;
        let last = n as i64 + past - (cells * cell) as i64;
        self.x0 = self.x0.clamp(-past, last);
        self.y0 = self.y0.clamp(-past, last);
        self
    }

    /// Whether the circle of a brush leaves the window. `room` is the distance
    /// from the middle of the window to its sides, in brush radii.
    fn leaves(&self, center: V3, radius: f64, room: f64) -> bool {
        let Some((u, v)) = self.place(center) else {
            return true;
        };
        let cells = self.cells as f64;
        let reach = 1.05 * radius * self.face_size as f64 / FRAC_PI_2 / self.cell as f64;
        // A window as wide as a face cannot give more room.
        let reach = reach.min(cells / 2.0 / room);
        u.min(v).min(cells - u).min(cells - v) < reach
    }
}

/// The settings of a stroke that raises land and erodes it with particles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RisingSpec {
    /// The settings of the particles. The stroke sets the time of a step.
    pub settings: ParticleSettings,
    /// The erosion setting, from 0 to 1.
    pub erosion: f64,
    /// The seed and the branching of the noise that turns the water.
    pub branching: (u32, f64),
    pub limits: Limits,
    /// The radius of the world, in kilometers.
    pub world_km: f64,
}

/// A stroke that raises land and erodes it with particles.
pub struct RisingStroke {
    spec: RisingSpec,
    /// The ground before the stroke.
    before: Heightmap,
    /// The ground before the stroke with only the uplift.
    raised: Heightmap,
    /// The ground of the stroke.
    ground: Heightmap,
    erosion: Option<Erosion>,
    device: Option<Arc<dyn RunWater>>,
    /// The stamps after the last whole group.
    stamps: Vec<Stamp>,
    /// The newest stamps of the stroke, which still erode.
    trail: Vec<ErodeBrush>,
    /// The weather stamps for the end of the stroke, and the number of all the
    /// uplift stamps.
    weather: Vec<Stamp>,
    count: usize,
    /// The distance along the line up to which the range is done.
    lifted: f64,
    /// The steps of the particles, for the fine pass, and the largest width of
    /// their cells in texels.
    steps: FineErosion,
    cell: usize,
}

/// Adds `step` to the sum of steps on the same cells.
fn merge(sum: &mut Option<ErodeStep>, step: &ErodeStep) {
    match sum {
        Some(sum) => {
            sum.merge(step);
        }
        None => *sum = Some(step.clone()),
    }
}

fn angle(a: V3, b: V3) -> f64 {
    dot(a, b).clamp(-1.0, 1.0).acos()
}

impl RisingStroke {
    pub fn new(ground: Heightmap, spec: RisingSpec) -> RisingStroke {
        RisingStroke {
            spec,
            before: ground.snapshot(),
            raised: ground.snapshot(),
            ground,
            erosion: None,
            device: None,
            stamps: Vec::new(),
            trail: Vec::new(),
            weather: Vec::new(),
            count: 0,
            lifted: 0.0,
            steps: FineErosion::default(),
            cell: 1,
        }
    }

    /// Sets the device that runs the water. `None`: the CPU. The ground is
    /// equal with both.
    pub fn set_device(&mut self, device: Option<Arc<dyn RunWater>>) {
        self.device = device;
    }

    /// The ground of an uplift. That of a range has only the detail of the
    /// cells.
    pub fn ground(&self) -> &Heightmap {
        &self.ground
    }

    /// Adds the next stamps of an uplift, and does the work of each whole
    /// group. With `last`, the stroke ends, and the work of all the stamps is
    /// done. The rock of `strata` goes up with the ground. `each` gets the
    /// erosion of each group, and the work stops if it returns `false`.
    pub fn uplift(
        &mut self,
        stamps: &[Stamp],
        last: bool,
        mut strata: Option<&mut Strata>,
        mut each: impl FnMut(ErodeStep) -> bool,
    ) {
        self.stamps.extend_from_slice(stamps);
        while let Some(count) = self.group(last) {
            let group: Vec<Stamp> = self.stamps.drain(..count).collect();
            let step = self.uplift_group(&group, strata.as_deref_mut());
            if !each(step) {
                return;
            }
        }
        if last {
            self.end_uplift(strata.as_deref(), each);
        }
    }

    /// The number of stamps of the next group, or `None` if more stamps can
    /// join it.
    fn group(&self, last: bool) -> Option<usize> {
        let first = self.stamps.first()?;
        let far = |stamp: &Stamp| angle(first.center, stamp.center) > GROUP_REACH * first.radius;
        let near = self.stamps.iter().position(far);
        let count = near.unwrap_or(self.stamps.len()).min(GROUP);
        (last || near.is_some() || count == GROUP).then_some(count)
    }

    fn uplift_group(&mut self, stamps: &[Stamp], strata: Option<&mut Strata>) -> ErodeStep {
        let middle = stamps[stamps.len() / 2];
        let room = |stamp: &Stamp| (stamp.center, stamp.radius);
        self.follow(
            middle.center,
            middle.radius,
            UPLIFT_ROOM,
            stamps.iter().map(room),
        );
        self.raised.uplift_all(stamps);
        self.ground.uplift_all(stamps);
        self.read_rock(strata.map(|strata| {
            strata.uplift(stamps);
            &*strata
        }));
        let mut sum: Option<ErodeStep> = None;
        let uneven = self.uneven(UPLIFT_UNEVEN, middle.radius);
        let soft = self.soft();
        let erosion = self.erosion.as_mut().expect("the stroke has a window");
        erosion.hide_rock(&soft);
        for stamp in stamps {
            let brush = ErodeBrush {
                center: stamp.center,
                radius: stamp.radius,
                hardness: stamp.hardness,
                flow: stamp.flow,
            };
            self.trail.push(brush);
            let near = |b: &ErodeBrush| angle(b.center, brush.center) <= TRAIL * brush.radius;
            self.trail.retain(near);
            let erosion = self.erosion.as_mut().expect("the stroke has a window");
            let [_, mut drops] = erosion.rise(&uneven, |erosion| erosion.uplift(&[brush], stamp));
            drops.set_rects(erosion.rects(&[brush], &[true]));
            merge(&mut sum, &drops);
            let step = self.erode(&UPLIFT_VALLEYS, STAMP_RUNS, &self.trail.clone());
            merge(&mut sum, &step);
            if self.count.is_multiple_of(WEATHER_EVERY) {
                self.weather.push(Stamp {
                    mode: Mode::Weather,
                    flow: stamp.flow * self.spec.erosion,
                    ..*stamp
                });
            }
            self.count += 1;
        }
        let step = sum.expect("a group has a stamp");
        self.ground.erode(&step);
        step
    }

    /// The last steps of an uplift, and its weather.
    fn end_uplift(&mut self, strata: Option<&Strata>, mut each: impl FnMut(ErodeStep) -> bool) {
        if self.erosion.is_none() {
            return;
        }
        let step = self.erode(&UPLIFT_VALLEYS, LAST_RUNS, &self.trail.clone());
        self.ground.erode(&step);
        if !each(step) || !self.refine(&UPLIFT_VALLEYS, strata, each) {
            return;
        }
        for stamp in std::mem::take(&mut self.weather) {
            self.ground.stamp(&stamp);
        }
        self.free();
    }

    /// Does the work of each part of a range that more points of the line do
    /// not change. With `last`, the line has all its points, and the range
    /// ends. The rest is as for `uplift`.
    pub fn range(
        &mut self,
        line: &RangeLine,
        last: bool,
        mut strata: Option<&mut Strata>,
        mut each: impl FnMut(ErodeStep) -> bool,
    ) {
        let part = PART * line.spec().radius;
        while self.lifted + part <= line.settled() {
            // A later part of the line can come near to this one again. The
            // part does not read it, because a fast device does not have it.
            let u = self.lifted..self.lifted + part;
            let step = self.range_part(&line.until(u.end), u, strata.as_deref_mut());
            if !each(step) {
                return;
            }
        }
        if !last {
            return;
        }
        while self.lifted < line.length() {
            // The last part takes a short rest.
            let rest = line.length() - self.lifted;
            let end = if rest < 1.5 * part {
                line.length()
            } else {
                self.lifted + part
            };
            let step = self.range_part(line, self.lifted..end, strata.as_deref_mut());
            if !each(step) {
                return;
            }
        }
        self.free();
        self.refine(&RANGE_VALLEYS, strata.as_deref(), each);
    }

    /// The fine pass of the stroke. `each` gets the step of each tile, and the
    /// pass stops if it returns `false`. Returns whether the pass did not stop.
    fn refine(
        &mut self,
        valleys: &Valleys,
        strata: Option<&Strata>,
        mut each: impl FnMut(ErodeStep) -> bool,
    ) -> bool {
        self.free();
        let world_km = self.spec.world_km;
        let tiles = (self.steps).tiles(self.cell, self.ground.face_size(), world_km);
        let brush = ParticleBrush {
            settings: self.settings(valleys),
            world_km,
            runs: 1,
        };
        for tile in &tiles {
            let heights = |map: &Heightmap| WindowHeights::new(map, tile.window());
            let mut erosion = Erosion::window_alone(&heights(&self.ground));
            erosion.set_risen(&heights(&self.before), &heights(&self.raised));
            let (seed, branching) = self.spec.branching;
            erosion.set_branching(seed, branching);
            erosion.set_limits(self.spec.limits);
            erosion.set_rock(strata.map(|strata| strata.rock().clone()));
            if valleys.hold > 0.0 {
                erosion.hide_rock(&self.soft());
            }
            erosion.set_water_device(self.device.clone());
            let step = erosion.fine_tile(tile, &heights(&self.raised), &brush);
            self.ground.erode(&step);
            if !each(step) {
                return false;
            }
        }
        true
    }

    /// The places of soft rock of an uplift on a layer without rock.
    fn soft(&self) -> Uneven {
        Uneven {
            most: HIDDEN_ROCK.0,
            size: HIDDEN_ROCK.1 / self.spec.world_km,
            seed: self.spec.branching.0 ^ SALT_ROCK,
        }
    }

    fn range_part(
        &mut self,
        line: &RangeLine,
        u: std::ops::Range<f64>,
        strata: Option<&mut Strata>,
    ) -> ErodeStep {
        self.lifted = u.end;
        let r = line.spec().radius;
        let last = u.end >= line.length();
        // The middle of the ground that the part raises and erodes.
        let middle = line.at(u.end - if last { r } else { RANGE_MIDDLE * r });
        self.follow(middle, r, RANGE_ROOM, [(line.at(u.end), r)].into_iter());
        self.read_rock(strata.map(|strata| {
            strata.range(line, u.clone());
            &*strata
        }));
        let uneven = self.uneven(RANGE_UNEVEN, r);
        let erosion = self.erosion.as_mut().expect("the stroke has a window");
        let [rises, drops] = raise_range(erosion, line, u.clone(), &uneven);
        self.raised.erode(&rises);
        self.ground.erode(&rises);
        self.ground.erode(&drops);
        let step = self.erode(&RANGE_VALLEYS, PART_RUNS, &line.particle_brushes(u));
        self.ground.erode(&step);
        step
    }

    /// Gives the cells the raised rock.
    fn read_rock(&mut self, strata: Option<&Strata>) {
        if let (Some(erosion), Some(strata)) = (&mut self.erosion, strata) {
            erosion.set_rock(Some(strata.rock().clone()));
        }
    }

    /// Moves the window to `middle` if one of the circles of `near` leaves it.
    /// The circles are places and radii. Ground that comes back into the
    /// window has the rise and the erosion of the stroke.
    fn follow(
        &mut self,
        middle: V3,
        radius: f64,
        room: f64,
        mut near: impl Iterator<Item = (V3, f64)>,
    ) {
        let old = self.erosion.as_ref().and_then(Erosion::window_grid);
        if old.is_some_and(|old| !near.any(|(center, r)| old.leaves(center, r, room))) {
            return;
        }
        let n = self.ground.face_size();
        let window = Window::of_particles(middle, room * radius, n, self.spec.world_km);
        if old == Some(window) {
            return;
        }
        let heights = |map: &Heightmap| WindowHeights::new(map, window);
        let ground = heights(&self.ground);
        let mut erosion = match (&self.erosion, old) {
            (Some(erosion), Some(old)) if old.cells == window.cells => erosion.moved(&ground, None),
            _ => Erosion::window_alone(&ground),
        };
        erosion.set_risen(&heights(&self.before), &heights(&self.raised));
        let (seed, branching) = self.spec.branching;
        erosion.set_branching(seed, branching);
        erosion.set_limits(self.spec.limits);
        self.erosion = Some(erosion);
    }

    /// The unevenness of the rise under a brush of `radius` radians.
    fn uneven(&self, (most, size_km): (f64, f64), radius: f64) -> Uneven {
        Uneven {
            most: (most * self.spec.erosion.clamp(0.0, 1.0).sqrt()).min(MOST_UNEVEN),
            size: (size_km / self.spec.world_km).min(UNEVEN_REACH * radius),
            seed: self.spec.branching.0 ^ SALT_UNEVEN,
        }
    }

    /// The settings of the particles for these valleys.
    fn settings(&self, valleys: &Valleys) -> ParticleSettings {
        let mut settings = self.spec.settings;
        settings.cut *= valleys.cut;
        (settings.rise_km, settings.deep) = (valleys.rise_km, valleys.deep);
        settings.hold = valleys.hold;
        settings.time = (STEP_MYR * self.spec.erosion.clamp(0.0, 1.0)) as f32;
        settings
    }

    fn erode(&mut self, valleys: &Valleys, runs: usize, brushes: &[ErodeBrush]) -> ErodeStep {
        let settings = self.settings(valleys);
        self.steps
            .push(brushes, runs as f64 * f64::from(settings.time));
        let world_km = self.spec.world_km;
        let erosion = self.erosion.as_mut().expect("the stroke has a window");
        if let Some(window) = erosion.window_grid() {
            self.cell = self.cell.max(window.cell);
        }
        erosion.set_water_device(self.device.clone());
        erosion.particle_step(
            brushes,
            &ParticleBrush {
                settings,
                world_km,
                runs,
            },
        )
    }

    /// Frees the cells after the last step.
    fn free(&mut self) {
        if let Some(mut erosion) = self.erosion.take() {
            erosion.end_water();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cube::Elevation;
    use crate::math::lonlat_to_dir;
    use crate::range::RangeSpec;
    use crate::strata::StrataShape;

    const N: usize = 1024;
    const WORLD_KM: f64 = 1000.0;
    const TEXEL: f64 = FRAC_PI_2 / N as f64;
    const RADIUS: f64 = 20.0 * TEXEL;

    fn flat() -> Heightmap {
        Heightmap::new(N, Elevation::default().level(100.0))
    }

    fn stroke(ground: Heightmap, erosion: f64) -> RisingStroke {
        let spec = RisingSpec {
            settings: ParticleSettings::default(),
            erosion,
            branching: (3, 0.5),
            limits: Limits::default(),
            world_km: WORLD_KM,
        };
        RisingStroke::new(ground, spec)
    }

    /// The place at a number of brush radii along the equator.
    fn at(radii: f64) -> V3 {
        lonlat_to_dir((radii * RADIUS).to_degrees(), 0.0)
    }

    /// Uplift stamps from one place to another, in brush radii.
    fn stamps(from: f64, to: f64) -> Vec<Stamp> {
        let count = ((to - from).abs() / 0.12).ceil() as usize;
        let place = |k: usize| from + (to - from) * k as f64 / count as f64;
        let stamp = |k| Stamp {
            center: at(place(k)),
            radius: RADIUS,
            hardness: 0.3,
            flow: 1.0,
            mode: Mode::Uplift,
            level: 0,
            strength: 1000.0,
            lower: 0.0,
            talus: 2000.0,
            scale: 0.7 * RADIUS,
            seed: 3,
            motion: [0.0; 3],
            ridged: false,
            invert: false,
            relief: 1.0,
            grain: 0.0,
            channel: Default::default(),
            inlet: Default::default(),
            irregularity: 0.0,
            profile: None,
            limits: Default::default(),
        };
        (0..=count).map(stamp).collect()
    }

    fn levels(map: &Heightmap) -> Vec<u16> {
        let half = 200;
        let rect = crate::TexelRect {
            x0: N / 2 - half,
            y0: N / 2 - half,
            x1: N / 2 + half,
            y1: N / 2 + half,
        };
        let mut out = Vec::new();
        map.read_rect(0, rect, &mut out);
        out
    }

    fn line(to: f64) -> RangeLine {
        let spec = RangeSpec {
            radius: RADIUS,
            height: 12000.0,
            spacing: 0.4 * RADIUS,
            uniformity: 0.0,
            seed: 7,
            limits: Limits::default(),
        };
        let mut line = RangeLine::new(spec, N);
        for k in 0..=(to * 8.0) as usize {
            line.push(at(k as f64 / 8.0 - 2.0), 1.0);
        }
        line
    }

    #[test]
    fn the_speed_of_the_worker_does_not_change_an_uplift() {
        let all = stamps(-1.5, 1.5);
        // The number of new stamps at each request.
        let run = |counts: &[usize]| {
            let mut stroke = stroke(flat(), 0.5);
            let (mut rest, mut counts) = (&all[..], counts.iter().cycle());
            while !rest.is_empty() {
                let (now, later) = rest.split_at((*counts.next().unwrap()).min(rest.len()));
                stroke.uplift(now, false, None, |_| true);
                rest = later;
            }
            stroke.uplift(&[], true, None, |_| true);
            levels(stroke.ground())
        };
        let slow = run(&[1000]);
        assert!(slow != levels(&flat()));
        assert!(slow == run(&[1]));
        assert!(slow == run(&[3, 7]));
    }

    #[test]
    fn the_speed_of_the_worker_does_not_change_a_range() {
        let run = |lengths: &[f64]| {
            let mut stroke = stroke(flat(), 0.5);
            let mut map = flat();
            for (k, &length) in lengths.iter().enumerate() {
                let last = k + 1 == lengths.len();
                stroke.range(&line(length), last, None, |step| {
                    map.erode(&step);
                    true
                });
            }
            (levels(stroke.ground()), levels(&map))
        };
        let slow = run(&[4.0]);
        assert!(slow.0 != levels(&flat()) && slow.1 != levels(&flat()));
        assert!(slow == run(&[0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0]));
        assert!(slow == run(&[2.25, 4.0]));
    }

    #[test]
    fn ground_that_comes_back_into_the_window_has_the_rise_and_the_erosion() {
        let mut stroke = stroke(flat(), 0.5);
        let window = |stroke: &RisingStroke| {
            let erosion = stroke.erosion.as_ref().unwrap();
            erosion.window_grid().unwrap()
        };
        stroke.uplift(&stamps(0.0, 1.0), false, None, |_| true);
        let first = window(&stroke);
        stroke.uplift(&stamps(1.0, 9.0), false, None, |_| true);
        let far = window(&stroke);
        assert!(far.place(at(0.0)).is_none_or(|(u, _)| u < 0.0));
        stroke.uplift(&stamps(9.0, 1.0), false, None, |_| true);
        assert!(window(&stroke) != far);
        assert!(window(&stroke).place(at(0.0)).unwrap().0 > 0.0);
        assert_eq!(first.cell, far.cell);
        let window = window(&stroke);
        let read = |map: &Heightmap| WindowHeights::new(map, window);
        let (before, raised) = (read(&stroke.before), read(&stroke.raised));
        let ground = read(&stroke.ground);
        let erosion = stroke.erosion.as_ref().unwrap();
        let (u, v) = window.place(at(0.0)).unwrap();
        let i = v as usize * window.cells + u as usize;
        assert!(raised.levels[i] > before.levels[i] + 1000);
        assert!(ground.levels[i] < raised.levels[i]);
        let per_level = stroke.ground.elevation().meters_per_level() as f32;
        let rise = f32::from(raised.levels[i] - before.levels[i]) * per_level;
        assert!((erosion.risen()[i] - rise).abs() < 2.0);
    }

    #[test]
    fn a_stroke_with_no_erosion_only_raises_the_land() {
        let mut stroke = stroke(flat(), 0.0);
        let stamps = stamps(-0.5, 0.5);
        stroke.uplift(&stamps, true, None, |_| true);
        let mut raised = flat();
        raised.uplift_all(&stamps);
        assert!(levels(stroke.ground()) == levels(&raised));
    }

    #[test]
    fn an_uplift_and_a_range_read_the_raised_rock() {
        let run = |range: bool, rock: bool| {
            let mut map = flat();
            map.set_rock_detail(Some(1));
            let shape = if range {
                StrataShape::Belt
            } else {
                StrataShape::Dome(1500.0)
            };
            let mut strata = rock
                .then(|| Strata::new(map.snapshot(), shape, RADIUS, 1, true))
                .flatten();
            assert_eq!(strata.is_some(), rock);
            let mut stroke = stroke(map, 0.5);
            if range {
                stroke.range(&line(3.0), true, strata.as_mut(), |_| true);
            } else {
                stroke.uplift(&stamps(-0.5, 0.5), true, strata.as_mut(), |_| true);
            }
            levels(stroke.ground())
        };
        for range in [false, true] {
            assert!(run(range, true) != run(range, false), "{range}");
        }
    }
}
