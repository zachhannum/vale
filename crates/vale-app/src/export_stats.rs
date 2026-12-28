//! The levels of a region of a raster layer, for the export dialog: a
//! small image of the region, the histogram of its levels, and the range
//! of the levels. A worker thread computes them again after a change of the
//! region or of the levels. A read never waits for the worker: it gets the
//! old levels until the new ones arrive.

use std::collections::HashMap;
use std::sync::Arc;

use vale_store::RasterId;
use vale_terrain::{EquirectGrid, Heightmap, LonLatBounds};

use crate::areas::{Slot, start};
use crate::globe::Globe;
use crate::globe::export::level_rows;

/// The largest side of the preview image, in pixels.
pub const PREVIEW_SIDE: usize = 1024;

/// The levels of a region of a raster layer.
pub struct LevelStats {
    pub bounds: LonLatBounds,
    pub width: usize,
    pub height: usize,
    /// The map levels of a preview image of the bounds, row by row. Its
    /// longer side is at most `PREVIEW_SIDE` pixels.
    pub levels: Vec<u16>,
    /// The count of the pixels of `levels` below each level, from 0 to
    /// 65,536.
    cumulative: Box<[u32]>,
    /// The lowest and the highest level of the texels in the bounds.
    pub range: (u16, u16),
    /// True if `range` comes from the whole heightmap, not the reduced one.
    pub exact: bool,
}

impl LevelStats {
    /// The share of the preview pixels strictly below `low_level`, and the
    /// share strictly above `high_level`.
    pub fn clipped(&self, low_level: f64, high_level: f64) -> (f64, f64) {
        let total = f64::from(self.cumulative[65536]);
        if total == 0.0 {
            return (0.0, 0.0);
        }
        let place = |level: f64| level.clamp(0.0, 65536.0) as usize;
        let below = self.cumulative[place(low_level.ceil())];
        let at_most = self.cumulative[place(high_level.floor() + 1.0)];
        (
            f64::from(below) / total,
            f64::from(self.cumulative[65536] - at_most) / total,
        )
    }

    /// The map level of the preview pixel at a place in the bounds.
    pub fn level_at(&self, lon: f64, lat: f64) -> f64 {
        let b = &self.bounds;
        let x = (lon - b.west).rem_euclid(360.0) / b.lon_span() * self.width as f64;
        let y = (b.north - lat) / b.lat_span() * self.height as f64;
        let x = (x as usize).min(self.width - 1);
        let y = (y.max(0.0) as usize).min(self.height - 1);
        f64::from(self.levels[y * self.width + x])
    }

    /// The stats of the levels of `value` in `bounds`. `full` is the whole
    /// heightmap, if it is held, for the exact range.
    pub fn compute(value: &Heightmap, full: Option<&Heightmap>, bounds: LonLatBounds) -> Self {
        let (native_w, native_h) = EquirectGrid::native_size(value.face_size(), bounds);
        let scale = (PREVIEW_SIDE as f64 / native_w.max(native_h) as f64).min(1.0);
        let side = |native: usize| ((native as f64 * scale).round() as usize).max(1);
        let (width, height) = (side(native_w), side(native_h));
        let rows = level_rows(value, (width, height), bounds);
        let mut levels = vec![0u16; width * height];
        let mut means = vec![0.0; width];
        for (row, out) in levels.chunks_mut(width).enumerate() {
            rows(row, &mut means);
            for (out, &mean) in out.iter_mut().zip(&means) {
                *out = mean.round().clamp(0.0, 65535.0) as u16;
            }
        }
        let mut cumulative = vec![0u32; 65537].into_boxed_slice();
        for &level in &levels {
            cumulative[usize::from(level) + 1] += 1;
        }
        for i in 1..cumulative.len() {
            cumulative[i] += cumulative[i - 1];
        }
        LevelStats {
            bounds,
            width,
            height,
            levels,
            cumulative,
            range: full.unwrap_or(value).level_range_in(&bounds),
            exact: full.is_some(),
        }
    }
}

#[derive(Default)]
struct Entry {
    /// The bounds of the last job.
    bounds: Option<LonLatBounds>,
    /// The copies of the maps that the last job reads.
    value: Option<Heightmap>,
    full: Option<Heightmap>,
    stats: Slot<LevelStats>,
}

impl Entry {
    fn changed(&self, bounds: LonLatBounds, value: &Heightmap, full: Option<&Heightmap>) -> bool {
        let same = |a: Option<&Heightmap>, b: Option<&Heightmap>| match (a, b) {
            (Some(a), Some(b)) => a.same_tiles(b),
            (None, None) => true,
            _ => false,
        };
        self.bounds != Some(bounds)
            || !same(self.value.as_ref(), Some(value))
            || !same(self.full.as_ref(), full)
    }
}

/// The level stats of a region of each raster layer.
#[derive(Default)]
pub struct ExportStats {
    entries: HashMap<RasterId, Entry>,
    /// The count of the jobs that started.
    jobs: usize,
}

impl ExportStats {
    /// The level stats of layer `id` in `bounds`. Starts a job if the
    /// bounds or the levels changed since the last job and no job runs.
    /// `None`: no job ended yet, or the globe does not hold the layer.
    pub fn get(
        &mut self,
        id: RasterId,
        bounds: LonLatBounds,
        globe: &Globe,
    ) -> Option<Arc<LevelStats>> {
        let value = globe.value_map(id)?;
        self.get_of(id, bounds, value, globe.raster_map(id), false)
    }

