//! The largest vertical Courant number of the core at each interface, for each
//! month of three months at grid 64, on the Earth and on two other pressures.
//! The limit of centred advection with the third order Adams-Bashforth step
//! is 0.723 (the stability on the imaginary axis). Run with
//! `cargo test --release -p isotherm-sim --test courant_manual -- --ignored --nocapture`.

use isotherm_sim::Model;
use isotherm_world::Planet;

const LIMIT: f64 = 0.723;

fn run(name: &str, edit: impl FnOnce(&mut Planet)) {
    let mut world = isotherm_import::earth().unwrap();
    edit(&mut world.planet);
    let mut model = Model::new_core(&world, 64);
    model.atmosphere_mut().core.track_courant = true;
    let mut month = model.as_core().unwrap().month();
    for m in 0..3 {
        model.atmosphere_mut().core.reset_courant();
        while model.as_core().unwrap().month() == month {
            model.step();
        }
        month = model.as_core().unwrap().month();
        let c = model.atmosphere().core.courant.clone();
        let (top, top_v) = (1, c.vertical[1]);
        let (kmax, vmax) = c
            .vertical
            .iter()
            .enumerate()
            .fold((0, 0.0), |b, (k, &v)| if v > b.1 { (k, v) } else { b });
        println!(
            "{name} month {m}: dt {:.0} s, top interface (k={top}) {top_v:.3}, max {vmax:.3} at k={kmax}, horizontal {:.3}, over limit: {}",
            c.dt,
            c.horizontal,
            vmax > LIMIT,
        );
        println!(
            "  all: {}",
            c.vertical
                .iter()
                .map(|v| format!("{v:.2}"))
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
}

#[test]
#[ignore = "manual: prints the vertical Courant numbers of the core"]
fn manual_courant_earth() {
    run("Earth", |_| {});
}

#[test]
#[ignore = "manual: prints the vertical Courant numbers of the core"]
fn manual_courant_0_1_bar() {
    run("0.1 bar", |p| p.atmosphere.surface_pressure_pa = 1.0e4);
}

#[test]
#[ignore = "manual: prints the vertical Courant numbers of the core"]
fn manual_courant_10_bar() {
    run("10 bar", |p| p.atmosphere.surface_pressure_pa = 1.0e6);
}
