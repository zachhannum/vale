use super::*;
use crate::cube::Elevation;
use crate::erode::{ErodeBrush, Erosion};
use crate::flow::{Window, WindowHeights};
use crate::heightmap::TexelRect;
use crate::line::LINE_SPACING;
use crate::math::lonlat_to_dir;
use crate::range::RangeSpec;
use crate::{Mode, RockRule, talus_levels};

const N: usize = 1024;
const RADIUS: f64 = 0.09;
const PLAIN_M: f64 = 300.0;
/// The type of plain rock.
const PLAIN: u8 = 0;

/// A plain at 300 m with rock layers on, and with no rock cells.
fn plain() -> Heightmap {
    let mut map = Heightmap::new(N, Elevation::default().level(PLAIN_M));
    map.set_rock_detail(Some(1));
    map
}

/// The same plain, with layers at the west of the middle.
fn layered() -> Heightmap {
    let mut map = plain();
    let rect = TexelRect {
        x0: 380,
        y0: 380,
        x1: 512,
        y1: 644,
    };
    for (seed, m) in [(1, 900.0), (2, 1700.0)] {
        map.begin_stroke_with(RockRule::New, seed, 0.01);
        let level = map.elevation().level(m);
        map.store_rect(
            0,
            rect,
            &vec![level; (rect.x1 - rect.x0) * (rect.y1 - rect.y0)],
        );
        map.end_stroke();
    }
    map
}