    /// [`ExportStats::get`] that waits for the stats of `bounds` and of the
    /// levels of this moment.
    pub fn get_now(
        &mut self,
        id: RasterId,
        bounds: LonLatBounds,
        globe: &Globe,
    ) -> Option<Arc<LevelStats>> {
        let value = globe.value_map(id)?;
        let full = globe.raster_map(id);
        // A job of older input runs to its end before the new job starts.
        for _ in 0..2 {
            self.get_of(id, bounds, value, full, false);
            self.entries.get_mut(&id)?.stats.poll(true);
        }
        self.get_of(id, bounds, value, full, true)
    }

    fn get_of(
        &mut self,
        id: RasterId,
        bounds: LonLatBounds,
        value: &Heightmap,
        full: Option<&Heightmap>,
        wait: bool,
    ) -> Option<Arc<LevelStats>> {
        let entry = self.entries.entry(id).or_default();
        let busy = entry.stats.poll(false);
        if entry.changed(bounds, value, full) && !busy && !wait {
            let (value, full) = (value.snapshot(), full.map(Heightmap::snapshot));
            let input = (value.snapshot(), full.as_ref().map(Heightmap::snapshot));
            entry.stats.job = start(move || {
                let (value, full) = input;
                LevelStats::compute(&value, full.as_ref(), bounds)
            });
            (entry.value, entry.full, entry.bounds) = (Some(value), full, Some(bounds));
            self.jobs += 1;
        }
        entry.stats.done.clone()
    }

    /// Keeps the stats of only the layers for which `keep` is true.
    pub fn retain(&mut self, mut keep: impl FnMut(RasterId) -> bool) {
        self.entries.retain(|id, _| keep(*id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats(levels: Vec<u16>) -> LevelStats {
        let mut cumulative = vec![0u32; 65537].into_boxed_slice();
        for &level in &levels {
            cumulative[usize::from(level) + 1] += 1;
        }
        for i in 1..cumulative.len() {
            cumulative[i] += cumulative[i - 1];
        }
        LevelStats {
            bounds: LonLatBounds::WORLD,
            width: levels.len(),
            height: 1,
            levels,
            cumulative,
            range: (0, 65535),
            exact: true,
        }
    }

    #[test]
    fn the_clipped_shares_come_from_the_histogram() {
        let stats = stats(vec![0, 100, 100, 200, 300, 400, 500, 65535]);
        assert_eq!(stats.clipped(0.0, 65535.0), (0.0, 0.0));
        // A pixel at the level of an end is not clipped.
        assert_eq!(stats.clipped(100.0, 500.0), (1.0 / 8.0, 1.0 / 8.0));
        assert_eq!(stats.clipped(100.5, 499.5), (3.0 / 8.0, 2.0 / 8.0));
        assert_eq!(stats.clipped(250.0, 250.0), (4.0 / 8.0, 4.0 / 8.0));
        assert_eq!(stats.clipped(-100.0, 70000.0), (0.0, 0.0));
        assert_eq!(stats.clipped(70000.0, -100.0), (1.0, 1.0));
    }

    #[test]
    fn the_stats_of_a_map_have_its_levels_and_its_range() {
        let mut map = Heightmap::new(16, 1000);
        map.set(4, 8, 8, 9000);
        let stats = LevelStats::compute(&map, None, LonLatBounds::WORLD);
        assert_eq!((stats.width, stats.height), (64, 32));
        assert_eq!(stats.levels.len(), 64 * 32);
        assert_eq!(stats.range, (1000, 9000));
        assert!(!stats.exact);
        let region = LonLatBounds::from_degrees(0.0, 90.0, -90.0, 0.0);
        let stats = LevelStats::compute(&map, Some(&map), region);
        assert_eq!((stats.width, stats.height), (16, 16));
        assert!(stats.exact);
    }

    #[test]
    fn a_new_job_starts_only_after_a_change_of_the_bounds_or_the_tiles() {
        let id = RasterId(1);
        let mut map = Heightmap::new(16, 1000);
        let mut cache = ExportStats::default();
        let world = LonLatBounds::WORLD;
        let get = |cache: &mut ExportStats, map: &Heightmap, bounds| {
            let got = cache.get_of(id, bounds, map, None, false);
            cache.entries.get_mut(&id).unwrap().stats.poll(true);
            got
        };
        assert!(get(&mut cache, &map, world).is_none());
        assert_eq!(cache.jobs, 1);
        let done = get(&mut cache, &map, world).unwrap();
        assert_eq!(cache.jobs, 1);
        assert_eq!(done.range, (1000, 1000));

        // While a job runs, a change starts no second job.
        let (tx, rx) = std::sync::mpsc::channel();
        cache.entries.get_mut(&id).unwrap().stats.job = Some(rx);
        let region = LonLatBounds::from_degrees(-20.0, 40.0, -10.0, 30.0);
        cache.get_of(id, region, &map, None, false);
        assert_eq!(cache.jobs, 1);
        drop(tx);
        assert!(get(&mut cache, &map, region).is_some());
        assert_eq!(cache.jobs, 2);
        let done = get(&mut cache, &map, region).unwrap();
        assert_eq!((cache.jobs, done.bounds), (2, region));

        // The same bounds as the last job start no job.
        get(&mut cache, &map, region);
        assert_eq!(cache.jobs, 2);
        let jobs = 2;
        let other = region;

        map.set(0, 3, 3, 4000);
        get(&mut cache, &map, other);
        assert_eq!(cache.jobs, jobs + 1);
        get(&mut cache, &map, other);
        assert_eq!(cache.jobs, jobs + 1);
    }
}
