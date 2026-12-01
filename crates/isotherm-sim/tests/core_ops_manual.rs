//! The time of the operators of the core on one level at cs32. Run with
//! `cargo test --release -p isotherm-sim --test core_ops_manual -- --ignored --nocapture`.

use std::time::Instant;

use isotherm_sim::Grid;
use isotherm_sim::dycore::Mesh;
use isotherm_sim::dycore::horizontal::{
    Work, cells_to_midpoints, covariant_to_cells, covariant_to_cells_corrected, divergence,
    gradient, normal_wind, normal_wind_at_midpoints, vorticity, vorticity_on_geodesics,
};
use isotherm_sim::dycore::step::{laplacian, rot_weights, vector_parts};

fn time(name: &str, mut f: impl FnMut()) {
    for _ in 0..20 {
        f();
    }
    let mut best = f64::INFINITY;
    for _ in 0..7 {
        let t = Instant::now();
        for _ in 0..100 {
            f();
        }
        best = best.min(t.elapsed().as_secs_f64() / 100.0);
    }
    println!("{name}: {:.1} us", best * 1e6);
}

#[test]
#[ignore = "manual"]
fn manual_operators() {
    let grid = Grid::new(32);
    let mesh = Mesh::new(&grid);
    let a = 6.37e6;
    let (n, ne, nv) = (mesh.cells, mesh.edges, mesh.vertices);
    let u: Vec<f64> = (0..ne).map(|e| (e as f64 * 0.37).sin()).collect();
    let mut v = vec![[0.0; 3]; n];
    let mut un = vec![0.0; ne];
    let mut dc = vec![0.0; n];
    let mut z = vec![0.0; nv];
    let (mut e0, mut e1) = (vec![0.0; ne], vec![0.0; ne]);
    let mut lap = vec![0.0; n];
    let vs = rot_weights(&mesh);
    let t_pre: Vec<f64> = (0..n).map(|i| (i as f64 * 0.11).cos()).collect();
    let t: Vec<f64> = (0..n).map(|i| (i as f64 * 0.11).cos()).collect();
    time("covariant_to_cells", || {
        covariant_to_cells(&mesh, &u, &mut v)
    });
    let mut tmp = vec![[0.0; 3]; n];
    let mut mid = vec![0.0; ne];
    time("covariant_to_cells_corrected", || {
        covariant_to_cells_corrected(&mesh, &u, &mut v, &mut tmp)
    });
    time("normal_wind_at_midpoints", || {
        normal_wind_at_midpoints(&mesh, &u, &v, &mut un)
    });
    time("cells_to_midpoints", || {
        cells_to_midpoints(&mesh, &t_pre, &mut mid)
    });
    time("vorticity_on_geodesics", || {
        vorticity_on_geodesics(&mesh, a, &u, &v, &mut e0, &mut z)
    });
    time("normal_wind", || normal_wind(&mesh, &u, &v, &mut un));
    time("divergence", || divergence(&mesh, a, &un, &mut dc));
    time("vorticity", || vorticity(&mesh, a, &u, &mut z));
    time("gradient", || gradient(&mesh, a, &t, &mut e0));
    time("laplacian", || laplacian(&mesh, a, &t, &mut lap));
    time("vector_parts", || {
        vector_parts(
            &mesh, &vs, a, &u, &mut v, &mut un, &mut dc, &mut z, &mut e0, &mut e1,
        )
    });
    let levels = isotherm_sim::dycore::vertical::Levels::plan(16, 1.0e5);
    let ps: Vec<f64> = (0..n)
        .map(|i| 1.0e5 + 100.0 * (i as f64 * 0.01).sin())
        .collect();
    let (mut dp, mut lam) = (vec![0.0; n], vec![0.0; n]);
    time("terms of one level", || {
        for i in 0..n {
            let t = levels.terms(5, ps[i]);
            dp[i] = t.dp;
            lam[i] = t.lam;
        }
    });
    let mut w = Work::new(&mesh);
    let f = vec![1e-4; nv];
    let mass = vec![1e4; n];
    time("diagnose", || w.diagnose(&mesh, a, &f, &mass, &u));
}
