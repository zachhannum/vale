//! The levels brush.
//!
//! The user paints an area. The brush gives each old height in the area a new
//! height from a curve. The curve never goes down, so the order of the
//! heights stays the same. While sea level is locked, land stays land and sea
//! floor stays sea floor.

use std::sync::Arc;

use crate::area::{AreaGrid, Plane};
use crate::cube::{Elevation, FACES};
use crate::folds::TaperCurve;
use crate::heightmap::{Heightmap, Limits, TexelRect};
use crate::line::smoothstep;
use crate::math::V3;

/// The range of the feather, in kilometers, and its default.
pub const LEVELS_FEATHER_KM_RANGE: (f64, f64) = (0.0, 500.0);
pub const LEVELS_FEATHER_KM: f64 = 50.0;
/// The number of bars of the histogram of an area.
pub const LEVELS_BINS: usize = 64;
/// The room around the area on its grid, in texels.
const PAD: f64 = 4.0;
const MOST_NODES: usize = 3_000_000;
const ALL_LEVELS: usize = 1 << 16;

/// The new height of the highest ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LevelsTop {
    /// The old height above the base, times a factor. The base is the lowest
    /// ground, or sea level if the area has land and sea floor and sea level
    /// is locked.
    Scale(f64),
    /// In meters.
    Meters(f64),
}

/// The settings of the change of the heights.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LevelsSettings {
    /// The new height of the lowest ground, in meters. `None`: the old height.
    pub low_m: Option<f64>,
    pub top: LevelsTop,
    /// Land stays land, and sea floor stays sea floor.
    pub lock_sea: bool,
    /// The width of the blend inside the painted edge, in kilometers.
    pub feather_km: f64,
    /// From the lowest ground to the highest ground. If sea level is locked
    /// and the area has land and sea floor, from sea level to the highest
    /// ground.
    pub curve: TaperCurve,
    /// From sea level down to the lowest ground. It has an effect only if
    /// sea level is locked and the area has land and sea floor.
    pub sea_curve: TaperCurve,
}

impl Default for LevelsSettings {
    /// Settings that change no ground.
    fn default() -> LevelsSettings {
        let straight = TaperCurve::new(&[[0.0; 2]]);
        LevelsSettings {
            low_m: None,
            top: LevelsTop::Scale(1.0),
            lock_sea: true,
            feather_km: LEVELS_FEATHER_KM,
            curve: straight,
            sea_curve: straight,
        }
    }
}

/// A start for the curve and the new heights of the two ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LevelsPreset {
    /// Lowers the high ground most.
    Compress,
    /// Raises the high ground most.
    Expand,
    /// Brings the middle heights near to one height.
    Plateau,
}

impl LevelsPreset {
    pub const ALL: [LevelsPreset; 3] = [
        LevelsPreset::Compress,
        LevelsPreset::Expand,
        LevelsPreset::Plateau,
    ];

    /// The curve, and the new height of the highest ground.
    pub fn shape(self) -> (TaperCurve, LevelsTop) {
        let (points, scale): (&[[f64; 2]], f64) = match self {
            LevelsPreset::Compress => (
                &[[0.0, 0.0], [0.25, 0.325], [0.5, 0.583], [0.75, 0.804]],
                0.5,
            ),
            // A straight curve never lowers ground, also if the scale meets a limit.
            LevelsPreset::Expand => (&[[0.0, 0.0]], 1.5),
            LevelsPreset::Plateau => (&[[0.0, 0.0], [0.3, 0.5], [0.7, 0.6]], 1.0),
        };
        (TaperCurve::new(points), LevelsTop::Scale(scale))
    }
}

/// The new height of each old height of an area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LevelsChange {
    /// The old heights of the lowest and the highest ground, in meters.
    pub old: [f64; 2],
    /// Their new heights.
    pub new: [f64; 2],
    /// Whether sea level splits the change into the two curves.
    pub split: bool,
    curve: TaperCurve,
    sea_curve: TaperCurve,
}

