// Scratch evidence for 2f2, not committed.
use isotherm_sim::grid::{add, cross, dot, scale, sub};
use isotherm_sim::preview::PreviewModel;
use isotherm_sim::solver::Solver;
use isotherm_sim::{Grid, Vector};

fn grad(grid: &Grid, x: &[f64], i: usize) -> Vector {
    let mut g = [0.0; 3];
    for (e, w) in grid.edges(i).iter().zip(grid.lsq(i)) {
        g = add(g, scale(*w, x[e.neighbor as usize] - x[i]));
    }
    g
}

#[test]
#[ignore]
fn scratch_psi() {
    let world = isotherm_import::earth().unwrap();
    let mut m = PreviewModel::new(&world, 32);
    for (label, steps) in [("Jan", 360 + 15), ("Jul", 180)] {
        m.run(steps);
        let air = m.air();
        let g = air.dynamics_grid().clone();
        let r = m.setup().radius_m;
        let (wind, _) = air.mode_fields();
        let eta = air.eta();
        let land = air.land_share();
        let n = g.len();
        // Vorticity from the circulation around each cell.
        let mut zeta = vec![0.0; n];
        for i in 0..n {
            let mut c = 0.0;
            for e in g.edges(i) {
                let v = scale(add(wind[i], wind[e.neighbor as usize]), 0.5);
                // Counterclockwise tangent seen from outside: r × n.
                let mid = g.center(i);
                let t = cross(mid, e.normal);
                c += dot(v, t) * e.length * r;
            }
            zeta[i] = c / (g.area(i) * r * r);
        }
        let mean: f64 =
            (0..n).map(|i| zeta[i] * g.area(i)).sum::<f64>() / (4.0 * std::f64::consts::PI);
        zeta.iter_mut().for_each(|z| *z -= mean);
        // ∇²ψ = ζ: (d - c L) ψ = -ζ with c = 1/r².
        let mut solver = Solver::new(&g);
        let diag = vec![1e-14; n];
        let ones = vec![1.0; n];
        let b: Vec<f64> = zeta.iter().map(|z| -z).collect();
        let mut psi = vec![0.0; n];
        let (res, it) =
            solver.solve_gmres(&g, &diag, 1.0 / (r * r), &ones, &b, &mut psi, 1e-10, 2000);
        let omega = 7.292e-5;
        let up = 1.0 / (40.0 * 86400.0);
        let sea = 1.0 / (2.0 * 86400.0);
        let psib: Vec<f64> = (0..n)
            .map(|i| {
                let eps = 0.5 * (sea * (1.0 + land[i]) + up);
                let f = 2.0 * omega * g.center(i)[2];
                f / (eps * eps + f * f) * eta[i]
            })
            .collect();
        let rot =
            |x: &[f64], i: usize| -> Vector { scale(cross(g.center(i), grad(&g, x, i)), 1.0 / r) };
        // Best scale of psib against psi rotational wind, by band.
        for (lo, hi) in [(0.0, 10.0), (10.0, 25.0), (25.0, 90.0), (0.0, 90.0)] {
            let (mut ab, mut bb, mut aa, mut ww) = (0.0, 0.0, 0.0, 0.0);
            let mut cells = vec![];
            for i in 0..n {
                let lat = g.lat_lon(i).0.to_degrees().abs();
                if lat < lo || lat >= hi {
                    continue;
                }
                let a = rot(&psi, i);
                let bv = rot(&psib, i);
                let w = g.area(i);
                ab += w * dot(a, bv);
                bb += w * dot(bv, bv);
                aa += w * dot(a, a);
                ww += w * dot(wind[i], wind[i]);
                cells.push(i);
            }
            let k = ab / bb;
            let mut err = 0.0;
            for &i in &cells {
                let d = sub(rot(&psi, i), scale(rot(&psib, i), k));
                err += g.area(i) * dot(d, d);
            }
            println!(
                "{label} lat {lo}-{hi}: corr {:.3}, rms err/rms rot {:.3}, rot KE share of wind_d {:.3}, scale {:.3e}",
                ab / (aa * bb).sqrt(),
                (err / aa).sqrt(),
                aa / ww,
                k
            );
        }
        println!("{label} poisson res {res:.1e} it {it}");
    }
}
