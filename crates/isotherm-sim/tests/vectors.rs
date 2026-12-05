//! The east and north axes of the winds and the currents, in the model and
//! in the reference of the Earth preset, and the vector checks on the real
//! reference.

use isotherm_fields::{Field, Output};
use isotherm_sim::Grid;
use isotherm_sim::circulation::east_north;
use isotherm_sim::grid::dot;
use isotherm_sim::observations::stats::vector_correlation;
use isotherm_sim::observations::{Check, Kind, Reference, RunMeans, checks};

/// The reference of a grid, or `None` if the file is not there.
fn reference(n: usize) -> Option<Reference> {
    Reference::earth(n).ok()
}

fn plane(r: &Reference, key: &str, period: usize) -> Vec<f64> {
    let f = r.field(key).unwrap();
    f.planes[period].iter().map(|&x| f64::from(x)).collect()
}

fn year(r: &Reference, key: &str) -> Vec<f64> {
    r.field(key)
        .unwrap()
        .year()
        .iter()
        .map(|&x| f64::from(x))
        .collect()
}

/// The area-weighted mean of `v` over the finite cells in the box.
fn box_mean(r: &Reference, grid: &Grid, v: &[f64], lat: (f64, f64), lon: (f64, f64)) -> f64 {
    let (mut s, mut w) = (0.0, 0.0);
    for (i, &(a, b)) in r.centers.iter().enumerate() {
        let inside_lon = if lon.0 <= lon.1 {
            (lon.0..=lon.1).contains(&b)
        } else {
            b >= lon.0 || b <= lon.1
        };
        if (lat.0..=lat.1).contains(&a) && inside_lon && v[i].is_finite() {
            s += grid.area(i) * v[i];
            w += grid.area(i);
        }
    }
    assert!(w > 0.0, "no cells in {lat:?} {lon:?}");
    s / w
}

#[test]
fn east_and_north_are_the_geographic_axes_on_every_face() {
    let grid = Grid::new(16);
    let mut faces = [0; 6];
    for i in 0..grid.len() {
        let c = grid.center(i);
        let (lat, lon) = grid.lat_lon(i);
        let east = [-lon.sin(), lon.cos(), 0.0];
        let north = [-lat.sin() * lon.cos(), -lat.sin() * lon.sin(), lat.cos()];
        let (e, n) = east_north(c);
        for k in 0..3 {
            assert!((e[k] - east[k]).abs() < 1e-12, "cell {i}");
            assert!((n[k] - north[k]).abs() < 1e-12, "cell {i}");
        }
        // A solid-body rotation about the axis is east only, and the
        // tangent part of the axis is north only.
        let spin = [-c[1], c[0], 0.0];
        assert!((dot(spin, e) - lat.cos()).abs() < 1e-12);
        assert!(dot(spin, n).abs() < 1e-12);
        let up = [-c[2] * c[0], -c[2] * c[1], 1.0 - c[2] * c[2]];
        assert!(dot(up, e).abs() < 1e-12);
        assert!((dot(up, n) - lat.cos()).abs() < 1e-12);
        faces[grid.face_xy(i).0] += 1;
    }
    assert_eq!(faces, [256; 6]);
}

#[test]
fn the_reference_centers_are_the_grid_centers() {
    for n in [32, 64] {
        let r = reference(n).unwrap();
        let grid = Grid::new(n);
        for i in 0..grid.len() {
            let (lat, lon) = grid.lat_lon(i);
            let (a, b) = r.centers[i];
            assert!((lat.to_degrees() - a).abs() < 1e-3, "{n} {i}");
            let d = (lon.to_degrees() - b).rem_euclid(360.0);
            assert!(d.min(360.0 - d) < 1e-3 || a.abs() > 89.9, "{n} {i}");
        }
    }
}

