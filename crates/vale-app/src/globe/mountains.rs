//! The Mountains brush of the globe. The pen paints the area of a mountain
//! range, and the worker of `area` builds the mountains of the newest area
//! while the pen paints.

use std::sync::Arc;

use vale_terrain::{FACES, Heightmap, MountainArea, Mountains, RunWater, TexelRect};

use super::area::Stop;
use super::islands::joined;

pub use super::area::Step;
#[cfg(test)]
use super::{area::KEPT_STROKES, islands::ChainTexels};

/// The worker of the Mountains brush.
pub type Mountaineer = super::area::AreaWorker<Mountains>;

/// The area of the Mountains mode, and the GPU that runs its particles.
#[derive(Clone)]
pub struct MountainWork {
    pub area: MountainArea,
    /// `None`: the CPU runs the particles. The ground is equal with both.
    pub water: Option<Arc<dyn RunWater>>,
}

impl From<MountainArea> for MountainWork {
    fn from(area: MountainArea) -> MountainWork {
        MountainWork { area, water: None }
    }
}

impl super::area::AreaBrush for Mountains {
    type Area = MountainWork;

    fn grow(
        work: MountainWork,
        ground: &Heightmap,
        base: Option<&Mountains>,
        stop: Stop,
    ) -> Option<Mountains> {
        Mountains::grow_until(work.area, ground, base, work.water, stop)
    }

    fn same_settings(a: &MountainWork, b: &MountainWork) -> bool {
        let (a, b) = (&a.area, &b.area);
        let values = |m: &MountainArea| {
            [
                m.height_m, m.plateau, m.basins, m.valleys, m.variance, m.divide, m.world_km,
            ]
        };
        let water = |m: &MountainArea| m.water.map(|water| water.settings);
        values(a) == values(b)
            && water(a) == water(b)
            && (a.seed, a.limits, a.rock) == (b.seed, b.limits, b.rock)
    }

    fn with_rings(settings: &MountainWork, rings: &MountainWork) -> MountainWork {
        let mut work = settings.clone();
        work.area.rings = rings.area.rings.clone();
        work.area.anchor = rings.area.anchor;
        work
    }

