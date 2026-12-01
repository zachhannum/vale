//! The mesh of the C-grid: areas, counts, the mimetic identity of the curl,
//! and the least-squares reconstruction.
#![allow(clippy::needless_range_loop)]

use std::f64::consts::PI;

use isotherm_sim::Grid;
use isotherm_sim::dycore::Mesh;
use isotherm_sim::grid::{add, cross, dot, scale, sub};

#[test]
fn the_areas_add_up_to_the_sphere() {
    for n in [4, 16, 32] {
        let grid = Grid::new(n);
        let mesh = Mesh::new(&grid);
        let cells: f64 = mesh.cell_area.iter().sum();
        let duals: f64 = mesh.vert_area.iter().sum();
        assert!((cells - 4.0 * PI).abs() < 1e-12, "{n}: cells {cells}");
        assert!((duals - 4.0 * PI).abs() < 1e-12, "{n}: duals {duals}");
        // The kite weights of each vertex add up to 1.
        for v in 0..mesh.vertices {
            let total: f64 = mesh.vert_weight[v].iter().sum();
            assert!((total - 1.0).abs() < 1e-14);
        }
    }
}

#[test]
fn the_counts_follow_euler_and_eight_vertices_have_three_cells() {
    for n in [4, 16, 32] {
        let mesh = Mesh::new(&Grid::new(n));
        assert_eq!(mesh.cells, 6 * n * n);
        assert_eq!(mesh.edges, 12 * n * n);
        assert_eq!(mesh.vertices, 6 * n * n + 2);
        let mut threes = 0;
        for v in 0..mesh.vertices {
            let edges = mesh.vert_sign[v].iter().filter(|&&s| s != 0.0).count();
            let cells = mesh.vert_weight[v].iter().filter(|&&w| w > 0.0).count();
            assert_eq!(edges, cells, "vertex {v}");
            assert!(cells == 3 || cells == 4, "vertex {v} has {cells} cells");
            threes += usize::from(cells == 3);
        }
        assert_eq!(threes, 8, "n = {n}");
    }
}

#[test]
fn the_curl_of_a_covariant_gradient_is_zero() {
    let grid = Grid::new(16);
    let mesh = Mesh::new(&grid);
    let g: Vec<f64> = (0..mesh.cells)
        .map(|i| {
            let [x, y, z] = mesh.cell_center[i];
            (3.0 * x).sin() + y * z + (2.0 * z).cos()
        })
        .collect();
    let scale_g = g.iter().fold(0.0_f64, |m, x| m.max(x.abs()));
    let u: Vec<f64> = (0..mesh.edges)
        .map(|e| {
            let [c1, c2] = mesh.edge_cells[e];
            (g[c2 as usize] - g[c1 as usize]) / mesh.edge_dist[e]
        })
        .collect();
    let mut worst: f64 = 0.0;
    for v in 0..mesh.vertices {
        let mut sum = 0.0;
        for k in 0..4 {
            let e = mesh.vert_edges[v][k] as usize;
            sum += mesh.vert_sign[v][k] * u[e] * mesh.edge_dist[e];
        }
        worst = worst.max(sum.abs());
    }
    assert!(worst < 1e-13 * scale_g, "curl {worst}");
}

#[test]
fn the_reconstruction_is_exact_for_a_constant_tangent_field() {
    let grid = Grid::new(16);
    let mesh = Mesh::new(&grid);
    let w = [0.3, -0.5, 0.8];
    for i in 0..mesh.cells {
        let c = mesh.cell_center[i];
        // The part of the constant field that is tangent at the cell.
        let field = sub(w, scale(c, dot(w, c)));
        for (pass, rec) in [&mesh.rec_cov[i], &mesh.rec_nrm[i]].into_iter().enumerate() {
            let mut v = [0.0; 3];
            for k in 0..4 {
                let e = mesh.cell_edges[i][k] as usize;
                let dir = if pass == 0 {
                    mesh.edge_t[e]
                } else {
                    mesh.edge_n[e]
                };
                v = add(v, scale(rec[k], dot(dir, field)));
            }
            let err = sub(v, field);
            assert!(dot(err, err).sqrt() < 1e-12, "cell {i}: {err:?}");
        }
        // The same through the matrices and the basis.
        let [e1, e2] = mesh.basis[i];
        let mut a = [0.0; 2];
        for k in 0..4 {
            let e = mesh.cell_edges[i][k] as usize;
            let u = dot(mesh.edge_t[e], field);
            a[0] += mesh.p_cov[i][0][k] * u;
            a[1] += mesh.p_cov[i][1][k] * u;
        }
        assert!((a[0] - dot(field, e1)).abs() < 1e-12);
        assert!((a[1] - dot(field, e2)).abs() < 1e-12);
    }
}

#[test]
fn the_edge_frame_is_consistent() {
    let mesh = Mesh::new(&Grid::new(16));
    let mut max_ts: f64 = 0.0;
    for e in 0..mesh.edges {
        let [c1, c2] = mesh.edge_cells[e];
        assert!(c1 < c2);
        let (x1, x2) = (mesh.cell_center[c1 as usize], mesh.cell_center[c2 as usize]);
        assert!(dot(mesh.edge_n[e], sub(x2, x1)) > 0.0);
        let s = cross(mesh.edge_mid[e], mesh.edge_n[e]);
        assert!(dot(s, mesh.edge_s[e]) > 1.0 - 1e-14);
        assert!(mesh.tn[e] > 0.7);
        max_ts = max_ts.max(mesh.ts[e].abs());
        // Each cell holds its edges with the sign of its side.
        for (cell, sign) in [(c1, 1.0), (c2, -1.0)] {
            let k = mesh.cell_edges[cell as usize]
                .iter()
                .position(|&x| x as usize == e)
                .expect("the cell holds the edge");
            assert_eq!(mesh.cell_sign[cell as usize][k], sign);
        }
    }
    assert!(max_ts < 0.5);
}

#[test]
fn the_tangent_leans_by_at_most_the_known_amount() {
    // The largest |t · s| at n = 32. The prototype gives 0.463.
    let mesh = Mesh::new(&Grid::new(32));
    let max_ts = mesh.ts.iter().fold(0.0_f64, |m, x| m.max(x.abs()));
    println!("max |ts| at n = 32: {max_ts:.4}");
    assert!((max_ts - 0.463).abs() < 0.001, "{max_ts}");
}
