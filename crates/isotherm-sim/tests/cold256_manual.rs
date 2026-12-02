//! Compares the grids 128 and 256 on the core 16 by 15-degree latitude band.
//! `cargo test --release -p isotherm-sim --test cold256_manual -- --ignored --nocapture`

use isotherm_sim::grid::dot;
use isotherm_sim::{Grid, Model, Params, STEPS_PER_MONTH};

const NB: usize = 12;

fn band(g: &Grid, i: usize) -> usize {
    let (lat, _) = g.lat_lon(i);
    let deg = if lat.abs() <= 3.2 {
        lat.to_degrees()
    } else {
        lat
    };
    (((deg + 90.0) / 15.0) as usize).min(NB - 1)
}

fn bands(g: &Grid, v: impl Fn(usize) -> f64) -> [f64; NB] {
    let mut s = [0.0; NB];
    let mut a = [0.0; NB];
    for i in 0..g.len() {
        let b = band(g, i);
        s[b] += g.area(i) * v(i);
        a[b] += g.area(i);
    }
    std::array::from_fn(|b| s[b] / a[b])
}

fn rows(m: &Model) -> Vec<(String, [f64; NB])> {
    let g = m.grid();
    let ca = m.cell_air();
    let bl = m.blocks();
    let core = m.atmosphere().core_grid();
    let mut out: Vec<(String, [f64; NB])> = Vec::new();
    let t2 = m.air_2m_k();
    out.push(("t2m_C".into(), bands(g, |i| t2[i] - 273.15)));
    let gt = m.ground_temperature_k();
    out.push(("ground_C".into(), bands(g, |i| gt[i] - 273.15)));
    let sl = m.sea_level_temperature_k();
    out.push(("sealevelT_C".into(), bands(g, |i| sl[i] - 273.15)));
    let ic = m.ice_fraction();
    out.push(("ice_frac".into(), bands(g, |i| ic[i])));
    let im = m.ice_m();
    out.push(("ice_m".into(), bands(g, |i| im[i])));
    let sn = m.snow_kg();
    let nsn = sn.len() / g.len().max(1);
    out.push(("snow_kg(b0)".into(), bands(g, |i| sn[i * nsn.max(1)])));
    let af = m.air_flux();
    out.push(("air_flux".into(), bands(g, |i| af[i])));
    let ev = m.evaporation();
    out.push(("evap_mm_d".into(), bands(g, |i| ev[i] * 86400.0)));
    out.push(("air_ta_C".into(), bands(g, |i| ca.ta[i] - 273.15)));
    out.push(("air_qa_g/kg".into(), bands(g, |i| ca.qa[i] * 1e3)));
    out.push(("air_rh".into(), bands(g, |i| ca.rh[i])));
    out.push(("lw_dn".into(), bands(g, |i| ca.lw_dn[i])));
    out.push(("sw_dn_vis".into(), bands(g, |i| ca.sw_dn[i][0])));
    out.push(("sw_dn_ir".into(), bands(g, |i| ca.sw_dn[i][1])));
    out.push((
        "wind10".into(),
        bands(g, |i| dot(ca.wind[i], ca.wind[i]).sqrt()),
    ));
    out.push((
        "exchange".into(),
        bands(g, |i| ca.exchange[i].iter().sum::<f64>()),
    ));
    out.push(("cloud".into(), bands(g, |i| ca.cloud[i])));
    out.push(("precip".into(), bands(g, |i| ca.precip[i] * 86400.0)));
    // core grid block means
    for (t, name) in ["land", "water", "ice"].iter().enumerate() {
        out.push((
            format!("blk_share_{name}"),
            bands(core, |c| bl.share[c * 3 + t]),
        ));
        out.push((
            format!("blk_ts_{name}"),
            bands(core, |c| {
                if bl.share[c * 3 + t] > 0.0 {
                    bl.ts[c * 3 + t] - 273.15
                } else {
                    0.0
                }
            }),
        ));
        out.push((
            format!("blk_alb_vis_{name}"),
            bands(core, |c| bl.albedo[(c * 3 + t) * 2]),
        ));
    }
    let cm = m.atmosphere().means();
    let tw =
        |c: usize, v: &[f64]| -> f64 { (0..3).map(|t| bl.share[c * 3 + t] * v[c * 3 + t]).sum() };
    out.push(("core_ta_C".into(), bands(core, |c| cm.ta[c] - 273.15)));
    out.push(("core_speed".into(), bands(core, |c| cm.speed[c])));
    out.push((
        "core_wind10".into(),
        bands(core, |c| {
            let w = [cm.wind10[3 * c], cm.wind10[3 * c + 1], cm.wind10[3 * c + 2]];
            dot(w, w).sqrt()
        }),
    ));
    out.push(("core_exchange".into(), bands(core, |c| tw(c, &cm.exchange))));
    out.push(("core_sensible".into(), bands(core, |c| tw(c, &cm.sensible))));
    out.push(("core_latent".into(), bands(core, |c| tw(c, &cm.latent))));
    out.push(("core_lw_net".into(), bands(core, |c| tw(c, &cm.lw_net))));
    out.push(("core_lw_down".into(), bands(core, |c| cm.lw_down[c])));
    out.push(("core_sw_vis".into(), bands(core, |c| cm.sw_down[c * 2])));
    out.push(("core_cloud".into(), bands(core, |c| cm.cloud[c])));
    let oa = m.atmosphere().oro_a1();
    out.push((
        "core_log10_oro_a1".into(),
        bands(core, |c| oa[c].max(1e-30).log10()),
    ));
    out.push((
        "blk_insol_vis".into(),
        bands(core, |c| bl.insolation[c * 2]),
    ));
    out.push((
        "blk_insol_ir".into(),
        bands(core, |c| bl.insolation[c * 2 + 1]),
    ));
    out
}

fn dump(label: &str, a: &Model, b: &Model) {
    let ra = rows(a);
    let rb = rows(b);
    println!("== {label}");
    for ((name, va), (_, vb)) in ra.iter().zip(rb.iter()) {
        let f = |v: &[f64; NB]| {
            v.iter()
                .map(|x| format!("{x:8.2}"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        println!("{name:16} 128: {}", f(va));
        println!("{:16} 256: {}", "", f(vb));
    }
}

#[test]
#[ignore = "manual: compares the grids 128 and 256 on the core 16 by latitude band"]
fn manual_cold256_bands() {
    let world = isotherm_import::earth().unwrap();
    let mut a = Model::with_core(&world, 128, Params::earth(), 16);
    let mut b = Model::with_core(&world, 256, Params::earth(), 16);
    dump("start (after setup)", &a, &b);
    let mut done = 0u32;
    for &t in &[1u32, 5, STEPS_PER_MONTH] {
        while done < t {
            a.step();
            b.step();
            done += 1;
        }
        dump(&format!("after {done} steps"), &a, &b);
    }
}