impl LevelsChange {
    pub fn new(settings: &LevelsSettings, old: [f64; 2], elevation: Elevation) -> LevelsChange {
        let [low, high] = old;
        let sea = elevation.sea_level();
        let has_sea = u32::from(elevation.level(low)) < sea;
        let has_land = u32::from(elevation.level(high)) >= sea;
        let split = settings.lock_sea && has_sea && has_land;
        // The heights that an end can get.
        let (mut least, mut most) = (elevation.min, elevation.max);
        if settings.lock_sea && !split {
            if has_land {
                least = elevation.meters(sea as u16);
            } else {
                most = elevation.meters((sea - 1) as u16);
            }
        }
        let fit = |m: f64, least: f64, most: f64| m.min(most).max(least);
        let mut new_low = fit(
            settings.low_m.unwrap_or(low),
            least,
            if split { 0.0 } else { most },
        );
        let base = if split { 0.0 } else { low };
        let new_high = match settings.top {
            LevelsTop::Scale(1.0) => high,
            LevelsTop::Scale(scale) => base + scale.max(0.0) * (high - base),
            LevelsTop::Meters(m) => m,
        };
        let mut new_high = fit(new_high, if split { 0.0 } else { least }, most);
        if new_high < new_low {
            // An end with a height of its own takes the other end along.
            if settings.low_m.is_none() {
                new_low = new_high;
            } else {
                new_high = new_low;
            }
        }
        LevelsChange {
            old,
            new: [new_low, new_high],
            split,
            curve: settings.curve.rising(),
            sea_curve: settings.sea_curve.rising(),
        }
    }

    /// The new height of ground at an old height, in meters.
    pub fn at(&self, m: f64) -> f64 {
        let ([low, high], [new_low, new_high]) = (self.old, self.new);
        if self.split {
            return if m >= 0.0 {
                new_high * self.curve.at((m / high).min(1.0))
            } else {
                new_low * self.sea_curve.at((m / low).min(1.0))
            };
        }
        let t = if high > low {
            ((m - low) / (high - low)).clamp(0.0, 1.0)
        } else {
            1.0
        };
        new_low + (new_high - new_low) * self.curve.at(t)
    }
}

/// The ground of an area from before the change.
#[derive(Clone, Debug, PartialEq)]
pub struct LevelsGround {
    /// The heights of the lowest and the highest ground, in meters.
    pub range: [f64; 2],
    /// The number of texels in each of `LEVELS_BINS` equal parts of the range,
    /// from the lowest ground up.
    pub bins: Vec<u32>,
}

/// The settings of a levels stroke.
#[derive(Clone, Debug, PartialEq)]
pub struct LevelsArea {
    /// The rings of the painted area, by the even-odd rule.
    pub rings: Vec<Vec<V3>>,
    /// A fixed place of the area, for example the first point of the paint.
    pub anchor: V3,
    pub settings: LevelsSettings,
    /// The radius of the world, in kilometers.
    pub world_km: f64,
    pub limits: Limits,
}

/// The change of a painted area, ready to lay.
#[derive(Clone, Debug)]
pub struct Levels {
    area: LevelsArea,
    grid: AreaGrid,
    /// The width of the feather, in radians.
    feather: f64,
    /// `None` if the area holds no texel.
    ground: Option<Arc<LevelsGround>>,
    /// The new height of each level of the ground, in meters, from the level
    /// `first`.
    table: Vec<f64>,
    first: u16,
    elevation: Elevation,
}

impl Levels {
    /// Builds the change of an area. `map` holds the ground from before
    /// the stroke.
    pub fn new(mut area: LevelsArea, map: &Heightmap) -> Levels {
        area.world_km = area.world_km.max(1.0);
        area.settings.feather_km =
            (area.settings.feather_km).clamp(LEVELS_FEATHER_KM_RANGE.0, LEVELS_FEATHER_KM_RANGE.1);
        let texel = std::f64::consts::FRAC_PI_2 / map.face_size() as f64;
        let pad = PAD * texel;
        let grid = AreaGrid::new(
            Plane::new(area.anchor),
            &area.rings,
            pad,
            |[x0, y0, x1, y1]| {
                let mut cell = texel;
                while ((x1 - x0 + 2.0 * pad) / cell).ceil() * ((y1 - y0 + 2.0 * pad) / cell).ceil()
                    > MOST_NODES as f64
                {
                    cell *= 2.0;
                }
                cell
            },
        );
        let elevation = map.elevation();
        let mut levels = Levels {
            feather: area.settings.feather_km / area.world_km,
            area,
            grid,
            ground: None,
            table: Vec::new(),
            first: 0,
            elevation,
        };
        let counts = levels.count(map);
        let used = |count: &u32| *count > 0;
        if let (Some(low), Some(high)) =
            (counts.iter().position(used), counts.iter().rposition(used))
        {
            let range = [low, high].map(|level| elevation.meters(level as u16));
            let mut bins = vec![0; LEVELS_BINS];
            for (k, count) in counts[low..=high].iter().enumerate() {
                bins[k * LEVELS_BINS / (high - low + 1)] += count;
            }
            let change = LevelsChange::new(&levels.area.settings, range, elevation);
            levels.table = (low..=high)
                .map(|level| change.at(elevation.meters(level as u16)))
                .collect();
            levels.first = low as u16;
            levels.ground = Some(Arc::new(LevelsGround { range, bins }));
        }
        levels
    }

