//! The 3D core: the levels, the semi-implicit matrix, and the steps of the
//! dry atmosphere. The speeds are those of `simatrix.py` of the prototype.

use isotherm_sim::Grid;
use isotherm_sim::dycore::implicit::Implicit;
use isotherm_sim::dycore::step::{Core, Params};
use isotherm_sim::dycore::vertical::{KAPPA, Levels, R, pressure_force};
use isotherm_sim::grid::{cross, dot};

const P0: f64 = 1.0e5;
const DAY: f64 = 86400.0;

#[test]
fn the_gravity_speeds_of_the_modes_match_the_prototype() {
    // The first five speeds of `simatrix.py`, at T_r = 300 K.
    let cases: [(&str, Levels, [f64; 5]); 3] = [
        (
            "hs20",
            Levels::equal_sigma(20, P0),
            [341.0, 181.0, 97.0, 60.0, 42.0],
        ),
        (
            "plan16",
            Levels::plan(16, P0),
            [344.0, 214.0, 130.0, 85.0, 59.0],
        ),
        (
            "plan12",
            Levels::plan(12, P0),
            [343.0, 205.0, 120.0, 76.0, 51.0],
        ),
    ];
    let lamb = (R * 300.0 / (1.0 - KAPPA)).sqrt();
    for (name, levels, reference) in cases {
        let imp = Implicit::new(&levels, 300.0);
        let c = imp.speeds();
        println!(
            "{name}: {:?}, asymmetry {:.1e}, Lamb {lamb:.1}",
            &c[..5],
            imp.asymmetry
        );
        for (m, r) in reference.iter().enumerate() {
            assert!(
                (c[m] - r).abs() < 1.0,
                "{name} mode {m}: {} against {r}",
                c[m]
            );
        }
        assert!((c[0] / lamb - 1.0).abs() < 0.02, "{name}: Lamb wave");
        assert!(imp.asymmetry < 1e-12, "{name}: asymmetry {}", imp.asymmetry);
        assert!(c.iter().all(|&c| c > 0.0));
    }
}

fn core(n: usize, levels: Levels, threads: usize) -> Core {
    let grid = Grid::new(n);
    let params = Params {
        threads,
        ..Params::earth()
    };
    let cells = grid.len();
    Core::new(&grid, levels, params, vec![0.0; cells])
}

/// A solid-body wind of 25 m/s about a tilted axis, a bump of the surface
/// pressure, a warm patch, and a moist patch.
fn perturb(c: &mut Core) {
    let axis = [0.3, 0.2, 0.9];
    let nrm = dot(axis, axis).sqrt();
    let axis = axis.map(|x| x / nrm);
    let (n, ne, l) = (c.mesh.cells, c.mesh.edges, c.levels());
    for e in 0..ne {
        let m = c.mesh.edge_mid[e];
        let v = cross(axis, m);
        for k in 0..l {
            let shape = 1.0 - 0.5 * (k as f64 / l as f64);
            c.s.u[k * ne + e] = 25.0 * shape * dot(v, c.mesh.edge_t[e]);
        }
    }
    for i in 0..n {
        let [x, y, z] = c.mesh.cell_center[i];
        c.s.ps[i] = 1.0e5 * (1.0 + 0.01 * (2.0 * x + y * z));
        for k in 0..l {
            let up = 1.0 - k as f64 / l as f64;
            c.s.t[k * n + i] = 280.0 + 10.0 * z * z + 5.0 * (3.0 * y).sin() * up;
            c.s.q[k * n + i] = 0.01 * (1.0 + x) * (k as f64 + 1.0) / l as f64;
        }
    }
}

#[test]
fn a_resting_isothermal_atmosphere_stays_at_rest() {
    let mut c = core(16, Levels::plan(16, P0), 1);
    c.s.t.fill(300.0);
    let dt = 2400.0;
    for s in 0..(30.0 * DAY / dt) as usize {
        c.step(dt);
        if s % 36 == 0 {
            println!("{s}: {:.2e}", c.max_wind());
        }
    }
    let wind = c.max_wind();
    println!("rest: max wind {wind:.2e}");
    assert!(wind < 1e-10, "{wind}");
    let dps = c.s.ps.iter().fold(0.0_f64, |m, p| m.max((p - P0).abs()));
    assert!(dps < 1e-6, "{dps}");
}

