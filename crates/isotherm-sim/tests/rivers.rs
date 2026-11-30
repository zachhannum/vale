//! The rivers: the runoff of the model on the flow network of the terrain.

use isotherm_sim::grid::dot;
use isotherm_sim::rivers::{Rivers, lake_evaporation_mm_day};
use isotherm_sim::{Grid, Params};
use isotherm_world::{Heightmap, Planet, World};

const FINE: usize = 64;

/// The angle between two places, in degrees of latitude and longitude, in
/// degrees.
fn distance(a: (f64, f64), b: (f64, f64)) -> f64 {
    let v = |(lat, lon): (f64, f64)| {
        let (lat, lon): (f64, f64) = (lat.to_radians(), lon.to_radians());
        [lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin()]
    };
    dot(v(a), v(b)).clamp(-1.0, 1.0).acos().to_degrees()
}

/// A square continent from 30° south to 30° north and from 30° west to
/// 30° east, highest at its center, with a crater 300 m deep centered at
/// 10° north and 10° east.
fn world() -> World {
    let mut world = World::flat("Basin", Planet::earth(), FINE);
    let mut map = Heightmap::new(FINE, world.terrain.level(-1000.0));
    for face in 0..6 {
        for y in 0..FINE {
            for x in 0..FINE {
                let d = map.texel_dir(face, x, y);
                let lat = d[2].asin().to_degrees();
                let lon = d[1].atan2(d[0]).to_degrees();
                let edge = (30.0 - lat.abs()).min(30.0 - lon.abs());
                if edge <= 0.0 {
                    continue;
                }
                let mut z = 100.0 + 40.0 * edge;
                let r = distance((lat, lon), (10.0, 10.0));
                if r < 6.0 {
                    z = z.min(300.0 + 60.0 * r);
                }
                map.set(face, x, y, world.terrain.level(z));
            }
        }
    }
    world.terrain.heights = map;
    world
}

#[test]
fn the_runoff_reaches_the_sea() {
    let world = world();
    let grid = Grid::new(16);
    let rivers = Rivers::new(&world, &grid);
    let runoff = vec![1.0f32; grid.len()];
    let discharge = rivers.discharge(&runoff, &vec![0.0; grid.len()]);
    let land: f64 = (0..rivers.sea().len())
        .filter(|&i| !rivers.sea()[i])
        .map(|i| 1.0 / 1000.0 / 86_400.0 * rivers.areas_m2()[i])
        .sum();
    let to_sea = rivers.to_sea(&discharge);
    assert!(land > 0.0);
    assert!((to_sea - land).abs() < 1e-3 * land, "{to_sea} of {land}");
    // The largest river carries water from far inland.
    let most = discharge.iter().copied().fold(0.0f32, f32::max);
    assert!(most > 1000.0, "{most}");
    let wide = rivers.segments(&discharge, 100.0);
    assert!(!wide.is_empty() && wide.iter().all(|s| s.discharge >= 100.0));
}

#[test]
fn a_dry_basin_ends_its_rivers() {
    let world = world();
    let grid = Grid::new(16);
    let rivers = Rivers::new(&world, &grid);
    let runoff = vec![1.0f32; grid.len()];
    let wet = rivers.discharge(&runoff, &vec![0.0; grid.len()]);
    let dry = rivers.discharge(&runoff, &vec![50.0; grid.len()]);
    let flow = rivers.flow();
    let crater = (0..flow.cell_count())
        .max_by(|&a, &b| {
            let c = |i: usize| {
                let d = flow.cell_dir(i);
                -distance(
                    (d[2].asin().to_degrees(), d[1].atan2(d[0]).to_degrees()),
                    (10.0, 10.0),
                )
            };
            c(a).total_cmp(&c(b))
        })
        .unwrap();
    assert!(flow.depressions()[crater]);
    assert!(wet[crater] > 0.0);
    assert_eq!(dry[crater], 0.0);
    // The water of the basin does not reach the sea.
    let basin: f64 = (0..flow.cell_count())
        .filter(|&i| flow.depressions()[i])
        .map(|i| 1.0 / 1000.0 / 86_400.0 * rivers.areas_m2()[i])
        .sum();
    assert!(basin > 0.0);
    assert!(rivers.to_sea(&dry) < rivers.to_sea(&wet) - 0.99 * basin);
}

#[test]
fn a_lake_evaporates_more_in_warm_dry_wind() {
    let p = Params::earth();
    let warm = lake_evaporation_mm_day(&p, 101_325.0, 30.0, 10.0, 5.0, 1.0);
    let cool = lake_evaporation_mm_day(&p, 101_325.0, 10.0, 5.0, 5.0, 1.0);
    let wetter = lake_evaporation_mm_day(&p, 101_325.0, 30.0, 10.0, 5.0, 1.5);
    assert!(
        warm > cool && cool > 0.0 && wetter > warm,
        "{warm} {cool} {wetter}"
    );
    assert!(warm < 20.0);
}