    /// The settings, inside their limits.
    pub fn area(&self) -> &LevelsArea {
        &self.area
    }

    /// The ground of the area from before the change. `None` if the area
    /// holds no texel.
    pub fn ground(&self) -> Option<&Arc<LevelsGround>> {
        self.ground.as_ref()
    }

    fn inside(&self, p: V3) -> f64 {
        self.grid.sample_at(&self.grid.signed, p)
    }

    /// The number of texels of the area at each level.
    fn count(&self, map: &Heightmap) -> Vec<u32> {
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        let mut all = vec![0u32; ALL_LEVELS];
        for (face, &rect) in self.rects(map).iter().enumerate() {
            let Some(rect) = rect else { continue };
            let rows: Vec<usize> = (rect.y0..rect.y1).collect();
            let chunk = rows.len().div_ceil(threads).max(1);
            let parts: Vec<Vec<u32>> = std::thread::scope(|scope| {
                let handles: Vec<_> = (rows.chunks(chunk))
                    .map(|ys| {
                        scope.spawn(move || {
                            let mut counts = vec![0u32; ALL_LEVELS];
                            for &y in ys {
                                for x in rect.x0..rect.x1 {
                                    if self.inside(map.texel_dir(face, x, y)) > 0.0 {
                                        let level = map.get(face, x as i64, y as i64);
                                        counts[usize::from(level)] += 1;
                                    }
                                }
                            }
                            counts
                        })
                    })
                    .collect();
                handles.into_iter().map(|h| h.join().unwrap()).collect()
            });
            for part in parts {
                for (sum, count) in all.iter_mut().zip(part) {
                    *sum += count;
                }
            }
        }
        all
    }

    fn level_of(&self, start: u16, p: V3) -> u16 {
        let d = self.inside(p);
        if d <= 0.0 {
            return start;
        }
        let Some(&full_m) =
            (start.checked_sub(self.first)).and_then(|k| self.table.get(usize::from(k)))
        else {
            return start;
        };
        let w = if self.feather > 0.0 {
            smoothstep(0.0, self.feather, d)
        } else {
            1.0
        };
        let old_m = self.elevation.meters(start);
        let mut new = self.elevation.level(old_m + w * (full_m - old_m));
        if self.area.settings.lock_sea {
            let sea = self.elevation.sea_level();
            new = if u32::from(start) >= sea {
                new.max(sea as u16)
            } else {
                new.min((sea - 1) as u16)
            };
        }
        self.area.limits.apply(f64::from(start), f64::from(new)) as u16
    }

    /// The rectangle of each face that holds the texels of the area.
    pub fn rects(&self, map: &Heightmap) -> [Option<TexelRect>; FACES] {
        self.grid.rects(map)
    }
}

impl Heightmap {
    /// Lays a levels change on `ground`, or on the ground from before the
    /// stroke if `ground` is `None`. Returns the rectangle of each face that
    /// holds the texels that changed.
    pub fn lay_levels(
        &mut self,
        levels: &Levels,
        ground: Option<&Heightmap>,
    ) -> [Option<TexelRect>; FACES] {
        self.lay_levels_until(levels, ground, &|| false)
            .expect("the change does not stop")
    }

