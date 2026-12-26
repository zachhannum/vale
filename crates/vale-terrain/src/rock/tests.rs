use std::f64::consts::{FRAC_PI_2, PI};

use super::*;
use crate::cube::Elevation;
use crate::erode::{ErodeBrush, Erosion};
use crate::flow::{Window, WindowHeights};
use crate::heightmap::{Heightmap, RangeMode};
use crate::math::angle;

const N: usize = 1024;
const MIDDLE: V3 = [1.0, 0.0, 0.0];

/// A map with the default column at one height over a circle.
fn disc(cell: usize, center: V3, radius: f64, top: i16) -> RockMap {
    let mut rock = RockMap::new(N, cell);
    let column = rock.add_column(&RockColumn::default()).unwrap();
    rock.edit(center, radius, |dir, old| {
        if angle(dir, center) > radius {
            return old;
        }
        RockCell {
            column,
            top,
            part: 255,
            crack: 0,
        }
    });
    rock
}

/// A slope that goes down along one axis.
fn slope() -> Heightmap {
    let mut map = Heightmap::with_tile_size(N, 64, 0);
    let elevation = map.elevation();
    for y in 256..768 {
        for x in 256..768 {
            let bumps = ((x * 37 + y * 91) % 17) as f64;
            map.set(0, x, y, elevation.level(500.0 + 2.0 * x as f64 + bumps));
        }
    }
    map
}

fn window(map: &Heightmap) -> WindowHeights {
    WindowHeights::new(map, Window::centered(MIDDLE, N, 1, 256))
}

fn drops(erosion: &mut Erosion) -> u64 {
    let brush = ErodeBrush {
        center: MIDDLE,
        radius: 40.0 * FRAC_PI_2 / N as f64,
        hardness: 0.4,
        flow: 1.0,
    };
    let step = erosion.steps(&[brush], 2.0, 3);
    step.drops().iter().map(|&drop| u64::from(drop)).sum()
}

/// The rock where the ground of the slope is in a hard layer or in the soft
/// layer below it.
fn rock(cell: usize, hard: bool) -> RockMap {
    disc(cell, MIDDLE, 0.3, if hard { 1950 } else { 2400 })
}

#[test]
fn hard_rock_erodes_less_than_soft_rock() {
    let map = slope();
    let sum = |rock| {
        let mut erosion = Erosion::window_alone(&window(&map));
        erosion.set_rock(rock);
        drops(&mut erosion)
    };
    let plain = sum(None);
    for cell in ROCK_CELLS {
        let (hard, soft) = (sum(Some(rock(cell, true))), sum(Some(rock(cell, false))));
        assert!(
            0 < hard && hard < plain && plain < soft,
            "{hard} {plain} {soft}"
        );
    }
}

#[test]
fn plain_rock_erodes_as_ground_with_no_rock() {
    let map = slope();
    let levels = |rock| {
        let mut erosion = Erosion::window_alone(&window(&map));
        erosion.set_rock(rock);
        erosion.set_branching(3, 0.5);
        drops(&mut erosion);
        erosion.levels().to_vec()
    };
    assert!(levels(None) == levels(Some(RockMap::new(N, 2))));
    let far = disc(2, [-1.0, 0.0, 0.0], 0.1, 0);
    assert!(levels(None) == levels(Some(far)));
}

#[test]
fn a_moved_window_keeps_the_rock() {
    let map = slope();
    let sum = |rock| {
        let mut erosion = Erosion::window_alone(&window(&map));
        erosion.set_rock(rock);
        drops(&mut erosion.moved(&window(&map), None))
    };
    assert!(sum(Some(rock(2, true))) < sum(Some(rock(2, false))));
}

#[test]
fn the_steps_of_the_heightmap_hold_the_rock() {
    let mut map = slope();
    let (a, b) = (rock(2, true), rock(2, false));
    map.set_rock(a.clone());
    map.begin_stroke();
    map.set_rock(b.clone());
    assert!(map.snapshot().rock().same(&b));
    map.cancel_stroke();
    assert!(map.rock().same(&a));

    map.begin_stroke();
    assert!(!map.end_stroke(), "a stroke with no change");
    map.begin_stroke();
    map.set_rock(b.clone());
    assert!(map.end_stroke());
    assert!(map.undo_memory_bytes() > 0);
    assert!(map.undo() && map.rock().same(&a));
    assert!(map.redo() && map.rock().same(&b));

    map.fill(9);
    assert!(map.rock().is_empty());
    assert!(map.undo() && map.rock().same(&b));
}

#[test]
fn a_block_of_plain_rock_takes_no_memory() {
    let mut rock = disc(2, MIDDLE, 0.05, 100);
    let count = rock.keys().count();
    assert!((1..=4).contains(&count), "{count}");
    assert_eq!(rock.memory_bytes(), count * 32 * 32 * 5);
    let before = rock.clone();
    rock.edit(MIDDLE, 0.1, |_, _| RockCell::default());
    assert!(rock.is_empty());
    assert_eq!(rock.changed_blocks(&before).len(), count);
    rock.edit(MIDDLE, 0.1, |_, cell| cell);
    assert!(rock.is_empty());
}

#[test]
fn an_edit_with_no_change_shares_each_block() {
    let rock = disc(1, MIDDLE, 0.1, 100);
    let mut other = rock.clone();
    other.edit(MIDDLE, 0.2, |_, cell| cell);
    assert!(other.same(&rock) && other.changed_blocks(&rock).is_empty());
}

