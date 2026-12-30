//! The Island brush of the globe. The pen paints the rough shape of an
//! island, and the worker of `area` lays the island of the newest area with
//! no erosion while the pen paints. The island erodes when it is applied.

use std::sync::{Arc, OnceLock};

use vale_terrain::{
    Compress, CompressArea, FACES, Heightmap, Island, IslandArea, Land, LandArea, MountainArea,
    Mountains, RockMap, RunWater, TexelRect, Tilt, TiltArea,
};

use super::area::{AreaBrush, AreaWorker, Stop};
use super::islands::{joined, texels_of};

impl AreaBrush for Island {
    type Area = IslandArea;

    fn grow(
        area: IslandArea,
        ground: &Heightmap,
        _base: Option<&Island>,
        stop: Stop,
    ) -> Option<Island> {
        Island::new_until(area, ground, stop)
    }

    fn same_settings(a: &IslandArea, b: &IslandArea) -> bool {
        let values = |i: &IslandArea| [i.height_m, i.follow, i.world_km];
        values(a) == values(b) && (a.seed, a.limits) == (b.seed, b.limits)
    }

    fn with_rings(settings: &IslandArea, rings: &IslandArea) -> IslandArea {
        IslandArea {
            rings: rings.rings.clone(),
            anchor: rings.anchor,
            ..settings.clone()
        }
    }

    /// Lays the island, and puts back the ground where only the old island
    /// was.
    fn lay(
        &self,
        work: &mut Heightmap,
        old: Option<&Island>,
        _fresh: bool,
        ground: &Heightmap,
        stop: Stop,
    ) -> Option<[Option<TexelRect>; FACES]> {
        work.island_until(self, old, Some(ground), stop)
    }
}

impl AreaBrush for Compress {
    type Area = CompressArea;

    fn grow(
        area: CompressArea,
        ground: &Heightmap,
        _base: Option<&Compress>,
        stop: Stop,
    ) -> Option<Compress> {
        let compress = Compress::new(area, ground);
        (!stop()).then_some(compress)
    }

    fn same_settings(a: &CompressArea, b: &CompressArea) -> bool {
        let values = |c: &CompressArea| [c.target_m, c.curve, c.feather_km, c.world_km];
        values(a) == values(b) && a.limits == b.limits
    }

    fn with_rings(settings: &CompressArea, rings: &CompressArea) -> CompressArea {
        CompressArea {
            rings: rings.rings.clone(),
            anchor: rings.anchor,
            ..settings.clone()
        }
    }

    /// Puts back the ground under the old area, and lowers the ground.
    fn lay(
        &self,
        work: &mut Heightmap,
        old: Option<&Compress>,
        _fresh: bool,
        ground: &Heightmap,
        stop: Stop,
    ) -> Option<[Option<TexelRect>; FACES]> {
        let mut rects = [None; FACES];
        if let Some(old) = old {
            rects = old.rects(work);
            for (face, rect, data) in texels_of(ground, rects) {
                work.store_rect(face, rect, &data);
            }
        }
        Some(joined(
            rects,
            work.compress_until(self, Some(ground), stop)?,
        ))
    }
}

impl AreaBrush for Land {
    type Area = LandArea;

    fn grow(area: LandArea, ground: &Heightmap, _base: Option<&Land>, stop: Stop) -> Option<Land> {
        Land::new_until(area, ground, stop)
    }

    fn same_settings(a: &LandArea, b: &LandArea) -> bool {
        let settings = |l: &LandArea| LandArea {
            rings: Vec::new(),
            ..l.clone()
        };
        settings(a) == settings(b)
    }

    fn with_rings(settings: &LandArea, rings: &LandArea) -> LandArea {
        LandArea {
            rings: rings.rings.clone(),
            ..settings.clone()
        }
    }

