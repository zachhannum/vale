//! The surface energy budget of the sea ice and of the open sea from the
//! warm state `DIAG_WARM`, by month, for `DIAG_MONTHS` months (12): the
//! Arctic pack north of 75°N, the Antarctic pack between 55°S and 78°S, and
//! the open sea between 20°S and 20°N. Each value is the mean of the cells
//! over the steps of the month, weighted by area. The fluxes are positive
//! into the surface, except the sensible and the latent heat, which are
//! positive into the air.
#![allow(clippy::needless_range_loop)]

use isotherm_sim::atmos::BANDS;
use isotherm_sim::coupling::cell_tiles;
use isotherm_sim::{Model, STEPS_PER_MONTH};

const SIGMA: f64 = 5.670_374e-8;
const CP: f64 = 1004.0;
const LV: f64 = 2.5e6;

/// The names of the values of a region.
const NAMES: [&str; 17] = [
    "A", "h_m", "snow_m", "Ts", "Tref", "T2", "SW", "LWdn", "LWup", "H", "LE", "cond", "ex", "w2",
    "wind", "Hlead", "SST",
];

fn qsat(t: f64, ps: f64) -> f64 {
    let c = t - 273.15;
    let es = if t < 273.15 {
        611.2 * (22.46 * c / (c + 272.62)).exp()
    } else {
        611.2 * (17.62 * c / (c + 243.12)).exp()
    };
    0.622 * es / ps
}

#[test]
#[ignore = "manual: warm state"]
fn manual_warm_polar_budget() {
    let path = std::env::var("DIAG_WARM").expect("DIAG_WARM");
    let state = isotherm_store::load_warm_state(std::path::Path::new(&path))
        .unwrap()
        .expect("a warm state");
    let world = isotherm_import::earth().unwrap();
    let mut model = Model::restore_with_core(&world, state, None).unwrap();
    let months: usize = std::env::var("DIAG_MONTHS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(12);
    let regions = ["arctic pack", "antarctic pack", "tropical sea"];
    let mut t2 = vec![0.0; model.as_core().unwrap().grid().len()];
    for month in 0..months {
        let mut acc = [[0.0_f64; NAMES.len() + 1]; 3];
        for _ in 0..STEPS_PER_MONTH {
            model.step();
            let m = model.as_core().unwrap();
            m.surface_temperature_c(&mut t2);
            let (grid, setup, st, ca) = (m.grid(), m.setup(), m.state(), m.cell_air());
            let land = m.land();
            for i in 0..grid.len() {
                if land[i] {
                    continue;
                }
                let lat = grid.center(i)[2].asin().to_degrees();
                let a = st.ice_fraction[i];
                let r = if lat >= 75.0 && a > 0.5 {
                    0
                } else if (-78.0..=-55.0).contains(&lat) && a > 0.5 {
                    1
                } else if lat.abs() <= 20.0 && a == 0.0 {
                    2
                } else {
                    continue;
                };
                let tiles = cell_tiles(setup, st, m.water(), i);
                let t = if r == 2 { 1 } else { 2 };
                let tile = &tiles[t];
                let ts = tile.t_s;
                let mut sw = 0.0;
                for b in 0..BANDS {
                    let (al, ru) = (tile.albedo[b], ca.r_up[i][b]);
                    sw += ca.sw_dn[i][b] * (1.0 - al) / (1.0 - al * ru);
                }
                let ex = ca.exchange[i][t];
                let h = ex * CP * (ts - ca.t_ref[i]);
                let le = LV * ex * tile.wetness * (qsat(ts, ca.ps[i]) - ca.qa[i]);
                let tf = setup.params.freezing_k;
                let cond = if r == 2 {
                    0.0
                } else {
                    tile.conductance * (tf - ts)
                };
                let w = ca.wind[i];
                let wind = (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt();
                let hlead = ca.exchange[i][1] * CP * (tf - ca.t_ref[i]);
                let snow = if r == 2 {
                    0.0
                } else {
                    st.snow[i * 4] / setup.params.snow_density
                };
                let v = [
                    a,
                    st.ice[i] / a.max(1e-3),
                    snow,
                    ts,
                    ca.t_ref[i],
                    t2[i] + 273.15,
                    sw,
                    ca.lw_dn[i],
                    SIGMA * ts.powi(4),
                    h,
                    le,
                    cond,
                    ex,
                    ca.weight_2m[i][t],
                    wind,
                    hlead,
                    st.temperature[i],
                ];
                let area = grid.area(i);
                for (s, x) in acc[r].iter_mut().zip(v) {
                    *s += area * x;
                }
                acc[r][NAMES.len()] += area;
            }
        }
        println!("month {}", month + 1);
        println!("  {:15} {}", "", NAMES.map(|n| format!("{n:>7}")).join(""));
        for (r, name) in regions.iter().enumerate() {
            let w = acc[r][NAMES.len()].max(1e-30);
            let row: Vec<String> = acc[r][..NAMES.len()]
                .iter()
                .enumerate()
                .map(|(j, s)| {
                    let x = s / w;
                    match j {
                        0..=2 | 12 | 13 => format!("{x:7.3}"),
                        _ => format!("{x:7.1}"),
                    }
                })
                .collect();
            println!("  {name:15} {}", row.join(""));
        }
    }
}
