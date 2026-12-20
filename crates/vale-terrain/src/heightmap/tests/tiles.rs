//! The tests of the tiles, the reads, and the dirty parts.

use super::*;

#[test]
fn a_paint_after_a_snapshot_leaves_the_snapshot_and_copies_only_its_tiles() {
    fn shared<T: Send + Sync>() {}
    shared::<Heightmap>();

    let n = 256;
    let mut map = Heightmap::with_tile_size(n, 32, 100);
    let (a, b) = (lonlat_to_dir(0.0, 0.0), lonlat_to_dir(180.0, 0.0));
    map.begin_stroke();
    map.stamp(&raise(a, 0.05));
    map.stamp(&raise(b, 0.05));
    map.end_stroke();
    map.take_reset();
    map.take_dirty();
    map.clear_changes();

    let snapshot = map.snapshot();
    assert!(!snapshot.can_undo() && !snapshot.has_changes());
    assert_eq!(snapshot.dirty, [None; FACES]);
    assert!(!snapshot.reset);
    let same = |x: &Option<Tile>, y: &Option<Tile>| match (x, y) {
        (Some(x), Some(y)) => Arc::ptr_eq(x, y),
        (None, None) => true,
        _ => false,
    };
    assert!(map.allocated_tiles() > 0);
    assert!(
        map.tiles
            .iter()
            .zip(&snapshot.tiles)
            .all(|(x, y)| same(x, y))
    );
    let before: Vec<Option<Vec<u16>>> = (0..map.tiles.len())
        .map(|index| map.tile(index).map(<[u16]>::to_vec))
        .collect();

    // A stroke, a stamp with no stroke, and one texel.
    map.begin_stroke();
    map.stamp(&raise(a, 0.05));
    map.end_stroke();
    map.stamp(&raise(lonlat_to_dir(90.0, 0.0), 0.05));
    map.set(5, 0, 0, 7);
    let painted: Vec<usize> = map.changed().collect();
    assert!(painted.len() > 2);
    for (index, before) in before.iter().enumerate() {
        assert_eq!(snapshot.tile(index), before.as_deref(), "tile {index}");
        let kept = same(&map.tiles[index], &snapshot.tiles[index]);
        assert_eq!(kept, !painted.contains(&index), "tile {index}");
    }
    assert_eq!(snapshot.sample(a), map.sample(b));
    assert!(map.sample(a) > snapshot.sample(a));

    // A paint on the snapshot leaves the first heightmap.
    let mut snapshot = snapshot;
    let level = map.sample(b);
    snapshot.stamp(&raise(b, 0.05));
    assert_eq!(map.sample(b), level);
    assert!(snapshot.sample(b) > level);
}

#[test]
fn solid_angles_sum_to_the_sphere() {
    let map = Heightmap::new(64, 0);
    let mut sum = 0.0;
    for y in 0..64 {
        for x in 0..64 {
            sum += map.texel_solid_angle(x, y);
        }
    }
    let sphere = 4.0 * std::f64::consts::PI;
    assert!((sum * 6.0 - sphere).abs() / sphere < 1e-3, "{}", sum * 6.0);
}

/// The ground area that one stamp changes, in steradians. A texel that
/// the brush covers in part counts by the part of the full rise. The
/// tiles are small, so the stamp crosses many tile edges.
fn painted_area(center: V3, radius: f64) -> f64 {
    let n = 256;
    let mut map = Heightmap::with_tile_size(n, 32, 0);
    map.stamp(&raise(center, radius));
    let mut area = 0.0;
    for face in 0..FACES {
        for y in 0..n {
            for x in 0..n {
                let rise = f64::from(map.get(face, x as i64, y as i64)) / 1000.0;
                area += rise * map.texel_solid_angle(x, y);
            }
        }
    }
    area
}

/// The design goal: the brush is the same circle at every place on the
/// sphere, with no stretch at a pole, a face edge, or a cube corner.
#[test]
fn brush_covers_the_same_ground_everywhere() {
    let radius: f64 = 0.12;
    let cap = TAU * (1.0 - radius.cos());
    let places = [
        ("equator", lonlat_to_dir(0.0, 0.0)),
        ("north pole", lonlat_to_dir(0.0, 90.0)),
        ("face edge", lonlat_to_dir(45.0, 0.0)),
        ("cube corner", lonlat_to_dir(45.0, 35.264)),
        ("mid latitude", lonlat_to_dir(-73.0, 61.0)),
        ("south", lonlat_to_dir(160.0, -80.0)),
    ];
    for (name, center) in places {
        let area = painted_area(center, radius);
        assert!(
            (area - cap).abs() / cap < 0.02,
            "{name}: painted {area}, cap {cap}"
        );
    }
}

