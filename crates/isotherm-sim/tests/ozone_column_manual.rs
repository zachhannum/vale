//! Manual: single columns at rest run to radiative-convective equilibrium.

use isotherm_sim::atmos::boundary;
use isotherm_sim::atmos::{
    Cache, ColumnIn, ColumnOut, ColumnState, Physics, Scratch, TILES, Tile, step_column,
};
use isotherm_sim::daily_mean_insolation;
use isotherm_sim::model::saturation;

const ETA: [f64; 17] = [
    0.0, 0.01, 0.03, 0.06, 0.10, 0.15, 0.21, 0.28, 0.36, 0.45, 0.55, 0.65, 0.74, 0.82, 0.89, 0.95,
    1.0,
];

fn run(name: &str, lat_deg: f64, decl_deg: f64, days: usize) {
    let phys = Physics::earth();
    let ps = 101_325.0;
    let p_half: Vec<f64> = ETA.iter().map(|e| e * ps).collect();
    let p_full: Vec<f64> = (0..16).map(|k| 0.5 * (p_half[k] + p_half[k + 1])).collect();
    let s = daily_mean_insolation(1361.0, lat_deg.to_radians(), decl_deg.to_radians());
    let v = isotherm_world::black_body_fraction(isotherm_world::VISIBLE_EDGE_M, 5772.0);
    let ts = 288.0 + 12.0 * (s / 340.0 - 1.0).clamp(-1.0, 1.0);
    let mut t: Vec<f64> = p_full
        .iter()
        .map(|p| (ts * (p / ps).powf(0.19)).max(215.0))
        .collect();
    let mut q: Vec<f64> = (0..16)
        .map(|k| 0.6 * saturation(t[k], p_full[k]).0)
        .collect();
    let (mut u, mut vv) = (vec![0.0; 16], vec![0.0; 16]);
    let mut tl = [Tile::EMPTY; TILES];
    tl[0] = Tile {
        share: 1.0,
        t_s: ts,
        wetness: 1.0,
        z0: 3.21e-5,
        albedo: [0.06, 0.06],
        capacity: 2.0e8,
        conductance: 0.0,
        t_deep: ts,
    };
    let mut cache = Cache::new(16);
    let mut scratch = Scratch::new(16);
    let mut out = ColumnOut::default();
    let dt = 1200.0;
    let per_day = (86_400.0 / dt) as usize;
    let mut t0_prev = t[0];
    for day in 0..days {
        for step in 0..per_day {
            let x = ColumnIn {
                phys: &phys,
                p_half: &p_half,
                p_full: &p_full,
                phi_s: 0.0,
                oro_a1: boundary::tofd_a1_from_sd(0.0),
                insolation: [s * v, s * (1.0 - v)],
                dry_tau: 0.276,
                dt,
                update_radiation: step % 9 == 0,
            };
            let mut st = ColumnState {
                t: &mut t,
                q: &mut q,
                u: &mut u,
                v: &mut vv,
                tiles: &mut tl,
            };
            step_column(&x, &mut st, &mut cache, &mut scratch, &mut out);
        }
        if day + 10 == days {
            t0_prev = t[0];
        }
    }
    let d = 86_400.0;
    println!(
        "{name}: S {s:.0} W/m2, ground {:.1} K, T top4 {:.1} {:.1} {:.1} {:.1}, T0 trend {:.3} K/day, \
         lw0 {:.2} sw0 {:.2} net0 {:.2} K/day, olr {:.1} sw_air {:.1}",
        tl[0].t_s,
        t[0],
        t[1],
        t[2],
        t[3],
        (t[0] - t0_prev) / 10.0,
        cache.lw_heating[0] * d,
        cache.sw_heating[0] * d,
        (cache.lw_heating[0] + cache.sw_heating[0]) * d,
        out.olr,
        out.sw_air
    );
}

#[test]
#[ignore = "manual"]
fn manual_radiative_convective_equilibrium() {
    let days: usize = std::env::var("DAYS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(250);
    run("equator", 0.0, 0.0, days);
    run("45N equinox", 45.0, 0.0, days);
    run("summer pole", 90.0, 23.44, days);
}