    /// Puts back the ground under the old area, and lays the new shore.
    fn lay(
        &self,
        work: &mut Heightmap,
        old: Option<&Land>,
        _fresh: bool,
        ground: &Heightmap,
        stop: Stop,
    ) -> Option<[Option<TexelRect>; FACES]> {
        if stop() {
            return None;
        }
        let mut rects = [None; FACES];
        if let Some(old) = old {
            rects = old.rects(work);
            for (face, rect, data) in texels_of(ground, rects) {
                work.store_rect(face, rect, &data);
            }
        }
        Some(joined(rects, work.land_until(self, Some(ground), stop)?))
    }
}

/// The area of the Tilt mode, and the GPU that runs its particles.
#[derive(Clone)]
pub struct TiltWork {
    pub area: TiltArea,
    /// `None`: the CPU runs the particles. The ground is equal with both.
    pub water: Option<Arc<dyn RunWater>>,
}

impl AreaBrush for Tilt {
    type Area = TiltWork;

    fn grow(work: TiltWork, ground: &Heightmap, _base: Option<&Tilt>, stop: Stop) -> Option<Tilt> {
        Tilt::new_until(work.area, ground, work.water, stop)
    }

    fn same_settings(a: &TiltWork, b: &TiltWork) -> bool {
        let (a, b) = (&a.area, &b.area);
        let values = |t: &TiltArea| [t.angle, t.direction, t.height_m, t.erosion, t.world_km];
        values(a) == values(b) && (a.seed, a.limits, a.particles) == (b.seed, b.limits, b.particles)
    }

    fn with_rings(settings: &TiltWork, rings: &TiltWork) -> TiltWork {
        let mut work = settings.clone();
        work.area.rings = rings.area.rings.clone();
        work.area.anchor = rings.area.anchor;
        work
    }

    /// Puts back the ground under the old area, and lays the new ground.
    fn lay(
        &self,
        work: &mut Heightmap,
        old: Option<&Tilt>,
        _fresh: bool,
        ground: &Heightmap,
        stop: Stop,
    ) -> Option<[Option<TexelRect>; FACES]> {
        if stop() {
            return None;
        }
        let mut rects = [None; FACES];
        if let Some(old) = old {
            rects = old.rects();
            for (face, rect, data) in texels_of(ground, rects) {
                work.store_rect(face, rect, &data);
            }
        }
        Some(joined(rects, work.tilt(self)))
    }
}

/// Mountains, and the rock after them.
pub struct Range {
    mountains: Mountains,
    /// The lay sets it. `None`: the ground has no rock layers.
    rock: OnceLock<Option<RockMap>>,
}

impl Range {
    pub fn rock(&self) -> Option<&RockMap> {
        self.rock.get()?.as_ref()
    }
}

/// The relief of a painted area: the mountains of the Mountains mode, the
/// island of the Island mode, the lowered ground of the Compress mode, the
/// tilted layers of the Tilt mode, or the new shore of the Land mode.
pub enum Relief {
    Mountains(Box<Range>),
    Island(Box<Island>),
    Compress(Box<Compress>),
    Tilt(Box<Tilt>),
    Land(Box<Land>),
}

/// The area of a `Relief`, with the settings of its mode.
#[derive(Clone)]
pub enum ReliefArea {
    Mountains(MountainArea),
    Island(IslandArea),
    Compress(CompressArea),
    Tilt(TiltWork),
    Land(LandArea),
}

impl AreaBrush for Relief {
    type Area = ReliefArea;

    fn grow(
        area: ReliefArea,
        ground: &Heightmap,
        base: Option<&Relief>,
        stop: Stop,
    ) -> Option<Relief> {
        Some(match area {
            ReliefArea::Mountains(area) => {
                let base = match base {
                    Some(Relief::Mountains(m)) => Some(&m.mountains),
                    _ => None,
                };
                Relief::Mountains(Box::new(Range {
                    mountains: Mountains::grow_until(area, ground, base, stop)?,
                    rock: OnceLock::new(),
                }))
            }
            ReliefArea::Island(area) => Relief::Island(Box::new(<Island as AreaBrush>::grow(
                area, ground, None, stop,
            )?)),
            ReliefArea::Compress(area) => Relief::Compress(Box::new(
                <Compress as AreaBrush>::grow(area, ground, None, stop)?,
            )),
            ReliefArea::Land(area) => Relief::Land(Box::new(<Land as AreaBrush>::grow(
                area, ground, None, stop,
            )?)),
            ReliefArea::Tilt(area) => Relief::Tilt(Box::new(<Tilt as AreaBrush>::grow(
                area, ground, None, stop,
            )?)),
        })
    }

