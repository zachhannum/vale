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

/// The corrected operators with their definitions, term by term.
#[test]
fn the_corrected_operators_match_their_definitions() {
    use isotherm_sim::dycore::horizontal::{
        cells_to_midpoints, covariant_to_cells, covariant_to_cells_corrected, edge_winds,
    };
    let grid = Grid::new(8);
    let mesh = Mesh::new(&grid);
    let (n, ne) = (mesh.cells, mesh.edges);
    let u: Vec<f64> = (0..ne).map(|e| (e as f64 * 0.37).sin() + 0.3).collect();
    // The vectors: two corrections from the least-squares vectors.
    let mut want = vec![[0.0; 3]; n];
    covariant_to_cells(&mesh, &u, &mut want);
    for _ in 0..2 {
        let last = want.clone();
        for i in 0..n {
            let nb = mesh.cell_nbr[i].map(|q| sub(last[q as usize], last[i]));
            let mut v = [0.0; 3];
            for k in 0..4 {
                let e = mesh.cell_edges[i][k] as usize;
                let mut jd = [0.0; 3];
                for q in 0..4 {
                    jd = add(jd, scale(nb[q], mesh.corr[i][k][q]));
                }
                v = add(v, scale(mesh.rec_cov[i][k], u[e] - dot(mesh.edge_t[e], jd)));
            }
            want[i] = v;
        }
    }
    let (mut got, mut tmp) = (vec![[0.0; 3]; n], vec![[0.0; 3]; n]);
    covariant_to_cells_corrected(&mesh, &u, &mut got, &mut tmp);
    for i in 0..n {
        for c in 0..3 {
            assert!((got[i][c] - want[i][c]).abs() < 1e-12, "vector {i}");
        }
    }
    // The normal wind and the moved wind at the edges.
    let (mut un, mut moved) = (vec![0.0; ne], vec![0.0; ne]);
    edge_winds(&mesh, &u, &got, &mut un, &mut moved);
    for e in 0..ne {
        let mut along = 0.0;
        let mut jd = [0.0; 3];
        for side in 0..2 {
            let c = mesh.edge_cells[e][side] as usize;
            let w = mesh.corr[c][mesh.edge_slots[e][side] as usize];
            let mut vm = got[c];
            for q in 0..4 {
                let d = sub(got[mesh.cell_nbr[c][q] as usize], got[c]);
                vm = add(vm, scale(d, w[q]));
                jd = add(jd, scale(d, mesh.shift[e][side][q]));
            }
            along += 0.5 * dot(vm, mesh.edge_s[e]);
        }
        let un_want = (u[e] - mesh.ts[e] * along) / mesh.tn[e];
        let moved_want = u[e] + dot(mesh.edge_t[e], jd);
        assert!((un[e] - un_want).abs() < 1e-12, "normal wind {e}");
        assert!((moved[e] - moved_want).abs() < 1e-12, "moved wind {e}");
    }
    // A field at the midpoints.
    let f: Vec<f64> = (0..n).map(|i| (i as f64 * 0.11).cos()).collect();
    let mut mid = vec![0.0; ne];
    cells_to_midpoints(&mesh, &f, &mut mid);
    for e in 0..ne {
        let mut want = 0.0;
        for side in 0..2 {
            let i = mesh.edge_cells[e][side] as usize;
            let w = mesh.corr[i][mesh.edge_slots[e][side] as usize];
            let mut x = f[i];
            for q in 0..4 {
                x += w[q] * (f[mesh.cell_nbr[i][q] as usize] - f[i]);
            }
            want += 0.5 * x;
        }
        assert!((mid[e] - want).abs() < 1e-12, "midpoint {e}");
    }
}

/// The weights of the vorticity term are antisymmetric in the inner
/// product `Σ l d`, and their first moment is at most about a seventh of
/// the distance, at the corners of the cube, and falls with the size
/// elsewhere.
#[test]
fn the_vorticity_weights_are_antisymmetric_with_a_small_first_moment() {
    let mut last = f64::INFINITY;
    for n in [8, 16, 32] {
        let mesh = Mesh::new(&Grid::new(n));
        let ld = |e: usize| mesh.edge_len[e] * mesh.edge_dist[e];
        for e in 0..mesh.edges {
            for (j, &e2) in mesh.cor_edges[e].iter().enumerate() {
                let e2 = e2 as usize;
                let k = mesh.cor_edges[e2]
                    .iter()
                    .position(|&o| o as usize == e)
                    .unwrap();
                let (a, b) = (ld(e) * mesh.cor_w[e][j], ld(e2) * mesh.cor_w[e2][k]);
                assert!((a + b).abs() < 1e-12 * ld(e), "{e} {e2}: {a} {b}");
            }
        }
        let m = mesh.coriolis_moment();
        let max = m.iter().cloned().fold(0.0, f64::max);
        let rms = (m.iter().map(|x| x * x).sum::<f64>() / m.len() as f64).sqrt();
        println!("cs{n}: first moment max {max:.3}, rms {rms:.4}");
        assert!(max < 0.15, "max {max}");
        assert!(rms < 0.8 * last, "rms {rms} after {last}");
        last = rms;
    }
}