#[test]
fn the_tiles_of_a_saved_copy_give_the_same_rock() {
    let corner = normal([1.0, 1.0, 1.0]);
    for cell in ROCK_CELLS {
        // The depth is below the sea.
        let mut rock = disc(cell, corner, 0.1, -4321);
        rock.edit(corner, 0.1, |dir, old| RockCell {
            top: old.top + (1000.0 * dir[0]) as i16,
            crack: (200.0 * dir[1]) as u8,
            ..old
        });
        let mut map = Heightmap::new(N, 0);
        map.load_rock(RockMap::new(N, cell));
        map.load_rock_columns(rock.columns().to_vec());
        for (face, column, row) in rock.tiles() {
            let bytes = rock.tile_bytes(face, column, row);
            assert!(map.load_rock_tile((face, column, row), bytes.as_deref()));
        }
        assert!(map.rock() == &rock && !map.has_changes());
        let side = N / TILE_SIZE;
        for (key, bytes) in [
            ((0, side, 0), None),
            ((FACES, 0, 0), None),
            ((0, 0, 0), Some(&[0; 7][..])),
        ] {
            assert!(!map.load_rock_tile(key, bytes));
        }
        assert!(map.rock() == &rock);
        for key in rock.tiles() {
            assert!(map.load_rock_tile(key, None));
        }
        assert!(map.rock().is_empty() && !map.has_changes());
    }
}

#[test]
fn a_save_gets_the_tiles_whose_rock_changed() {
    let mut map = Heightmap::new(N, 0);
    let rock = disc(2, MIDDLE, 0.05, 100);
    map.begin_stroke();
    map.set_rock(rock.clone());
    assert!(map.has_changes() && map.changed().next().is_none());
    assert_eq!(map.changed_rock(), rock.tiles());
    map.cancel_stroke();
    assert!(!map.has_changes());
    map.set_rock(rock.clone());
    map.clear_changes();
    assert!(!map.has_changes() && map.changed_rock().is_empty());
    map.fill(0);
    assert_eq!(map.changed_rock(), rock.tiles());
}

fn normal(v: V3) -> V3 {
    crate::math::normalize(v)
}

#[test]
fn a_column_has_one_number_and_the_list_has_a_limit() {
    let mut rock = RockMap::new(N, 2);
    let column = |thickness| {
        let layer = |hardness| RockLayer {
            thickness,
            hardness,
        };
        RockColumn::new(vec![layer(0.5), layer(1.0)]).unwrap()
    };
    for k in 1..=MAX_ROCK_COLUMNS {
        assert_eq!(rock.add_column(&column(k as f64)), Some(k as u8));
    }
    assert_eq!(rock.add_column(&column(1.0)), Some(1));
    assert_eq!(rock.add_column(&column(999.0)), None);
}

#[test]
fn a_column_refuses_wrong_layers() {
    let new = |layers: &[(f64, f64)]| {
        let layer = |&(thickness, hardness)| RockLayer {
            thickness,
            hardness,
        };
        RockColumn::new(layers.iter().map(layer).collect())
    };
    assert!(new(&[]).is_none());
    assert!(new(&[(0.0, 1.0), (1.0, 1.0)]).is_none());
    assert!(new(&[(f64::NAN, 1.0), (1.0, 1.0)]).is_none());
    assert!(new(&[(1e9, 1.0), (1.0, 1.0)]).is_none());
    assert!(new(&[(10.0, 1.5)]).is_none());
    let column = new(&[(10.0, 0.0), (20.0, 1.0), (5.0, 0.2)]).unwrap();
    let layers = [-5.0, 9.0, 10.0, 29.0, 30.0, 1e6].map(|depth| column.layer(depth));
    assert_eq!(layers, [0, 0, 1, 1, 2, 2]);
}

#[test]
fn a_new_face_size_keeps_the_rock() {
    let rock = disc(2, normal([1.0, 1.0, 0.2]), 0.2, 700);
    for n in [512, 2048] {
        let new = rock.resampled(n);
        assert_eq!((new.face_size(), new.cell_size()), (n, 2));
        for (dir, inside) in [
            (normal([1.0, 1.0, 0.2]), true),
            (normal([1.0, 0.9, 0.3]), true),
            (normal([0.9, 1.0, 0.1]), true),
            (normal([1.0, 0.2, 0.0]), false),
        ] {
            let cell = new.at(dir);
            assert_eq!(!cell.is_plain(), inside);
            assert!(!inside || (cell.top, cell.part) == (700, 255));
        }
    }
}

#[test]
fn a_stretch_moves_the_rock_with_its_ground() {
    let mut map = Heightmap::with_tile_size(N, 64, Elevation::default().level(3000.0));
    map.set_rock(disc(2, MIDDLE, PI, 3100));
    let keep = Elevation::new(-6000.0, 9000.0).unwrap();
    assert!(map.set_range(keep, RangeMode::Keep).is_some());
    assert_eq!(map.rock().at(MIDDLE).top, 3100);
    let double = Elevation::new(-6000.0, 18000.0).unwrap();
    assert!(map.set_range(double, RangeMode::Stretch).is_some());
    // The ground is at 6,000 m, and it is 100 m below the top as before.
    assert!((map.rock().at(MIDDLE).top - 6100).abs() <= 1);
}