/// The observed winds and currents point the way that the known patterns
/// do, at each grid that has a reference.
#[test]
fn the_reference_winds_and_currents_point_east_and_north() {
    for n in [32, 64, 128, 256] {
        let Some(r) = reference(n) else {
            eprintln!("no reference of {n}");
            continue;
        };
        let grid = Grid::new(n);
        let (ue, vn) = (year(&r, "wind_east"), year(&r, "wind_north"));
        let all = (-180.0, 180.0);
        // The trade winds blow from the east and toward the equator, and
        // the westerlies of the south blow from the west.
        assert!(box_mean(&r, &grid, &ue, (8.0, 18.0), all) < -2.0);
        assert!(box_mean(&r, &grid, &ue, (-18.0, -8.0), all) < -2.0);
        assert!(box_mean(&r, &grid, &vn, (8.0, 18.0), all) < -0.5);
        assert!(box_mean(&r, &grid, &vn, (-18.0, -8.0), all) > 0.5);
        assert!(box_mean(&r, &grid, &ue, (-55.0, -45.0), all) > 5.0);
        // In July, the monsoon of the Arabian Sea blows from the
        // south-west.
        let (uj, vj) = (plane(&r, "wind_east", 6), plane(&r, "wind_north", 6));
        assert!(box_mean(&r, &grid, &uj, (10.0, 15.0), (55.0, 65.0)) > 5.0);
        assert!(box_mean(&r, &grid, &vj, (10.0, 15.0), (55.0, 65.0)) > 1.0);

        let (ce, cn) = (year(&r, "current_east"), year(&r, "current_north"));
        let gulf = box_mean(&r, &grid, &ce, (36.0, 41.0), (-72.0, -60.0));
        let kuroshio = box_mean(&r, &grid, &ce, (33.0, 37.0), (141.0, 150.0));
        let acc = box_mean(&r, &grid, &ce, (-58.0, -45.0), all);
        let equator = box_mean(&r, &grid, &ce, (-1.0, 3.0), (-160.0, -100.0));
        let agulhas = box_mean(&r, &grid, &cn, (-34.0, -28.0), (28.0, 33.0));
        let brazil = box_mean(&r, &grid, &cn, (-35.0, -24.0), (-50.0, -40.0));
        let eac = box_mean(&r, &grid, &cn, (-34.0, -24.0), (150.0, 160.0));
        let florida = box_mean(&r, &grid, &cn, (26.0, 31.0), (-81.0, -78.0));
        eprintln!(
            "{n}: Gulf Stream {gulf:.3} Kuroshio {kuroshio:.3} ACC {acc:.3} equator {equator:.3} \
             Agulhas {agulhas:.3} Brazil {brazil:.3} EAC {eac:.3} Florida {florida:.3} m/s"
        );
        assert!(gulf > 0.1 && kuroshio > 0.1 && acc > 0.05);
        assert!(equator < -0.1);
        assert!(agulhas < -0.02 && brazil < -0.02);
        assert!(florida > 0.3);
    }
}

fn field_of(n: usize, planes: impl Fn(usize) -> Vec<f64>) -> Field {
    let mut field = Field::new(n);
    for m in 0..12 {
        field.months[m] = planes(m)
            .iter()
            .map(|&v| if v.is_finite() { v as f32 } else { 0.0 })
            .collect();
    }
    field.filled = [true; 12];
    field.update_year();
    field
}