    /// Lays a levels change, as `lay_levels` does, and stops when `stop`
    /// returns true. A change that stops gives `None`, and it can leave a
    /// part of its texels laid.
    pub fn lay_levels_until(
        &mut self,
        levels: &Levels,
        ground: Option<&Heightmap>,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Option<[Option<TexelRect>; FACES]> {
        let rects = [levels.rects(self)];
        let level_of = |start, p| levels.level_of(start, p);
        self.lay_over_until(&rects, ground, level_of, stop)
            .map(|(_, touched)| touched)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::lonlat_to_dir;

    const KM: f64 = 6371.0;
    const N: usize = 128;

    /// A blob of about 2,000 by 1,500 km at the middle of face 0.
    fn area(settings: LevelsSettings) -> LevelsArea {
        let ring: Vec<V3> = (0..24)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / 24.0;
                let r = 1.0 + 0.2 * (3.0 * a).sin();
                lonlat_to_dir(9.0 * r * a.cos(), 6.5 * r * a.sin())
            })
            .collect();
        LevelsArea {
            anchor: ring[0],
            rings: vec![ring],
            settings,
            world_km: KM,
            limits: Limits::default(),
        }
    }

    /// A preset with no feather.
    fn preset(preset: LevelsPreset) -> LevelsSettings {
        let (curve, top) = preset.shape();
        LevelsSettings {
            curve,
            top,
            feather_km: 0.0,
            ..LevelsSettings::default()
        }
    }

    fn top(m: f64) -> LevelsSettings {
        LevelsSettings {
            top: LevelsTop::Meters(m),
            ..preset(LevelsPreset::Compress)
        }
    }

    /// Ground from below sea level to about 5,000 m, plus `shift_m`.
    fn ground(shift_m: f64) -> Heightmap {
        let mut map = Heightmap::new(N, 0);
        let e = map.elevation();
        for face in 0..FACES {
            for y in 0..N {
                for x in 0..N {
                    let p = map.texel_dir(face, x, y);
                    let m =
                        1500.0 + 2500.0 * (40.0 * p[1]).sin() * (30.0 * p[2]).cos() - 800.0 * p[0];
                    map.set(face, x, y, e.level(m + shift_m));
                }
            }
        }
        map
    }

    fn lay_on(area: LevelsArea, before: Heightmap) -> (Levels, Heightmap, Heightmap) {
        let mut map = before.snapshot();
        let c = Levels::new(area, &map);
        map.begin_stroke();
        map.lay_levels(&c, None);
        map.end_stroke();
        (c, before, map)
    }

    fn lay(settings: LevelsSettings) -> (Levels, Heightmap, Heightmap) {
        lay_on(area(settings), ground(0.0))
    }

    /// The old and the new level of each texel inside the area, in order.
    fn inside((c, before, after): &(Levels, Heightmap, Heightmap)) -> Vec<(u16, u16)> {
        let mut inside: Vec<(u16, u16)> = (texels(c, before, after).into_iter())
            .filter(|t| t.0 > 0.0)
            .map(|t| (t.1, t.2))
            .collect();
        inside.sort();
        inside
    }

    fn levels(map: &Heightmap) -> Vec<u16> {
        let n = map.face_size() as i64;
        (0..FACES)
            .flat_map(|face| (0..n).flat_map(move |y| (0..n).map(move |x| (face, x, y))))
            .map(|(face, x, y)| map.get(face, x, y))
            .collect()
    }

    /// Each texel: its signed distance to the edge, and its levels
    /// before and after.
    fn texels(c: &Levels, before: &Heightmap, after: &Heightmap) -> Vec<(f64, u16, u16)> {
        let mut out = Vec::new();
        for face in 0..FACES {
            for y in 0..N {
                for x in 0..N {
                    let p = before.texel_dir(face, x, y);
                    let (x, y) = (x as i64, y as i64);
                    out.push((
                        c.grid.signed_at(p),
                        before.get(face, x, y),
                        after.get(face, x, y),
                    ));
                }
            }
        }
        out
    }