#[test]
fn the_sigma_levels_reduce_the_terms_to_the_sigma_form() {
    let levels = Levels::equal_sigma(10, P0);
    let (p1, p2, t) = (0.98e5, 1.01e5, 270.0);
    for k in 0..10 {
        let (a, b) = (levels.terms(k, p1), levels.terms(k, p2));
        let force = pressure_force(t, &a, &b);
        // The top level has α = ln 2 in place of 1 (Simmons and Burridge
        // 1981), so its force is smaller by that factor.
        let top = if k == 0 { std::f64::consts::LN_2 } else { 1.0 };
        let exact = -R * t * top * (p2 - p1) / (0.5 * (p1 + p2));
        assert!(
            (force - exact).abs() < 1e-9 * exact.abs(),
            "level {k}: {force} against {exact}"
        );
        // ω/p has V·∇ps / ps in addition to the divergence terms.
        let w = levels.omega_over_p(k, &a, 0.0, 0.0, 3.0);
        assert!((w - 3.0 / p1).abs() < 1e-14, "level {k}: {w}");
    }
}

#[test]
fn the_hybrid_levels_have_a_positive_mass() {
    for levels in [Levels::plan(12, P0), Levels::plan(16, P0)] {
        let low = levels.minimum_surface_pressure();
        println!("lowest ps {low:.0} Pa");
        assert!(low < 0.25 * P0, "{low}");
        let mut ps = 0.25 * P0;
        while ps < 1.5 * 1.04e5 {
            for k in 0..levels.count() {
                assert!(levels.terms(k, ps).dp > 0.0, "ps {ps} level {k}");
            }
            ps += 500.0;
        }
    }
}

#[test]
fn a_restored_state_gives_the_same_next_step_to_the_bit() {
    let mut c = core(8, Levels::plan(16, P0), 1);
    perturb(&mut c);
    for _ in 0..7 {
        c.step(1800.0);
    }
    let saved = c.save();
    c.step(1800.0);
    let want = c.save();
    let mut d = core(8, Levels::plan(16, P0), 1);
    d.restore(&saved).unwrap();
    d.step(1800.0);
    assert!(d.save() == want, "the step differs");
    assert!(d.restore(&saved[1..]).is_err());
}

#[test]
fn mass_and_a_uniform_tracer_are_kept() {
    let mut c = core(8, Levels::plan(16, P0), 1);
    perturb(&mut c);
    let n = c.mesh.cells;
    c.s.q.fill(0.37);
    let mass = c.mass();
    let ps0 = c.s.ps.clone();
    for _ in 0..40 {
        c.step(1800.0);
    }
    let moved =
        c.s.ps
            .iter()
            .zip(&ps0)
            .fold(0.0_f64, |m, (a, b)| m.max((a - b).abs()));
    assert!(moved > 10.0, "ps moved by {moved}");
    c.flush_tracers();
    let rel = c.mass() / mass - 1.0;
    println!("mass change {rel:.2e}, ps moved by {moved:.1} Pa");
    assert!(rel.abs() < 1e-14, "{rel}");
    let off = c.s.q.iter().fold(0.0_f64, |m, q| m.max((q - 0.37).abs()));
    println!("uniform q off by {off:.2e}");
    assert!(off < 1e-14, "{off}");
    // The tracer mass follows the air.
    let dp = c.dp();
    let expected: f64 = (0..16 * n)
        .map(|x| dp[x] * 0.37 * c.mesh.cell_area[x % n])
        .sum::<f64>()
        * c.params.a.powi(2)
        / c.params.gravity;
    assert!((c.tracer_mass() / expected - 1.0).abs() < 1e-13);
}

#[test]
fn the_tracer_mass_is_kept_for_a_varying_q() {
    let mut c = core(8, Levels::plan(16, P0), 1);
    perturb(&mut c);
    let m0 = c.tracer_mass();
    for _ in 0..40 {
        c.step(1800.0);
    }
    c.flush_tracers();
    let rel = c.tracer_mass() / m0 - 1.0;
    println!("tracer mass change {rel:.2e}");
    assert!(rel.abs() < 1e-12, "{rel}");
    assert!(c.s.q.iter().all(|&q| q >= 0.0));
}

fn core_every(every: usize) -> Core {
    let grid = Grid::new(8);
    let params = Params {
        tracer_every: every,
        ..Params::earth()
    };
    Core::new(&grid, Levels::plan(16, P0), params, vec![0.0; grid.len()])
}