/// The checks of a run whose wind and current are the observed ones,
/// turned by `turn`: (u, v) becomes `turn(u, v)`.
fn turned_checks(r: &Reference, turn: fn(f64, f64) -> (f64, f64)) -> Vec<Check> {
    let n = r.face_size;
    let grid = Grid::new(n);
    let pair = |e: &str, no: &str, m: usize| -> [Vec<f64>; 2] {
        let f = r.field(e).unwrap();
        let k = m.min(f.planes.len() - 1);
        let (u, v) = (plane(r, e, k), plane(r, no, k));
        let (a, b): (Vec<f64>, Vec<f64>) = u.iter().zip(&v).map(|(&u, &v)| turn(u, v)).unzip();
        [a, b]
    };
    let fields: Vec<(Output, Field)> = vec![
        (
            Output::WindEast,
            field_of(n, |m| pair("wind_east", "wind_north", m)[0].clone()),
        ),
        (
            Output::WindNorth,
            field_of(n, |m| pair("wind_east", "wind_north", m)[1].clone()),
        ),
        (
            Output::CurrentEast,
            field_of(n, |m| pair("current_east", "current_north", m)[0].clone()),
        ),
        (
            Output::CurrentNorth,
            field_of(n, |m| pair("current_east", "current_north", m)[1].clone()),
        ),
    ];
    let land: Vec<bool> = r.kind.iter().map(|&k| k == Kind::Land).collect();
    let height = vec![0.0; grid.len()];
    let run = RunMeans {
        grid: &grid,
        land: &land,
        height_m: &height,
        fields: fields.iter().map(|(o, f)| (*o, f)).collect(),
        radius_m: 6.371e6,
        fine: None,
        finished: None,
    };
    checks(&run, r).unwrap()
}

fn value(checks: &[Check], key: &str) -> f64 {
    let c = checks.iter().find(|c| c.key == key).unwrap();
    c.value.unwrap_or_else(|| panic!("{key}: {}", c.note))
}

/// The observed fields as the model values score perfectly; turned by 90°
/// they have no correlation, and reversed they score −1.
#[test]
fn the_vector_checks_score_the_observations_themselves() {
    for n in [32, 64, 128, 256] {
        let Some(r) = reference(n) else {
            continue;
        };
        let same = turned_checks(&r, |u, v| (u, v));
        let wbc = [
            "wbc_north_atlantic",
            "wbc_north_pacific",
            "wbc_south_atlantic",
            "wbc_indian",
            "wbc_south_pacific",
        ];
        assert!((value(&same, "wind_pattern") - 1.0).abs() < 1e-6, "{n}");
        assert!((value(&same, "current_pattern") - 1.0).abs() < 1e-6, "{n}");
        assert!(value(&same, "current_cells") < 1e-6, "{n}");
        assert!(value(&same, "wind_sign_north") < 1e-9, "{n}");
        assert!(value(&same, "wind_sign_south") < 1e-9, "{n}");
        for key in wbc {
            assert!((value(&same, key) - 1.0).abs() < 1e-6, "{n} {key}");
        }
        let left = turned_checks(&r, |u, v| (-v, u));
        assert!(value(&left, "wind_pattern").abs() < 1e-6, "{n}");
        assert!(value(&left, "current_pattern").abs() < 1e-6, "{n}");
        let back = turned_checks(&r, |u, v| (-u, -v));
        // The worst month of the reversed wind is −1 too.
        assert!((value(&back, "wind_pattern") + 1.0).abs() < 1e-6, "{n}");
        assert!((value(&back, "current_pattern") + 1.0).abs() < 1e-6, "{n}");
        // Only the east part: the share of the energy of the east wind.
        let east = turned_checks(&r, |u, _| (u, 0.0));
        eprintln!(
            "{n}: the east wind alone scores {:.3}, the east current alone {:.3}",
            value(&east, "wind_pattern"),
            value(&east, "current_pattern")
        );
    }
}

/// The mean of the cells of a grid of `n` over the blocks of a grid of
/// `coarse`, with the area weights, over the finite cells.
fn block_mean(v: &[f64], n: usize, coarse: usize) -> Vec<f64> {
    let grid = Grid::new(n);
    let k = n / coarse;
    let mut sums = vec![(0.0, 0.0); 6 * coarse * coarse];
    for (i, &x) in v.iter().enumerate() {
        if x.is_finite() {
            let (f, cx, cy) = grid.face_xy(i);
            let j = f * coarse * coarse + (cy / k) * coarse + cx / k;
            sums[j].0 += grid.area(i) * x;
            sums[j].1 += grid.area(i);
        }
    }
    sums.iter()
        .map(|&(s, w)| if w > 0.0 { s / w } else { f64::NAN })
        .collect()
}