    fn same_settings(a: &ReliefArea, b: &ReliefArea) -> bool {
        match (a, b) {
            (ReliefArea::Mountains(a), ReliefArea::Mountains(b)) => {
                <Mountains as AreaBrush>::same_settings(a, b)
            }
            (ReliefArea::Island(a), ReliefArea::Island(b)) => {
                <Island as AreaBrush>::same_settings(a, b)
            }
            (ReliefArea::Compress(a), ReliefArea::Compress(b)) => {
                <Compress as AreaBrush>::same_settings(a, b)
            }
            (ReliefArea::Land(a), ReliefArea::Land(b)) => <Land as AreaBrush>::same_settings(a, b),
            (ReliefArea::Tilt(a), ReliefArea::Tilt(b)) => <Tilt as AreaBrush>::same_settings(a, b),
            _ => false,
        }
    }

    fn with_rings(settings: &ReliefArea, rings: &ReliefArea) -> ReliefArea {
        match (settings, rings) {
            (ReliefArea::Mountains(s), ReliefArea::Mountains(r)) => {
                ReliefArea::Mountains(<Mountains as AreaBrush>::with_rings(s, r))
            }
            (ReliefArea::Island(s), ReliefArea::Island(r)) => {
                ReliefArea::Island(<Island as AreaBrush>::with_rings(s, r))
            }
            (ReliefArea::Compress(s), ReliefArea::Compress(r)) => {
                ReliefArea::Compress(<Compress as AreaBrush>::with_rings(s, r))
            }
            (ReliefArea::Land(s), ReliefArea::Land(r)) => {
                ReliefArea::Land(<Land as AreaBrush>::with_rings(s, r))
            }
            (ReliefArea::Tilt(s), ReliefArea::Tilt(r)) => {
                ReliefArea::Tilt(<Tilt as AreaBrush>::with_rings(s, r))
            }
            _ => rings.clone(),
        }
    }

    fn lay(
        &self,
        work: &mut Heightmap,
        old: Option<&Relief>,
        fresh: bool,
        ground: &Heightmap,
        stop: Stop,
    ) -> Option<[Option<TexelRect>; FACES]> {
        match self {
            Relief::Mountains(m) => {
                let old = match old {
                    Some(Relief::Mountains(o)) => Some(&o.mountains),
                    _ => None,
                };
                let rects = m.mountains.lay(work, old, fresh, ground, stop)?;
                if stop() {
                    return None;
                }
                m.rock.get_or_init(|| m.mountains.rock(ground, work));
                Some(rects)
            }
            Relief::Island(i) => {
                let old = match old {
                    Some(Relief::Island(o)) => Some(&**o),
                    _ => None,
                };
                i.lay(work, old, fresh, ground, stop)
            }
            Relief::Compress(c) => {
                let old = match old {
                    Some(Relief::Compress(o)) => Some(&**o),
                    _ => None,
                };
                c.lay(work, old, fresh, ground, stop)
            }
            Relief::Land(l) => {
                let old = match old {
                    Some(Relief::Land(o)) => Some(&**o),
                    _ => None,
                };
                l.lay(work, old, fresh, ground, stop)
            }
            Relief::Tilt(t) => {
                let old = match old {
                    Some(Relief::Tilt(o)) => Some(&**o),
                    _ => None,
                };
                t.lay(work, old, fresh, ground, stop)
            }
        }
    }
}