#[test]
fn tracers_that_move_every_few_steps_keep_a_uniform_q_and_the_mass() {
    for every in [2, 3, 4] {
        let mut c = core_every(every);
        perturb(&mut c);
        c.s.q.fill(0.37);
        for _ in 0..41 {
            c.step(1800.0);
        }
        c.flush_tracers();
        let off = c.s.q.iter().fold(0.0_f64, |m, q| m.max((q - 0.37).abs()));
        assert!(off < 1e-13, "every {every}: uniform q off by {off:.2e}");
        let mut v = core_every(every);
        perturb(&mut v);
        let m0 = v.tracer_mass();
        for _ in 0..41 {
            v.step(1800.0);
        }
        v.flush_tracers();
        let rel = v.tracer_mass() / m0 - 1.0;
        assert!(rel.abs() < 1e-12, "every {every}: {rel:.2e}");
        assert!(v.s.q.iter().all(|&q| q >= 0.0));
    }
}

#[test]
fn a_restore_in_the_middle_of_a_tracer_step_gives_the_same_state() {
    let mut c = core_every(3);
    perturb(&mut c);
    for _ in 0..8 {
        c.step(1800.0);
    }
    let saved = c.save();
    for _ in 0..4 {
        c.step(1800.0);
    }
    let mut d = core_every(3);
    d.restore(&saved).unwrap();
    for _ in 0..4 {
        d.step(1800.0);
    }
    assert!(d.save() == c.save(), "the states differ");
}

#[test]
fn the_tracers_do_not_change_the_dry_state() {
    let run = |every: usize| {
        let mut c = core_every(every);
        perturb(&mut c);
        for _ in 0..12 {
            c.step(1800.0);
        }
        (c.s.ps.clone(), c.s.u.clone(), c.s.t.clone())
    };
    assert!(run(1) == run(4));
}

#[test]
fn the_result_does_not_depend_on_the_thread_count() {
    let run = |threads: usize| {
        let mut c = core(8, Levels::plan(16, P0), threads);
        perturb(&mut c);
        for _ in 0..12 {
            c.step(1800.0);
        }
        c.save()
    };
    let one = run(1);
    assert!(one == run(4), "1 and 4 threads differ");
    assert!(one == run(3), "1 and 3 threads differ");
    assert!(one.iter().all(|x| x.is_finite()));
}

#[test]
fn a_perturbed_state_stays_bounded_and_keeps_its_energy() {
    let mut c = core(16, Levels::plan(16, P0), 2);
    perturb(&mut c);
    let e0 = c.energy();
    let dt = 1800.0;
    for _ in 0..(5.0 * DAY / dt) as usize {
        c.step(dt);
    }
    let e1 = c.energy();
    let rel = e1.total / e0.total - 1.0;
    println!(
        "energy change {rel:.2e}, max wind {:.1}, kinetic {:.3e} to {:.3e}, iterations {}",
        c.max_wind(),
        e0.kinetic,
        e1.kinetic,
        c.iterations
    );
    assert!(c.max_wind() < 80.0);
    assert!(rel.abs() < 1e-3, "{rel}");
}

#[test]
fn a_constant_heating_of_the_physics_warms_a_resting_atmosphere() {
    // 1 K/day for 1 day, in steps of 1800 s of the core.
    let mut c = core(8, Levels::plan(16, P0), 2);
    c.s.t.fill(300.0);
    let before = c.s.t.clone();
    let p = c.physics_mut();
    p.t.fill(1.0 / DAY);
    for _ in 0..48 {
        c.step(1800.0);
    }
    let n = c.s.t.len() as f64;
    let mean: f64 = c.s.t.iter().zip(&before).map(|(a, b)| a - b).sum::<f64>() / n;
    assert!((mean - 1.0).abs() < 1e-6, "{mean}");
    // The solves stop at a relative residual of 1e-6.
    assert!(c.max_wind() < 1e-3, "{}", c.max_wind());
    // The tendencies stop with `clear_physics`.
    c.clear_physics();
    let t = c.s.t.clone();
    c.step(1800.0);
    let moved =
        c.s.t
            .iter()
            .zip(&t)
            .fold(0.0_f64, |m, (a, b)| m.max((a - b).abs()));
    assert!(moved < 1e-3 * 1800.0 / DAY, "{moved}");
}