    #[test]
    fn each_texel_inside_an_area_across_a_face_edge_goes_down() {
        let n = 1024;
        let mut map = Heightmap::new(n, 0);
        let e = map.elevation();
        let level = e.level(2000.0);
        for face in 0..FACES {
            for y in 0..n {
                for x in 0..n {
                    map.set(face, x, y, level);
                }
            }
        }
        // One low texel inside the area sets the base at sea level.
        let (face, x, y) = map.texel_of(lonlat_to_dir(45.0, 10.0));
        map.set(face, x, y, e.level(0.0));
        let ring: Vec<V3> = (0..48)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / 48.0;
                lonlat_to_dir(45.0 + 12.0 * a.cos(), 12.0 * a.sin())
            })
            .collect();
        let c = Levels::new(
            LevelsArea {
                anchor: ring[0],
                rings: vec![ring],
                settings: top(500.0),
                world_km: KM,
                limits: Limits::default(),
            },
            &map,
        );
        map.begin_stroke();
        map.lay_levels(&c, None);
        map.end_stroke();
        let texel = std::f64::consts::FRAC_PI_2 / n as f64;
        let mut inside = 0;
        for face in 0..FACES {
            for y in 0..n {
                for x in 0..n {
                    let low = map.get(face, x as i64, y as i64) == e.level(0.0);
                    if c.grid.signed_at(map.texel_dir(face, x, y)) > 2.0 * texel && !low {
                        inside += 1;
                        assert!(map.get(face, x as i64, y as i64) < level, "{face} {x} {y}");
                    }
                }
            }
        }
        assert!(inside > 0);
    }

    #[test]
    fn equal_areas_and_settings_give_equal_results() {
        let a = lay(top(1500.0)).2;
        let b = lay(top(1500.0)).2;
        assert!(levels(&a) == levels(&b));
        let c = lay(top(1000.0)).2;
        assert!(levels(&a) != levels(&c));
    }

    #[test]
    fn a_straight_curve_between_the_old_ends_changes_nothing() {
        for lock_sea in [true, false] {
            let straight = LevelsSettings {
                lock_sea,
                ..LevelsSettings::default()
            };
            let (c, before, after) = lay(straight);
            assert!(c.ground().is_some());
            assert!(levels(&before) == levels(&after));
            // The old heights of the ends as their new heights.
            let [low, high] = c.ground().unwrap().range;
            let (_, before, after) = lay(LevelsSettings {
                low_m: Some(low),
                top: LevelsTop::Meters(high),
                ..straight
            });
            assert!(levels(&before) == levels(&after));
        }
    }

    #[test]
    fn the_ends_land_on_their_new_heights() {
        for lock_sea in [true, false] {
            for high_m in [700.0, 9000.0] {
                let laid = lay(LevelsSettings {
                    low_m: Some(-3000.0),
                    lock_sea,
                    ..top(high_m)
                });
                let inside = inside(&laid);
                let e = laid.1.elevation();
                let (low, high) = (inside[0].1, inside[inside.len() - 1].1);
                assert!(low.abs_diff(e.level(-3000.0)) <= 1, "{low}");
                assert!(high.abs_diff(e.level(high_m)) <= 1, "{high}");
            }
        }
    }

    #[test]
    fn the_order_of_heights_inside_the_area_is_kept() {
        for lock_sea in [true, false] {
            for shape in LevelsPreset::ALL {
                let laid = lay(LevelsSettings {
                    lock_sea,
                    ..preset(shape)
                });
                let inside = inside(&laid);
                assert!(inside.iter().any(|(old, new)| old != new));
                assert!(inside.windows(2).all(|w| w[0].1 <= w[1].1), "{shape:?}");
            }
        }
    }

    #[test]
    fn a_curve_with_points_that_go_down_keeps_the_order() {
        let curve = TaperCurve::new(&[[0.0, 0.6], [0.3, 0.9], [0.6, 0.1]]);
        let inside = inside(&lay(LevelsSettings {
            curve,
            sea_curve: curve,
            ..preset(LevelsPreset::Plateau)
        }));
        assert!(inside.windows(2).all(|w| w[0].1 <= w[1].1));
    }

    #[test]
    fn ground_outside_the_area_does_not_change() {
        for shape in LevelsPreset::ALL {
            let (c, before, after) = lay(preset(shape));
            for (d, old, new) in texels(&c, &before, &after) {
                assert!(d > 0.0 || old == new);
            }
        }
    }

    #[test]
    fn a_locked_sea_level_keeps_land_as_land_and_sea_floor_as_sea_floor() {
        // Land and sea floor, only land, and only sea floor.
        for shift_m in [0.0, 6000.0, -12000.0] {
            for (low_m, high_m) in [(-9000.0, 9000.0), (4000.0, 9000.0), (-9000.0, -4000.0)] {
                let settings = LevelsSettings {
                    low_m: Some(low_m),
                    feather_km: 200.0,
                    ..top(high_m)
                };
                let laid = lay_on(area(settings), ground(shift_m));
                let sea = laid.1.elevation().sea_level();
                for (old, new) in inside(&laid) {
                    assert_eq!(u32::from(old) >= sea, u32::from(new) >= sea);
                }
            }
        }
    }

    #[test]
    fn a_compressed_coast_keeps_its_sea_floor() {
        let laid = lay(preset(LevelsPreset::Compress));
        let sea = laid.1.elevation().sea_level();
        let (floor, land): (Vec<_>, Vec<_>) =
            (inside(&laid).into_iter()).partition(|t| u32::from(t.0) < sea);
        assert!(!floor.is_empty() && floor.iter().all(|t| t.0 == t.1));
        assert!(land.iter().any(|t| t.1 < t.0) && land.iter().all(|t| t.1 <= t.0));
    }

    #[test]
    fn expand_lowers_no_ground_if_sea_level_stops_the_top() {
        // The highest ground is sea floor near sea level.
        let high = lay(LevelsSettings::default()).0.ground().unwrap().range[1];
        let settings = preset(LevelsPreset::Expand);
        for top_m in [-10.0, -500.0] {
            let laid = lay_on(area(settings), ground(top_m - high));
            assert!(inside(&laid).iter().all(|(old, new)| new >= old));
        }
    }

    #[test]
    fn with_no_lock_land_can_go_below_sea_level() {
        let laid = lay(LevelsSettings {
            lock_sea: false,
            ..top(-1500.0)
        });
        let sea = laid.1.elevation().sea_level();
        let inside = inside(&laid);
        assert!(inside.iter().any(|t| u32::from(t.0) >= sea));
        assert!(inside.iter().all(|t| u32::from(t.1) < sea));
    }

    #[test]
    fn the_floor_and_the_ceiling_limit_the_change() {
        let e = Heightmap::new(N, 0).elevation();
        let limits = Limits {
            floor: e.level(500.0),
            ceiling: e.level(4000.0),
        };
        let area = LevelsArea {
            limits,
            ..area(top(9000.0))
        };
        for (old, new) in inside(&lay_on(area, ground(0.0))) {
            if limits.holds(f64::from(old)) {
                assert!(limits.holds(f64::from(new)));
            } else {
                assert_eq!(old, new);
            }
        }
    }

    #[test]
    fn flat_ground_goes_to_the_new_height_of_the_highest_ground() {
        let mut flat = Heightmap::new(N, 0);
        let e = flat.elevation();
        for face in 0..FACES {
            for y in 0..N {
                for x in 0..N {
                    flat.set(face, x, y, e.level(800.0));
                }
            }
        }
        let laid = lay_on(area(top(300.0)), flat);
        assert!(inside(&laid).iter().all(|t| t.1 == e.level(300.0)));
    }

    #[test]
    fn the_histogram_counts_each_texel_of_the_area() {
        let laid = lay(LevelsSettings::default());
        let inside = inside(&laid);
        let ground = laid.0.ground().unwrap();
        assert_eq!(ground.bins.len(), LEVELS_BINS);
        assert_eq!(ground.bins.iter().sum::<u32>() as usize, inside.len());
        let e = laid.1.elevation();
        let ends = [inside[0].0, inside[inside.len() - 1].0].map(|level| e.meters(level));
        assert_eq!(ground.range, ends);
    }

    #[test]
    fn with_a_feather_the_ground_near_the_edge_changes_less_than_deep_inside() {
        let feather_km = 200.0;
        let (c, before, sharp) = lay(top(1500.0));
        let soft = lay(LevelsSettings {
            feather_km,
            ..top(1500.0)
        })
        .2;
        let width = feather_km / KM;
        let (mut near, mut deep) = (0, 0);
        let pairs = texels(&c, &before, &sharp)
            .into_iter()
            .zip(texels(&c, &before, &soft));
        for ((d, old, sharp), (_, _, soft)) in pairs {
            if d <= 0.0 || old < sharp + 50 {
                continue;
            }
            if d >= width {
                assert!(soft.abs_diff(sharp) <= 1);
                deep += 1;
            } else if d < 0.5 * width {
                assert!(old - soft < old - sharp);
                near += 1;
            }
        }
        assert!(near > 0 && deep > 0, "{near} {deep}");
    }
}