/// The worker of the painted areas of the globe.
pub type Painter = AreaWorker<Relief>;

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use vale_terrain::{Elevation, ISLAND_FOLLOW, ISLANDS_HEIGHT_M, Limits, Rain};

    use super::*;
    use crate::globe::area::{Rings, Step, band, combine, ring_dirs};
    use crate::globe::islands::{ChainErosion, ChainTexels, Islander};
    use crate::globe::math::{V3, lonlat_to_dir};
    use vale_terrain::ChannelShape;

    const N: usize = 128;
    const KM: f64 = 6371.0;
    const RADIUS: f64 = 150.0 / KM;

    fn ground() -> Heightmap {
        Heightmap::new(N, Elevation::default().level(-3000.0))
    }

    fn stroke(from: f64, to: f64) -> Vec<(V3, f64)> {
        let steps = ((to - from).abs() * 4.0).ceil() as usize;
        (0..=steps)
            .map(|k| {
                let lon = from + (to - from) * k as f64 / steps as f64;
                (lonlat_to_dir(lon, 0.0), 1.0)
            })
            .collect()
    }

    fn area(rings: &Rings) -> IslandArea {
        IslandArea {
            rings: ring_dirs(rings),
            anchor: lonlat_to_dir(0.0, 0.0),
            height_m: ISLANDS_HEIGHT_M,
            world_km: KM,
            seed: 7,
            limits: Limits::default(),
            follow: ISLAND_FOLLOW,
        }
    }

    /// The areas of three strokes, each over the one before.
    fn areas() -> Vec<Rings> {
        let anchor = lonlat_to_dir(0.0, 0.0);
        let mut rings = band(&stroke(0.0, 4.0), RADIUS);
        let mut out = vec![rings.clone()];
        for (from, to) in [(3.0, 7.0), (6.0, 10.0)] {
            let more = band(&stroke(from, to), RADIUS);
            rings = combine(&rings, (&more, RADIUS), false, anchor);
            out.push(rings.clone());
        }
        out
    }

    fn wait(worker: &mut AreaWorker<Island>) -> Vec<ChainTexels> {
        let mut out = Vec::new();
        for _ in 0..4000 {
            while let Some(texels) = worker.poll() {
                out.push(texels);
            }
            if worker.idle() {
                return out;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the island did not arrive");
    }

    fn store(worker: &mut AreaWorker<Island>, map: &mut Heightmap) {
        for (face, rect, data) in wait(worker).iter().flatten() {
            map.store_rect(*face, *rect, data);
        }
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

    /// The ground with the island of `rings` laid on it at once.
    fn direct(area: IslandArea) -> Heightmap {
        let mut map = ground();
        map.island(&Island::new(area, &ground()), None);
        map
    }

    #[test]
    fn the_strokes_of_an_area_give_one_island_of_the_last_area() {
        let areas = areas();
        let want = direct(area(&areas[2]));
        assert!(!same(&want, &ground()));
        let mut maps = Vec::new();
        for sync in [true, false] {
            let mut worker = AreaWorker::<Island>::new(sync);
            worker.begin(ground());
            let mut map = ground();
            for rings in &areas {
                worker.request(Some(area(rings)), Step::Part);
                worker.request(Some(area(rings)), Step::Last);
                store(&mut worker, &mut map);
            }
            assert!(same(&map, &want), "sync {sync}");
            // An empty area puts back the ground.
            worker.request(None, Step::Last);
            let mut empty = map.snapshot();
            store(&mut worker, &mut empty);
            assert!(same(&empty, &ground()), "sync {sync}");
            maps.push(map);
        }
        assert!(same(&maps[0], &maps[1]));
    }

    #[test]
    fn undo_and_redo_give_the_islands_of_the_strokes_before() {
        let areas = areas();
        let settings = area(&Vec::new());
        for sync in [true, false] {
            let mut worker = AreaWorker::<Island>::with_cap(sync, 1);
            worker.begin(ground());
            let mut map = ground();
            let mut states = vec![ground()];
            for rings in &areas {
                worker.request(Some(area(rings)), Step::Last);
                store(&mut worker, &mut map);
                states.push(map.snapshot());
            }
            for k in (0..3).rev() {
                worker.request(Some(settings.clone()), Step::Undo);
                store(&mut worker, &mut map);
                assert!(same(&map, &states[k]), "undo to {k}, sync {sync}");
            }
            for (k, state) in states.iter().enumerate().skip(1) {
                worker.request(Some(settings.clone()), Step::Redo);
                store(&mut worker, &mut map);
                assert!(same(&map, state), "redo to {k}, sync {sync}");
            }
        }
    }

    #[test]
    fn new_settings_lay_the_whole_area_again() {
        let areas = areas();
        let higher = |rings: &Rings| IslandArea {
            height_m: 4000.0,
            follow: 0.9,
            ..area(rings)
        };
        let want = direct(higher(&areas[2]));
        let mut worker = AreaWorker::<Island>::new(true);
        worker.begin(ground());
        let mut map = ground();
        for rings in &areas {
            worker.request(Some(area(rings)), Step::Last);
            store(&mut worker, &mut map);
        }
        worker.request(Some(higher(&areas[2])), Step::Fresh);
        store(&mut worker, &mut map);
        assert!(same(&map, &want));
    }

    #[test]
    fn the_island_of_a_canceled_area_does_not_arrive() {
        let rings = band(&stroke(0.0, 6.0), RADIUS);
        for sync in [true, false] {
            let mut worker = AreaWorker::<Island>::new(sync);
            worker.begin(ground());
            worker.request(Some(area(&rings)), Step::Last);
            worker.cancel();
            assert!(worker.idle() && !worker.begun());
            std::thread::sleep(Duration::from_millis(50));
            assert!(worker.poll().is_none());
        }
    }

    fn erosion() -> ChainErosion {
        ChainErosion {
            amount: 0.5,
            rain: Rain::default(),
            channel: ChannelShape::new(1.0, 5.0, KM),
            branching: (7, 0.5),
        }
    }

    /// The last texels of the request of an island.
    fn eroded(islander: &mut Islander) -> ChainTexels {
        for _ in 0..4000 {
            match islander.poll() {
                Some((true, texels)) => return texels,
                Some((false, _)) => panic!("an island has no laid texels"),
                None => {}
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the erosion did not arrive");
    }

    /// The texels of an eroded island at a size of few texels are those of
    /// a known run, bit for bit.
    #[test]
    fn the_texels_of_an_island_are_unchanged() {
        let rings = areas().pop().unwrap_or_default();
        let eroded = crate::globe::islands::island_erosion(ground(), area(&rings), erosion());
        assert_eq!(
            crate::globe::islands::texel_hash(&eroded),
            0xb2d8_d4ad_bcf9_ce55
        );
    }

    #[test]
    fn a_lent_island_erodes_as_a_new_one_does() {
        let rings = areas().pop().unwrap_or_default();
        let mut islander = Islander::new(true);
        islander.request_island(ground(), area(&rings), erosion());
        let want = eroded(&mut islander);
        for sync in [true, false] {
            let mut painter = Painter::new(sync);
            assert!(painter.lend().is_none());
            painter.begin(ground());
            painter.request(Some(ReliefArea::Island(area(&rings))), Step::Last);
            for _ in 0..4000 {
                if painter.idle() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            while painter.poll().is_some() {}
            let lent = painter.lend().expect("the worker lends its last build");
            assert!(matches!(&*lent.relief, Relief::Island(i) if *i.area() == area(&rings)));
            islander.request_laid_island(lent, erosion());
            assert!(eroded(&mut islander) == want);
        }
    }

    #[test]
    fn the_worker_erodes_an_island_as_a_sync_request_does() {
        let rings = areas().pop().unwrap_or_default();
        let mut results = Vec::new();
        for sync in [true, false] {
            let mut islander = Islander::new(sync);
            islander.request_island(ground(), area(&rings), erosion());
            assert!(islander.pending());
            results.push(eroded(&mut islander));
            assert!(!islander.pending());
            // A canceled request does not arrive.
            islander.request_island(ground(), area(&rings), erosion());
            islander.cancel();
            std::thread::sleep(Duration::from_millis(50));
            assert!(islander.poll().is_none() && !islander.pending());
        }
        assert!(!results[0].is_empty());
        assert!(results[0] == results[1]);
    }
}