/// The area of each sea cell of a reference with drifter data, and 0
/// elsewhere.
fn sea_weights(r: &Reference, e: &[f64], no: &[f64]) -> Vec<f64> {
    let grid = Grid::new(r.face_size);
    (0..grid.len())
        .map(|i| {
            if r.kind[i] == Kind::Sea && e[i].is_finite() && no[i].is_finite() {
                grid.area(i)
            } else {
                0.0
            }
        })
        .collect()
}

/// How the drifter currents of the fine references agree with the
/// reference of 64, as block means. Prints the numbers; the agreement
/// bounds what a check at a fine grid can reach.
#[test]
fn the_fine_drifter_currents_agree_with_the_coarse_ones_as_block_means() {
    let coarse = reference(64).unwrap();
    let (e64, n64) = (
        year(&coarse, "current_east"),
        year(&coarse, "current_north"),
    );
    let w64 = sea_weights(&coarse, &e64, &n64);
    for n in [128, 256] {
        let Some(r) = reference(n) else {
            continue;
        };
        let (e, no) = (year(&r, "current_east"), year(&r, "current_north"));
        let w = sea_weights(&r, &e, &no);
        let grid = Grid::new(n);
        let covered = w.iter().filter(|&&x| x > 0.0).count();
        let mean = |w: &[f64], v: &[f64]| -> f64 {
            let (mut s, mut t) = (0.0, 0.0);
            for (a, b) in w.iter().zip(v) {
                if *a > 0.0 && b.is_finite() {
                    s += a * b;
                    t += a;
                }
            }
            s / t
        };
        let mean_east = mean(&w, &e);
        // The block means of the fine cells, against the cells of 64.
        let (be, bn) = (block_mean(&e, n, 64), block_mean(&no, n, 64));
        let blocks = vector_correlation(&w64, (&be, &bn), (&e64, &n64)).unwrap();
        // The cells of 64, spread over the fine cells, against the fine
        // cells: the check at the fine grid of a model that equals the
        // reference of 64.
        let spread = |v: &[f64]| -> Vec<f64> {
            (0..grid.len())
                .map(|i| {
                    let (f, x, y) = grid.face_xy(i);
                    let k = n / 64;
                    v[f * 64 * 64 + (y / k) * 64 + x / k]
                })
                .collect()
        };
        let (se, sn) = (spread(&e64), spread(&n64));
        let fine = vector_correlation(&w, (&se, &sn), (&e, &no)).unwrap();
        eprintln!(
            "{n}: the mean east current of 64 is {:.4} m/s, and {:.4} m/s over the cells of {n}",
            mean(&w64, &e64),
            mean(&w, &se)
        );
        eprintln!(
            "{n}: {covered} of {} cells ({:.0} %), mean east {mean_east:.4} m/s; \
             block means to 64 against 64: {blocks:.3}; 64 spread to {n} against {n}: {fine:.3}",
            grid.len(),
            100.0 * covered as f64 / grid.len() as f64
        );
        assert!(blocks > 0.8, "{n}: {blocks}");
    }
}