fn stamps(map: &Heightmap) -> Vec<Stamp> {
    let stamp = |k: i32| Stamp {
        center: lonlat_to_dir(0.6 * f64::from(k), 0.0),
        radius: RADIUS,
        hardness: 0.3,
        flow: 1.0,
        mode: Mode::Uplift,
        level: 0,
        strength: 200.0 / map.elevation().meters_per_level(),
        lower: 0.0,
        talus: talus_levels(0.5, N, 6.371e6, map.elevation()),
        scale: 0.7 * RADIUS,
        seed: 4,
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
    (-5..=5).map(stamp).collect()
}

fn choice(lay: bool) -> StrataRock {
    match lay {
        true => StrataRock::Automatic,
        false => StrataRock::Keep,
    }
}

fn dome(map: &Heightmap, rock: StrataRock) -> Strata {
    let shape = StrataShape::Dome(1500.0);
    Strata::new(map.snapshot(), shape, RADIUS, 4, rock).unwrap()
}

/// The ground and the rock after an uplift with no erosion.
fn uplift(map: &Heightmap, lay: bool) -> Heightmap {
    uplift_with(map, choice(lay))
}

fn uplift_with(map: &Heightmap, rock: StrataRock) -> Heightmap {
    let mut strata = dome(map, rock);
    let mut after = map.snapshot();
    after.begin_stroke_with(Mode::Uplift.rock_rule(), 0, 0.0);
    for stamps in stamps(map).chunks(3) {
        strata.uplift(stamps);
        stamps.iter().for_each(|stamp| {
            after.stamp(stamp);
        });
    }
    let rock = strata.finish(&after);
    after.set_rock(Some(rock));
    after.end_stroke();
    after
}

fn line(map: &Heightmap) -> RangeLine {
    let spec = RangeSpec {
        radius: RADIUS,
        height: 1500.0 / map.elevation().meters_per_level(),
        spacing: 0.03,
        uniformity: 0.0,
        seed: 4,
        limits: Default::default(),
    };
    let mut line = RangeLine::new(spec, N);
    let step = (LINE_SPACING * RADIUS).to_degrees();
    for k in -20..=20 {
        line.push(lonlat_to_dir(f64::from(k) * step, 0.0), 1.0);
    }
    line
}

/// The ground and the rock after a range with no erosion, in some parts.
fn range(map: &Heightmap, lay: bool, parts: u32) -> Heightmap {
    range_with(map, choice(lay), parts)
}

fn range_with(map: &Heightmap, rock: StrataRock, parts: u32) -> Heightmap {
    let line = line(map);
    let shape = StrataShape::Belt;
    let mut strata = Strata::new(map.snapshot(), shape, RADIUS, 4, rock).unwrap();
    let mut after = map.snapshot();
    after.begin_stroke_with(Mode::Range.rock_rule(), 0, 0.0);
    after.range(&line.plan_between(0.0..line.length()));
    let at = |k: u32| line.length() * f64::from(k) / f64::from(parts);
    for k in 0..parts {
        strata.range(&line, at(k)..at(k + 1));
    }
    let rock = strata.finish(&after);
    after.set_rock(Some(rock));
    after.end_stroke();
    after
}

fn pieces(map: &Heightmap, x: usize, y: usize) -> Vec<(u8, u16)> {
    map.rock().unwrap().pieces_at(map.texel_dir(0, x, y))
}

fn ground(map: &Heightmap, x: usize, y: usize) -> f64 {
    let level = map.get(0, x as i64, y as i64);
    map.elevation().meters(level)
}

/// The texels around the strokes.
fn places() -> impl Iterator<Item = (usize, usize)> {
    (350..680)
        .step_by(3)
        .flat_map(|y| (350..680).step_by(3).map(move |x| (x, y)))
}

/// Both brushes on a map.
fn both(map: &Heightmap, lay: bool) -> [Heightmap; 2] {
    [uplift(map, lay), range(map, lay, 4)]
}

#[test]
fn a_layer_with_no_rock_layers_has_no_strata() {
    let map = Heightmap::new(N, 9000);
    assert!(Strata::new(map, StrataShape::Belt, RADIUS, 1, StrataRock::Automatic).is_none());
}

#[test]
fn a_stroke_on_plain_rock_lays_layers_as_thick_as_the_ground() {
    let map = plain();
    for after in both(&map, true) {
        let mut kinds = BTreeSet::new();
        for (x, y) in places() {
            let pieces = pieces(&after, x, y);
            if pieces.is_empty() {
                continue;
            }
            let sum: u32 = pieces.iter().map(|p| u32::from(p.1)).sum();
            assert_eq!(sum, ground(&after, x, y) as u32, "{x} {y}");
            kinds.extend(pieces.iter().map(|p| p.0));
        }
        assert!(kinds.len() > 3, "{kinds:?}");
    }
}

#[test]
fn keep_adds_no_rock_cells_on_plain_rock() {
    let map = plain();
    for after in both(&map, false) {
        assert!(after.rock().unwrap().is_empty());
    }
    let mut strata = dome(&map, choice(false));
    strata.uplift(&stamps(&map));
    assert!(!strata.lays() && strata.rock().is_empty());
}

#[test]
fn keep_raises_the_old_layers_by_the_uplift() {
    let map = layered();
    for after in both(&map, false) {
        let mut raised = 0;
        for (x, y) in places() {
            let (old, new) = (pieces(&map, x, y), pieces(&after, x, y));
            let up = ground(&after, x, y) - ground(&map, x, y);
            if old.is_empty() || up < 200.0 {
                continue;
            }
            raised += 1;
            // Plain rock comes in below, and the layers do not change.
            assert_eq!(new.last().unwrap().0, PLAIN, "{x} {y}");
            let layers = old.len() - usize::from(old.last().unwrap().0 == PLAIN);
            for (old, new) in old[..layers].iter().zip(&new) {
                assert_eq!(old.0, new.0, "{x} {y}");
                assert!(old.1.abs_diff(new.1) <= 2, "{x} {y}: {old:?}, {new:?}");
            }
        }
        assert!(raised > 100, "{raised}");
    }
}

#[test]
fn the_layers_of_a_stroke_do_not_replace_old_layers() {
    let map = layered();
    for after in both(&map, true) {
        let (mut over, mut beside) = (0, 0);
        for (x, y) in places() {
            let (old, new) = (pieces(&map, x, y), pieces(&after, x, y));
            if ground(&after, x, y) - ground(&map, x, y) < 200.0 {
                continue;
            }
            if old.is_empty() {
                beside += usize::from(!new.is_empty());
            } else {
                over += 1;
                // Thick plain rock takes layers, and no old layer gets thinner. A
                // piece below 80 m joins the layer next to it.
                let mut left = new.iter();
                for layer in old.iter().filter(|p| p.0 != PLAIN) {
                    let same = |p: &&(u8, u16)| p.0 == layer.0 && p.1 + 2 >= layer.1;
                    assert!(left.any(|p| same(&p)), "{x} {y}: {old:?}, {new:?}");
                }
            }
        }
        assert!(over > 100 && beside > 100, "{over} {beside}");
    }
}

#[test]
fn the_parts_of_a_range_do_not_change_its_rock() {
    let map = layered();
    let one = range(&map, true, 1);
    let more = range(&map, true, 5);
    assert!(one.rock() == more.rock());
}

#[test]
fn the_erosion_of_an_uplift_cuts_soft_rock_faster() {
    let map = layered();
    let rock = map.rock().unwrap();
    let cut = |hardness: f64| {
        // The same layers with one hardness.
        let types = rock.types().keys().map(|&kind| (kind, hardness)).collect();
        let mut one = RockMap::with_types(N, 1, types).unwrap();
        for key in rock.tiles() {
            assert!(one.load_tile(key, rock.tile(key)));
        }
        let mut map = map.snapshot();
        map.set_rock(Some(one));
        let mut strata = dome(&map, choice(false));
        let stamps = stamps(&map);
        strata.uplift(&stamps);
        let center = map.texel_dir(0, 450, 512);
        let window = Window::centered(center, N, 1, 256);
        let mut erosion = Erosion::window_alone(&WindowHeights::new(&map, window));
        erosion.set_rock(Some(strata.rock().clone()));
        let brushes = stamps.iter().map(|stamp| ErodeBrush {
            center: stamp.center,
            radius: stamp.radius,
            hardness: stamp.hardness,
            flow: stamp.flow,
        });
        let brushes: Vec<_> = brushes.collect();
        erosion.uplift(&brushes, &stamps[0]);
        let mut after = map.snapshot();
        after.erode(&erosion.steps(&brushes, 20.0, 4));
        let drop = |(x, y)| ground_drop(&map, &after, x, y);
        let old = places().filter(|&(x, y)| !pieces(&map, x, y).is_empty());
        old.map(drop).sum::<f64>()
    };
    let (soft, hard) = (cut(0.05), cut(0.95));
    assert!(soft > 1.5 * hard, "{soft} {hard}");
}

fn ground_drop(before: &Heightmap, after: &Heightmap, x: usize, y: usize) -> f64 {
    ground(before, x, y) - ground(after, x, y)
}

#[test]
fn the_raised_ground_is_that_of_the_brush() {
    let map = layered();
    let levels = |map: &Heightmap| -> Vec<u16> {
        let texels = places().map(|(x, y)| map.get(0, x as i64, y as i64));
        texels.collect()
    };
    let mut strata = dome(&map, choice(true));
    strata.uplift(&stamps(&map));
    assert!(levels(&strata.raised) == levels(&uplift(&map, true)));
    let line = line(&map);
    let mut strata = Strata::new(
        map.snapshot(),
        StrataShape::Belt,
        RADIUS,
        4,
        StrataRock::Automatic,
    )
    .unwrap();
    let middle = 0.4 * line.length();
    strata.range(&line, 0.0..middle);
    strata.range(&line, middle..line.length());
    assert!(levels(&strata.raised) == levels(&range(&map, true, 1)));
}

#[test]
fn equal_strokes_give_equal_rock() {
    let map = layered();
    for (a, b) in both(&map, true).iter().zip(both(&map, true)) {
        assert!(a.rock() == b.rock());
    }
}

#[test]
fn a_stroke_lays_the_chosen_set() {
    let map = plain();
    for ready in &crate::READY_ROCK_SETS {
        let rock = StrataRock::Set(ready.set);
        let own = LayerSet::of(&ready.set).hardnesses();
        for after in [uplift_with(&map, rock), range_with(&map, rock, 4)] {
            let types = after.rock().unwrap().types().clone();
            let first = ready.set.layers()[0].hardness;
            let mut laid = false;
            for (x, y) in places() {
                let pieces = pieces(&after, x, y);
                let hard: Vec<f64> = (pieces.iter())
                    .filter(|p| p.0 != PLAIN)
                    .map(|p| types[&p.0])
                    .collect();
                assert!(
                    hard.iter().all(|h| own.contains(h)),
                    "{} {hard:?}",
                    ready.name
                );
                laid |= hard.contains(&first);
            }
            assert!(laid, "{}", ready.name);
        }
    }
}

#[test]
fn a_stroke_that_keeps_the_rock_needs_no_room_for_types() {
    let shape = StrataShape::Belt;
    let types = (1..=255u8).map(|k| (k, f64::from(k) / 1000.0 + 0.0005));
    let mut rock = RockMap::with_types(N, 1, types.collect()).unwrap();
    let full = rock.clone();
    assert_eq!(StrataRock::Keep.make_room(&mut rock, shape, 1), Ok(()));
    assert!(rock == full);
    // No cell has the old types, so they go away.
    assert_eq!(StrataRock::Automatic.make_room(&mut rock, shape, 1), Ok(()));
    assert!(rock.types().is_empty());
}