/// The texel rectangle must not cut the brush. Compare with a stamp that
/// tests every texel of every face.
#[test]
fn stamp_rect_holds_the_full_brush() {
    let n = 128;
    let map = Heightmap::new(n, 0);
    let radii = [0.01, 0.08, MAX_BRUSH_RADIUS];
    for lat in (-90..=90).step_by(15) {
        for lon in (-180..180).step_by(15) {
            let center = lonlat_to_dir(f64::from(lon) + 3.0, f64::from(lat));
            for radius in radii {
                for face in 0..FACES {
                    let rect = brush_rect(map.face_size(), face, center, radius);
                    for y in 0..n {
                        for x in 0..n {
                            if angle(map.texel_dir(face, x, y), center) >= radius {
                                continue;
                            }
                            let inside = rect
                                .is_some_and(|r| x >= r.x0 && x < r.x1 && y >= r.y0 && y < r.y1);
                            assert!(inside, "lon {lon} lat {lat} r {radius} face {face}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn large_heightmap_uses_memory_only_for_painted_tiles() {
    let n = 8192;
    let mut map = Heightmap::new(n, 100);
    assert_eq!(map.allocated_tiles(), 0);
    assert_eq!(map.memory_bytes(), 0);
    assert_eq!(map.sample(lonlat_to_dir(20.0, 10.0)), 100);

    // The brush is about 100 texels wide, so it touches 4 tiles at most.
    let center = lonlat_to_dir(20.0, 10.0);
    map.begin_stroke();
    map.stamp(&raise(center, 0.01));
    map.end_stroke();
    assert!(map.sample(center) > 100);
    assert!((1..=4).contains(&map.allocated_tiles()));
    assert!(map.memory_bytes() <= 4 * TILE_SIZE * TILE_SIZE * 2);
    assert!(map.memory_bytes() * 1000 < FACES * n * n * 2);

    // A stamp that changes no texel takes no memory.
    let flat = lonlat_to_dir(-100.0, -40.0);
    let tiles = map.allocated_tiles();
    map.stamp(&Stamp {
        mode: Mode::Smooth,
        ..raise(flat, 0.01)
    });
    assert_eq!(map.allocated_tiles(), tiles);

    assert!(map.undo());
    assert_eq!(map.allocated_tiles(), 0);
}

/// A code that is different for each texel of a map with faces of 64.
fn code(face: usize, x: usize, y: usize) -> u16 {
    (face * 4096 + y * 64 + x) as u16
}

/// Each row is one face. The four numbers are the faces past the +u, -u,
/// +v, and -v edges. This follows from the layout in `cube.rs`.
const NEXT_FACE: [[usize; 4]; FACES] = [
    [2, 3, 4, 5],
    [2, 3, 4, 5],
    [4, 5, 0, 1],
    [4, 5, 0, 1],
    [0, 1, 2, 3],
    [0, 1, 2, 3],
];

/// The test reads along the middle row or column of each face, where the
/// texel grids of two faces line up.
#[test]
fn read_past_a_face_edge_gets_the_next_face() {
    let n = 64;
    let mut map = Heightmap::with_tile_size(n, 16, 0);
    for face in 0..FACES {
        for y in 0..n {
            for x in 0..n {
                map.set(face, x, y, code(face, x, y));
            }
        }
    }
    let (n, mid) = (n as i64, n / 2);
    for (face, &[pu, nu, pv, nv]) in NEXT_FACE.iter().enumerate() {
        for k in 0..16 {
            // The texel `k` steps past the shared edge, on the next face.
            // A positive face meets its neighbors at their far edges.
            let depth = if face % 2 == 0 { 63 - k } else { k };
            let k = k as i64;
            let m = mid as i64;
            // Past a u edge, the depth runs along v of the next face.
            assert_eq!(map.get(face, n + k, m), code(pu, mid, depth));
            assert_eq!(map.get(face, -1 - k, m), code(nu, mid, depth));
            // Past a v edge, the depth runs along u of the next face.
            assert_eq!(map.get(face, m, n + k), code(pv, depth, mid));
            assert_eq!(map.get(face, m, -1 - k), code(nv, depth, mid));
        }
    }
}

#[test]
fn read_rect_joins_tiles() {
    let n = 64;
    let mut map = Heightmap::with_tile_size(n, 16, 7);
    map.set(1, 20, 30, 500);
    let rect = TexelRect {
        x0: 10,
        y0: 28,
        x1: 40,
        y1: 34,
    };
    let mut out = Vec::new();
    map.read_rect(1, rect, &mut out);
    assert_eq!(out.len(), 30 * 6);
    for (i, &level) in out.iter().enumerate() {
        let (x, y) = (10 + i % 30, 28 + i / 30);
        assert_eq!(level, if (x, y) == (20, 30) { 500 } else { 7 });
    }
}

/// The mean of the texels of the face in one block, from single reads.
fn block_mean(map: &Heightmap, face: usize, x: usize, y: usize, factor: usize) -> u16 {
    let n = map.face_size();
    let (mut sum, mut count) = (0u64, 0u64);
    for sy in y * factor..((y + 1) * factor).min(n) {
        for sx in x * factor..((x + 1) * factor).min(n) {
            sum += u64::from(map.get(face, sx as i64, sy as i64));
            count += 1;
        }
    }
    ((sum + count / 2) / count) as u16
}

fn reduced(map: &Heightmap, face: usize, rect: TexelRect, factor: usize) -> Vec<u16> {
    let mut out = Vec::new();
    map.read_reduced(face, rect, factor, &mut out);
    out
}

#[test]
fn a_reduced_texel_is_the_mean_of_its_texels() {
    let mut map = Heightmap::with_tile_size(64, 16, 10);
    // The block of the reduced texel at 5, 2 with a factor of 4.
    for (i, level) in [3u16, 1000, 65535, 22].into_iter().enumerate() {
        map.set(2, 20 + i, 9, level);
    }
    let rect = TexelRect {
        x0: 4,
        y0: 2,
        x1: 7,
        y1: 3,
    };
    // The sum is 66,560 plus 12 texels at 10, and 66,680 / 16 is 4167.5.
    assert_eq!(reduced(&map, 2, rect, 4), [10, 4168, 10]);
    // With a factor of 2, a block has 2 of those texels and 2 at 10.
    let rect = TexelRect {
        x0: 10,
        y0: 4,
        x1: 12,
        y1: 5,
    };
    assert_eq!(reduced(&map, 2, rect, 2), [256, 16394]);
}

#[test]
fn a_tile_with_no_memory_reads_as_the_base() {
    let mut map = Heightmap::with_tile_size(64, 16, 777);
    map.set(1, 40, 40, 900);
    let all = TexelRect {
        x0: 0,
        y0: 0,
        x1: 16,
        y1: 16,
    };
    assert_eq!(reduced(&map, 0, all, 4), [777; 256]);
    assert!(map.reduced_is_base(0, all, 4));
    assert!(!map.reduced_is_base(1, all, 4));
    // The tile with memory is at the reduced texels from 8 to 12.
    let near = TexelRect {
        x0: 4,
        y0: 8,
        x1: 8,
        y1: 12,
    };
    assert!(map.reduced_is_base(1, near, 4));
    assert_eq!(reduced(&map, 1, near, 4), [777; 16]);
    let at = TexelRect {
        x0: 7,
        y0: 11,
        x1: 9,
        y1: 12,
    };
    assert!(!map.reduced_is_base(1, at, 4));
    assert_eq!(map.allocated_tiles(), 1);
}

#[test]
fn a_factor_of_1_reads_the_texels() {
    let mut map = Heightmap::with_tile_size(64, 16, 7);
    for i in 0..40 {
        map.set(3, 10 + i, 5 + i, 100 + i as u16);
    }
    let rect = TexelRect {
        x0: 3,
        y0: 2,
        x1: 60,
        y1: 50,
    };
    let mut plain = Vec::new();
    map.read_rect(3, rect, &mut plain);
    assert_eq!(reduced(&map, 3, rect, 1), plain);
    assert_eq!(rect.reduced(1), rect);
}

/// A face of 70 has 18 reduced texels along one side with a factor of 4,
/// and the last one has 2 texels along that side. With a factor of 32, a
/// block has texels in four tiles.
#[test]
fn a_reduced_rect_crosses_tiles_and_the_face_edge() {
    let n = 70;
    let mut map = Heightmap::with_tile_size(n, 16, 50);
    for y in 0..n {
        for x in (y % 3..n).step_by(3) {
            // The tiles of one row and one column keep no memory.
            if x / 16 != 2 && y / 16 != 1 {
                map.set(4, x, y, (x * 331 + y * 7919) as u16);
            }
        }
    }
    for factor in [2, 4, 16, 32] {
        let size = n.div_ceil(factor);
        let rects = [
            TexelRect {
                x0: 0,
                y0: 0,
                x1: size,
                y1: size,
            },
            TexelRect {
                x0: size / 3,
                y0: size / 2,
                x1: size,
                y1: size,
            },
        ];
        for rect in rects {
            let out = reduced(&map, 4, rect, factor);
            let width = rect.x1 - rect.x0;
            assert_eq!(out.len(), width * (rect.y1 - rect.y0));
            for (i, &level) in out.iter().enumerate() {
                let (x, y) = (rect.x0 + i % width, rect.y0 + i / width);
                assert_eq!(level, block_mean(&map, 4, x, y, factor), "{factor} {x} {y}");
            }
        }
    }
}

#[test]
fn a_dirty_rect_maps_to_the_reduced_texels_that_cover_it() {
    let rect = TexelRect {
        x0: 9,
        y0: 16,
        x1: 17,
        y1: 24,
    };
    let covering = TexelRect {
        x0: 1,
        y0: 2,
        x1: 3,
        y1: 3,
    };
    assert_eq!(rect.reduced(8), covering);
}

/// Face 2 is high and face 0 is low. A smooth stamp on face 0, at the
/// shared edge, must raise face 0.
#[test]
fn smooth_reads_the_next_face() {
    let n = 64;
    let mut map = Heightmap::with_tile_size(n, 16, 0);
    for y in 0..n {
        for x in 0..n {
            map.set(2, x, y, 10000);
        }
    }
    map.stamp(&Stamp {
        mode: Mode::Smooth,
        ..raise(lonlat_to_dir(43.0, 0.0), 0.1)
    });
    assert!(map.get(0, n as i64 - 1, n as i64 / 2) > 0);
}

#[test]
fn undo_puts_back_the_stroke() {
    let mut map = Heightmap::with_tile_size(64, 16, 100);
    let center = lonlat_to_dir(45.0, 0.0);
    map.begin_stroke();
    map.stamp(&Stamp {
        hardness: 0.5,
        strength: 500.0,
        ..raise(center, 0.2)
    });
    assert!(map.end_stroke());
    assert!(map.sample(center) > 100);
    assert!(map.undo());
    assert_eq!(map.allocated_tiles(), 0);
    assert_eq!(map.sample(center), 100);
}

#[test]
fn the_dirty_parts_of_loaded_tiles_are_the_tiles() {
    let mut map = Heightmap::with_tile_size(64, 16, 100);
    map.take_dirty_parts();
    let tile = vec![7; 16 * 16];
    // Two tiles side by side in one row, and one far from them.
    map.load_tile(1, 0, 0, &tile);
    map.load_tile(1, 1, 0, &tile);
    map.load_tile(1, 3, 3, &tile);
    map.clear_tile(2, 2, 1);
    assert_eq!(
        map.take_dirty_parts(),
        [(1, rect(0, 0, 32, 16)), (1, rect(48, 48, 64, 64))]
    );
    assert!(map.take_dirty_parts().is_empty());
    map.mark_reset();
    assert_eq!(map.take_dirty_parts().len(), FACES);
}

#[test]
fn many_dirty_parts_become_the_rectangle_around_them() {
    let n = 2 * MAX_DIRTY_PARTS;
    let mut map = Heightmap::with_tile_size(n, 1, 100);
    map.take_dirty_parts();
    for i in 0..=MAX_DIRTY_PARTS {
        map.load_tile(0, i, i, &[7]);
    }
    let all = rect(0, 0, MAX_DIRTY_PARTS + 1, MAX_DIRTY_PARTS + 1);
    assert_eq!(map.take_dirty_parts(), [(0, all)]);
}

#[test]
fn store_rect_changed_gives_the_parts_in_the_changed_tiles() {
    let mut map = Heightmap::with_tile_size(64, 16, 100);
    let whole = rect(4, 4, 60, 60);
    let mut data = vec![100; 56 * 56];
    // Texels in the tiles of columns 1 and 2 of row 1, and of row 3.
    data[(20 - 4) * 56 + (20 - 4)] = 5;
    data[(20 - 4) * 56 + (40 - 4)] = 5;
    data[(50 - 4) * 56 + (10 - 4)] = 5;
    let changed = map.store_rect_changed(0, whole, &data);
    assert_eq!(changed, [rect(16, 16, 48, 32), rect(4, 48, 16, 60)]);
    assert_eq!(map.get(0, 20, 20), 5);
    assert!(map.store_rect_changed(0, whole, &data).is_empty());
}

#[test]
fn a_shared_tile_keeps_its_texels_after_a_change() {
    let mut map = Heightmap::with_tile_size(64, 16, 100);
    assert!(map.shared_tile(0).is_none());
    map.set(0, 1, 1, 5);
    let shared = map.shared_tile(0).unwrap();
    map.set(0, 1, 1, 9);
    assert_eq!(shared[16 + 1], 5);
    assert_eq!(map.tile(0).unwrap()[16 + 1], 9);
}

#[test]
fn stamp_plan_lists_the_texels_that_stamp_marks() {
    let mut map = Heightmap::with_tile_size(64, 16, 100);
    let stamp = raise(lonlat_to_dir(45.0, 35.264), 5.0);
    let plan = map.stamp_plan(&stamp);
    assert_eq!(plan.stamp.radius, MAX_BRUSH_RADIUS);
    // A quarter of the radius, in texels of 90 / 64 degrees.
    assert_eq!(plan.reach, 3);
    assert_eq!(plan.rects.iter().flatten().count(), 3);
    map.take_dirty();
    map.stamp(&stamp);
    assert_eq!(map.take_dirty(), plan.rects);
    assert_eq!(map.stamp_plan(&raise(stamp.center, 0.001)).reach, 1);
}

#[test]
fn base_is_the_level_of_a_fill() {
    let mut map = Heightmap::with_tile_size(64, 16, 100);
    assert_eq!(map.base(), 100);
    map.set(0, 1, 1, 5);
    assert_eq!(map.base(), 100);
    map.fill(300);
    assert_eq!(map.base(), 300);
    map.undo();
    assert_eq!(map.base(), 100);
}

#[test]
fn take_reset_is_true_one_time_after_a_new_base() {
    let mut map = Heightmap::with_tile_size(64, 16, 100);
    assert!(map.take_reset());
    assert_eq!(map.take_dirty(), [None; FACES]);
    assert!(!map.take_reset());

    // A stamp and its undo keep the base level.
    map.begin_stroke();
    map.stamp(&raise(lonlat_to_dir(0.0, 0.0), 0.1));
    map.end_stroke();
    map.undo();
    assert!(!map.take_reset());
    assert!(map.take_dirty()[0].is_some());

    map.fill(300);
    assert!(map.take_reset());
    assert!(!map.take_reset());
    // A fill to the same level changes nothing.
    map.fill(300);
    assert!(!map.take_reset());

    map.undo();
    assert!(map.take_reset());
    assert_eq!(map.take_dirty(), [None; FACES]);

    // `take_dirty` does not clear the reset.
    map.fill(500);
    map.take_dirty();
    assert!(map.take_reset());

    map.mark_reset();
    assert!(map.take_reset());
    assert!(!map.take_reset());
}

#[test]
fn allocated_rects_lists_the_tiles_with_memory() {
    let mut map = Heightmap::with_tile_size(40, 16, 0);
    assert_eq!(map.allocated_rects().count(), 0);
    map.set(1, 3, 20, 9);
    map.set(4, 39, 39, 9);
    let rect = |x0, y0, x1, y1| TexelRect { x0, y0, x1, y1 };
    // The last tile of a face stops at the face edge.
    let expected = vec![(1, rect(0, 16, 16, 32)), (4, rect(32, 32, 40, 40))];
    assert_eq!(map.allocated_rects().collect::<Vec<_>>(), expected);
}

#[test]
fn store_rect_writes_texels_and_undo_puts_them_back() {
    let mut map = Heightmap::with_tile_size(64, 16, 100);
    map.set(2, 20, 20, 7);
    map.take_dirty();
    // The rectangle covers parts of 9 tiles. Only one new texel is not
    // equal to the texel in the map.
    let rect = TexelRect {
        x0: 10,
        y0: 12,
        x1: 40,
        y1: 36,
    };
    let mut data = Vec::new();
    map.read_rect(2, rect, &mut data);
    data[(33 - 12) * 30 + (35 - 10)] = 900;
    map.begin_stroke();
    map.store_rect(2, rect, &data);
    assert!(map.end_stroke());
    assert_eq!(map.take_dirty(), [None; FACES]);
    assert_eq!(map.allocated_tiles(), 2);
    assert_eq!(map.get(2, 35, 33), 900);
    assert_eq!(map.get(2, 20, 20), 7);
    let mut back = Vec::new();
    map.read_rect(2, rect, &mut back);
    assert_eq!(back, data);

    assert!(map.undo());
    assert_eq!(map.allocated_tiles(), 1);
    assert_eq!(map.get(2, 35, 33), 100);
    assert_eq!(map.get(2, 20, 20), 7);

    // Equal texels are not a change of the stroke.
    map.begin_stroke();
    map.store_rect(2, rect, &vec![100; 30 * 24][..]);
    assert!(map.end_stroke());
    map.begin_stroke();
    map.store_rect(2, rect, &vec![100; 30 * 24][..]);
    assert!(!map.end_stroke());
}