/// The wind of a run whose pressure is the observed pressure, with the
/// balance of pressure, friction, and Coriolis force of the model. This is
/// the best score the diagnostic wind of the model can reach, and the
/// zonal means of the observed wind give the score of a perfect zonal
/// wind.
#[test]
fn the_wind_of_the_observed_pressure_scores_the_wind_check() {
    use isotherm_sim::grid::{cross, scale, sub};
    use isotherm_sim::ops::{gradient, tangent_part};
    // The friction rate of the old diagnostic wind over the sea, in 1/s.
    const FRICTION_SEA: f64 = 1.5e-5;
    for n in [32, 64] {
        let r = reference(n).unwrap();
        let grid = Grid::new(n);
        let w = grid.areas().to_vec();
        let (mut worst, mut zonal_worst) = (f64::MAX, f64::MAX);
        let mut g = vec![[0.0; 3]; grid.len()];
        for m in 0..12 {
            let p: Vec<f64> = plane(&r, "pressure", m).iter().map(|x| x * 100.0).collect();
            gradient(&grid, &p, &mut g);
            let (mut ue, mut vn) = (vec![0.0; grid.len()], vec![0.0; grid.len()]);
            for i in 0..grid.len() {
                let c = grid.center(i);
                let grad = scale(tangent_part(g[i], c), 1.0 / 6.371e6);
                let force = scale(grad, -1.0 / 1.2);
                let friction = if r.kind[i] == Kind::Land {
                    2.0 * FRICTION_SEA
                } else {
                    FRICTION_SEA
                };
                let f = 2.0 * 7.292e-5 * c[2];
                let d = friction * friction + f * f;
                let u = scale(
                    sub(scale(force, friction), scale(cross(c, force), f)),
                    1.0 / d,
                );
                let (e, no) = east_north(c);
                ue[i] = dot(u, e);
                vn[i] = dot(u, no);
            }
            let (uo, vo) = (plane(&r, "wind_east", m), plane(&r, "wind_north", m));
            worst = worst.min(vector_correlation(&w, (&ue, &vn), (&uo, &vo)).unwrap());
            // The zonal means of the observed wind, in bands of 2°.
            let band = |i: usize| ((r.centers[i].0 + 90.0) / 2.0) as usize;
            let mut sums = vec![[0.0; 3]; 91];
            for i in 0..grid.len() {
                let b = &mut sums[band(i)];
                b[0] += w[i] * uo[i];
                b[1] += w[i] * vo[i];
                b[2] += w[i];
            }
            let zu: Vec<f64> = (0..grid.len())
                .map(|i| sums[band(i)][0] / sums[band(i)][2])
                .collect();
            let zv: Vec<f64> = (0..grid.len())
                .map(|i| sums[band(i)][1] / sums[band(i)][2])
                .collect();
            zonal_worst = zonal_worst.min(vector_correlation(&w, (&zu, &zv), (&uo, &vo)).unwrap());
        }
        eprintln!(
            "{n}: the wind of the observed pressure scores {worst:.3}, the zonal means of the \
             observed wind {zonal_worst:.3}"
        );
        assert!(zonal_worst > 0.7);
    }
}

/// The checks of the currents at a fine grid compare the means over the
/// cells of 64, so a model that equals the reference of 64 scores close to
/// a perfect score at each finer grid.
#[test]
fn the_currents_of_64_score_the_current_checks_of_a_fine_grid() {
    let coarse = reference(64).unwrap();
    let (e64, n64) = (
        year(&coarse, "current_east"),
        year(&coarse, "current_north"),
    );
    for n in [128, 256] {
        let Some(r) = reference(n) else {
            continue;
        };
        let grid = Grid::new(n);
        let spread = |v: &[f64]| -> Vec<f64> {
            (0..grid.len())
                .map(|i| {
                    let (f, x, y) = grid.face_xy(i);
                    let k = n / 64;
                    v[f * 64 * 64 + (y / k) * 64 + x / k]
                })
                .collect()
        };
        let (se, sn) = (spread(&e64), spread(&n64));
        let fields = [
            (Output::WindEast, field_of(n, |m| plane(&r, "wind_east", m))),
            (
                Output::WindNorth,
                field_of(n, |m| plane(&r, "wind_north", m)),
            ),
            (Output::CurrentEast, field_of(n, |_| se.clone())),
            (Output::CurrentNorth, field_of(n, |_| sn.clone())),
        ];
        let land: Vec<bool> = r.kind.iter().map(|&k| k == Kind::Land).collect();
        let height = vec![0.0; grid.len()];
        let run = RunMeans {
            grid: &grid,
            land: &land,
            height_m: &height,
            fields: fields.iter().map(|(o, f)| (*o, f)).collect(),
            radius_m: 6.371e6,
            fine: None,
            finished: None,
        };
        let checks = checks(&run, &r).unwrap();
        let pattern = value(&checks, "current_pattern");
        eprintln!("{n}: the currents of 64 score {pattern:.3}");
        assert!(pattern > 0.95, "{n}: {pattern}");
    }
}