    fn lay(
        &self,
        work: &mut Heightmap,
        old: Option<&Mountains>,
        fresh: bool,
        ground: &Heightmap,
        stop: Stop,
    ) -> Option<[Option<TexelRect>; FACES]> {
        let changes = self.changes(old.filter(|_| !fresh));
        let mut rects = work.mountain_changes_until(self, &changes, ground, stop)?;
        // A fresh build lays each part of the old mountains too.
        if fresh && let Some(old) = old {
            let more = work.mountain_changes_until(self, &old.changes(None), ground, stop)?;
            rects = joined(rects, more);
        }
        Some(rects)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use vale_terrain::{Elevation, Limits, MOUNTAINS_HEIGHT_M};

    use super::*;
    use crate::globe::area::{band, combine, ring_dirs};
    use crate::globe::math::{V3, lonlat_to_dir};
    use crate::globe::snap::PathVertex;

    const N: usize = 128;
    const KM: f64 = 6371.0;

    fn ground() -> Heightmap {
        Heightmap::new(N, Elevation::default().level(200.0))
    }

    /// The points of a stroke along the equator, from `from` to `to`
    /// degrees.
    fn stroke(from: f64, to: f64) -> Vec<(V3, f64)> {
        let steps = ((to - from).abs() * 4.0).ceil() as usize;
        (0..=steps)
            .map(|k| {
                let lon = from + (to - from) * k as f64 / steps as f64;
                (lonlat_to_dir(lon, 0.0), 1.0)
            })
            .collect()
    }

    const RADIUS: f64 = 150.0 / KM;

    fn area(rings: &[Vec<PathVertex>]) -> MountainArea {
        MountainArea {
            rings: ring_dirs(rings),
            anchor: lonlat_to_dir(0.0, 0.0),
            height_m: MOUNTAINS_HEIGHT_M,
            world_km: KM,
            seed: 7,
            limits: Limits::default(),
            plateau: 0.0,
            basins: 0.0,
            valleys: 0.3,
            variance: 0.5,
            divide: 0.5,
            rock: None,
            water: None,
        }
    }

    fn wait(mountaineer: &mut Mountaineer) -> Vec<ChainTexels> {
        let mut out = Vec::new();
        for _ in 0..4000 {
            while let Some(texels) = mountaineer.poll() {
                out.push(texels);
            }
            if mountaineer.idle() {
                return out;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the mountains did not arrive");
    }

    /// The heightmap after the texels.
    fn after(results: &[ChainTexels]) -> Heightmap {
        let mut map = ground();
        for (face, rect, data) in results.iter().flatten() {
            map.store_rect(*face, *rect, data);
        }
        map
    }

    fn same(a: &Heightmap, b: &Heightmap) -> bool {
        let all = TexelRect {
            x0: 0,
            y0: 0,
            x1: N,
            y1: N,
        };
        (0..FACES).all(|face| {
            let (mut x, mut y) = (Vec::new(), Vec::new());
            a.read_rect(face, all, &mut x);
            b.read_rect(face, all, &mut y);
            x == y
        })
    }

    #[test]
    fn a_result_gives_the_highest_texel_that_differs_from_the_ground() {
        for sync in [true, false] {
            let mut mountaineer = Mountaineer::new(sync);
            mountaineer.begin(ground());
            assert_eq!(mountaineer.peak(), None);
            let rings = band(&stroke(0.0, 6.0), RADIUS);
            mountaineer.request(Some(area(&rings).into()), Step::Last);
            let map = after(&wait(&mut mountaineer));
            let (start, mut highest) = (ground(), None);
            for face in 0..FACES {
                for y in 0..N as i64 {
                    for x in 0..N as i64 {
                        let level = map.get(face, x, y);
                        if level != start.get(face, x, y) {
                            highest = highest.max(Some(level));
                        }
                    }
                }
            }
            assert!(highest.is_some(), "sync {sync}");
            assert_eq!(mountaineer.peak(), highest, "sync {sync}");
            mountaineer.cancel();
            assert_eq!(mountaineer.peak(), None, "sync {sync}");
        }
    }

    #[test]
    fn the_builds_of_a_stroke_give_the_texels_of_one_build_of_its_last_area() {
        let anchor = lonlat_to_dir(0.0, 0.0);
        let early = band(&stroke(0.0, 3.0), RADIUS);
        let rings = band(&stroke(0.0, 6.0), RADIUS);
        let mut direct = ground();
        let mountains = Mountains::new(area(&rings), &ground());
        let changes = mountains.changes(None);
        direct.mountain_changes_over(&mountains, &changes, &ground());
        for sync in [true, false] {
            let mut mountaineer = Mountaineer::new(sync);
            mountaineer.begin(ground());
            mountaineer.request(Some(area(&early).into()), Step::Part);
            mountaineer.request(Some(area(&rings).into()), Step::Last);
            assert!(sync || !mountaineer.idle());
            let results = wait(&mut mountaineer);
            assert!(!results.is_empty());
            assert!(same(&after(&results), &direct), "sync {sync}");
        }
        // A later stroke grows from the last area of the stroke before it.
        let more = combine(
            &rings,
            (&band(&stroke(5.0, 9.0), RADIUS), RADIUS),
            false,
            anchor,
        );
        let grown = Mountains::grow(area(&more), &ground(), Some(&mountains));
        let changes = grown.changes(Some(&mountains));
        direct.mountain_changes_over(&grown, &changes, &ground());
        let mut mountaineer = Mountaineer::new(true);
        mountaineer.begin(ground());
        let mut results = Vec::new();
        for (rings, step) in [
            (&rings, Step::Last),
            (&early, Step::Part),
            (&more, Step::Last),
        ] {
            mountaineer.request(Some(area(rings).into()), step);
            results.extend(wait(&mut mountaineer));
        }
        assert!(same(&after(&results), &direct));
    }

    #[test]
    fn a_fresh_build_gives_the_texels_of_one_build_with_the_new_settings() {
        let anchor = lonlat_to_dir(0.0, 0.0);
        let first = band(&stroke(0.0, 6.0), RADIUS);
        let more = combine(
            &first,
            (&band(&stroke(5.0, 9.0), RADIUS), RADIUS),
            false,
            anchor,
        );
        let higher = |rings: &[Vec<PathVertex>]| MountainArea {
            height_m: 5000.0,
            plateau: 0.5,
            ..area(rings)
        };
        let mut direct = ground();
        let mountains = Mountains::new(higher(&more), &ground());
        direct.mountain_changes_over(&mountains, &mountains.changes(None), &ground());
        for sync in [true, false] {
            let mut mountaineer = Mountaineer::new(sync);
            mountaineer.begin(ground());
            let mut results = Vec::new();
            for rings in [&first, &more] {
                mountaineer.request(Some(area(rings).into()), Step::Last);
                results.extend(wait(&mut mountaineer));
            }
            mountaineer.request(Some(higher(&more).into()), Step::Fresh);
            results.extend(wait(&mut mountaineer));
            assert!(same(&after(&results), &direct), "sync {sync}");
        }
    }

    #[test]
    fn a_draft_with_particles_gives_way_to_the_last_build_and_undo_takes_it_back() {
        let rings = band(&stroke(0.0, 6.0), RADIUS);
        let wet = |draft| MountainArea {
            water: Some(vale_terrain::MountainWater {
                settings: Default::default(),
                draft,
            }),
            ..area(&rings)
        };
        let mut direct = ground();
        let mountains = Mountains::new(wet(false), &ground());
        direct.mountain_changes_over(&mountains, &mountains.changes(None), &ground());
        let mut mountaineer = Mountaineer::new(true);
        mountaineer.begin(ground());
        let mut map = ground();
        mountaineer.request(Some(wet(true).into()), Step::Part);
        store(&mut mountaineer, &mut map);
        mountaineer.request(Some(wet(false).into()), Step::Last);
        store(&mut mountaineer, &mut map);
        assert!(same(&map, &direct));
        mountaineer.request(Some(wet(false).into()), Step::Undo);
        store(&mut mountaineer, &mut map);
        assert!(same(&map, &ground()));
    }

    /// Stores the texels of each result of the worker in `map`.
    fn store(mountaineer: &mut Mountaineer, map: &mut Heightmap) {
        for (face, rect, data) in wait(mountaineer).iter().flatten() {
            map.store_rect(*face, *rect, data);
        }
    }

    #[test]
    fn undo_and_redo_give_the_texels_of_the_strokes_before() {
        let anchor = lonlat_to_dir(0.0, 0.0);
        let mut rings = band(&stroke(0.0, 4.0), RADIUS);
        let mut areas = vec![rings.clone()];
        for (from, to) in [(3.0, 7.0), (6.0, 10.0)] {
            rings = combine(
                &rings,
                (&band(&stroke(from, to), RADIUS), RADIUS),
                false,
                anchor,
            );
            areas.push(rings.clone());
        }
        let settings = area(&[]);
        // A cap of 1 builds the strokes before the last one again.
        for (sync, cap) in [(true, KEPT_STROKES), (true, 1), (false, 1)] {
            let mut mountaineer = Mountaineer::with_cap(sync, cap);
            mountaineer.begin(ground());
            let mut map = ground();
            let mut states = vec![ground()];
            for rings in &areas {
                mountaineer.request(Some(area(rings).into()), Step::Part);
                mountaineer.request(Some(area(rings).into()), Step::Last);
                store(&mut mountaineer, &mut map);
                states.push(map.snapshot());
            }
            for k in (0..3).rev() {
                mountaineer.request(Some(settings.clone().into()), Step::Undo);
                store(&mut mountaineer, &mut map);
                assert!(same(&map, &states[k]), "undo to {k}, cap {cap}");
            }
            for (k, state) in states.iter().enumerate().skip(1) {
                mountaineer.request(Some(settings.clone().into()), Step::Redo);
                store(&mut mountaineer, &mut map);
                assert!(same(&map, state), "redo to {k}, cap {cap}");
            }
            // A new stroke after an undo drops the redo.
            mountaineer.request(Some(settings.clone().into()), Step::Undo);
            store(&mut mountaineer, &mut map);
            mountaineer.request(Some(area(&areas[2]).into()), Step::Last);
            store(&mut mountaineer, &mut map);
            assert!(same(&map, &states[3]));
            mountaineer.request(Some(settings.clone().into()), Step::Redo);
            store(&mut mountaineer, &mut map);
            assert!(same(&map, &states[3]));
        }
    }

    #[test]
    fn an_undo_after_a_change_of_the_settings_builds_the_stroke_before_with_them() {
        let anchor = lonlat_to_dir(0.0, 0.0);
        let first = band(&stroke(0.0, 4.0), RADIUS);
        let more = combine(
            &first,
            (&band(&stroke(3.0, 7.0), RADIUS), RADIUS),
            false,
            anchor,
        );
        let higher = |rings: &[Vec<PathVertex>]| MountainArea {
            height_m: 5000.0,
            ..area(rings)
        };
        let mut direct = ground();
        let mountains = Mountains::new(higher(&first), &ground());
        direct.mountain_changes_over(&mountains, &mountains.changes(None), &ground());
        let mut mountaineer = Mountaineer::new(true);
        mountaineer.begin(ground());
        let mut map = ground();
        for rings in [&first, &more] {
            mountaineer.request(Some(area(rings).into()), Step::Last);
            store(&mut mountaineer, &mut map);
        }
        mountaineer.request(Some(higher(&more).into()), Step::Fresh);
        store(&mut mountaineer, &mut map);
        mountaineer.request(Some(higher(&[]).into()), Step::Undo);
        store(&mut mountaineer, &mut map);
        assert!(same(&map, &direct));
    }

    #[test]
    fn a_sync_worker_and_a_thread_give_equal_steps() {
        let first = band(&stroke(0.0, 6.0), RADIUS);
        let anchor = lonlat_to_dir(0.0, 0.0);
        let more = combine(
            &first,
            (&band(&stroke(5.0, 9.0), RADIUS), RADIUS),
            false,
            anchor,
        );
        let mut maps = Vec::new();
        for sync in [true, false] {
            let mut mountaineer = Mountaineer::new(sync);
            mountaineer.begin(ground());
            let mut results = Vec::new();
            for rings in [&first, &more] {
                mountaineer.request(Some(area(rings).into()), Step::Last);
                results.extend(wait(&mut mountaineer));
            }
            // An empty area puts back the ground.
            let laid = after(&results);
            mountaineer.request(None, Step::Last);
            results.extend(wait(&mut mountaineer));
            assert!(same(&after(&results), &ground()));
            maps.push(laid);
        }
        assert!(same(&maps[0], &maps[1]));
        assert!(!same(&maps[0], &ground()));
    }

    /// The texels of mountains from two strokes are those of a known run,
    /// bit for bit.
    #[test]
    fn the_texels_of_mountains_are_unchanged() {
        let first = band(&stroke(0.0, 6.0), RADIUS);
        let anchor = lonlat_to_dir(0.0, 0.0);
        let more = combine(
            &first,
            (&band(&stroke(5.0, 9.0), RADIUS), RADIUS),
            false,
            anchor,
        );
        let mut mountaineer = Mountaineer::new(true);
        mountaineer.begin(ground());
        let mut results = Vec::new();
        for rings in [&first, &more] {
            mountaineer.request(Some(area(rings).into()), Step::Last);
            results.extend(wait(&mut mountaineer));
        }
        let map = after(&results);
        let all = TexelRect {
            x0: 0,
            y0: 0,
            x1: N,
            y1: N,
        };
        let faces: ChainTexels = (0..FACES)
            .map(|face| {
                let mut data = Vec::new();
                map.read_rect(face, all, &mut data);
                (face, all, data)
            })
            .collect();
        assert_eq!(
            crate::globe::islands::texel_hash(&faces),
            0xbe22_b8a8_a243_6522
        );
    }

    #[test]
    fn the_result_of_a_canceled_area_does_not_arrive() {
        let rings = band(&stroke(0.0, 6.0), RADIUS);
        for sync in [true, false] {
            let mut mountaineer = Mountaineer::new(sync);
            mountaineer.begin(ground());
            mountaineer.request(Some(area(&rings).into()), Step::Last);
            mountaineer.cancel();
            assert!(mountaineer.idle() && !mountaineer.begun());
            std::thread::sleep(Duration::from_millis(50));
            assert!(mountaineer.poll().is_none());
            // A request with no area does nothing.
            mountaineer.request(Some(area(&rings).into()), Step::Last);
            assert!(mountaineer.idle());
        }
    }
}
