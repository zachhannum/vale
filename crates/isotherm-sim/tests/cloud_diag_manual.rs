//! Zonal means of the clouds of the coupled Earth (grid 32, core 16) at the
//! end of months 1 to 3: cover by kind and the cloud effects, from a
//! clouds-on and a clouds-off radiation call on the same state.
//! `DIAG_MONTHS` sets the number of months.
//!
//! Reference, by 15 degree band from the south (approximate, read from
//! plots): total cover from ISCCP-H and ERA5 climatologies; the cloud
//! effects from the CERES EBAF annual zonal means (Loeb et al. 2018).
#![allow(clippy::needless_range_loop)]

use isotherm_sim::atmos::atmosphere::LEVELS;
use isotherm_sim::atmos::clouds::{CloudIn, cloud_types, first_tropospheric_level, total_cover};
use isotherm_sim::atmos::{BANDS, TILES, radiation};
use isotherm_sim::{Model, Params, STEPS_PER_MONTH};

const COVER: [f64; 12] = [
    0.65, 0.80, 0.85, 0.75, 0.55, 0.62, 0.62, 0.55, 0.62, 0.72, 0.72, 0.68,
];
const SW: [f64; 12] = [
    -30.0, -60.0, -80.0, -65.0, -40.0, -50.0, -50.0, -40.0, -55.0, -60.0, -35.0, -15.0,
];
const LW: [f64; 12] = [
    15.0, 25.0, 30.0, 27.0, 22.0, 40.0, 40.0, 22.0, 27.0, 28.0, 20.0, 18.0,
];

#[test]
#[ignore = "manual: coupled model at 32"]
fn manual_zonal_clouds() {
    let world = isotherm_import::earth().unwrap();
    let mut model = Model::with_core(&world, 32, Params::earth(), 16);
    let env = |k: &str| std::env::var(k).ok().and_then(|s| s.parse::<f64>().ok());
    {
        let p = &mut model.atmosphere_mut().phys;
        if let Some(v) = env("DIAG_R") {
            p.r_cloud = [v, v];
        }
        if let Some(v) = env("DIAG_A") {
            p.a_cloud = [v, v];
        }
        if let Some(v) = env("DIAG_RHC") {
            p.rh_crit = v;
        }
    }
    let months: usize = std::env::var("DIAG_MONTHS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(3);
    for month in 0..months {
        for _ in 0..STEPS_PER_MONTH {
            model.step();
        }
        let atm = model.atmosphere();
        let core = atm.core_grid();
        let cells = core.len();
        let l = LEVELS;
        let st = atm.state();
        let t0 = cells + 2 * cells * l;
        let q0 = t0 + cells * l;
        let e = 2 * cells * l;
        let c = cells * l;
        let col0 = cells + e + 2 * c + 9 * e + 6 * c + 4;
        let stride = 3 * l + 14;
        let dry = model.setup().dry_tau;
        let phys = &atm.phys;
        let b = model.blocks();
        // Bands: total, rh, conv, strat, sw, lw, area.
        let mut z = [[0.0_f64; 7]; 12];
        let mut lev = vec![[0.0_f64; 3]; l];
        let mut rhm = vec![0.0_f64; l];
        let mut lts = [[0.0_f64; 2]; 12];
        let mut tp = [0.0_f64; 12];
        let mut rht = vec![[0.0_f64; 2]; l];
        let mut area_all = 0.0;
        // Per band and range: cover, kind sums rh conv strat, emis num, cloud sum, rh sum, level count.
        let mut hr = [[[0.0_f64; 8]; 3]; 12];
        // Per band: top T, top p, weight.
        let mut tops = [[0.0_f64; 3]; 12];
        for i in 0..cells {
            let a = core.area(i);
            let band = (((core.center(i)[2].asin().to_degrees() + 90.0) / 15.0) as usize).min(11);
            let ps = st[i];
            let ph: Vec<f64> = (0..=l).map(|k| atm.half_pressure(k, ps)).collect();
            let pf: Vec<f64> = (0..l).map(|k| 0.5 * (ph[k] + ph[k + 1])).collect();
            let t: Vec<f64> = (0..l).map(|k| st[t0 + k * cells + i]).collect();
            let q: Vec<f64> = (0..l).map(|k| st[q0 + k * cells + i]).collect();
            let base = col0 + i * stride;
            let cloud: Vec<f64> = st[base + 2 * l..base + 3 * l].to_vec();
            let rain = st[base + 3 * l + 10];
            let cb = st[base + 3 * l + 11] as usize;
            let ct = st[base + 3 * l + 12];
            let x = CloudIn {
                p_full: &pf,
                t: &t,
                q: &q,
                p_s: ps,
                conv_rain: rain,
                conv_base: cb,
                conv_top: if ct >= 0.0 { Some(ct as usize) } else { None },
                water_share: b.share[i * TILES + 1],
            };
            tp[band] += a * pf[first_tropospheric_level(&x)];
            let (mut rh, mut cv, mut sr) = (vec![0.0; l], vec![0.0; l], vec![0.0; l]);
            cloud_types(phys, &x, &mut rh, &mut cv, &mut sr);
            let cover = total_cover(&cloud);
            for k in 0..l {
                lev[k][0] += a * rh[k];
                lev[k][1] += a * cv[k];
                lev[k][2] += a * sr[k];
            }
            area_all += a;
            {
                let mut td = vec![0.0; l];
                radiation::cloud_depths(phys, &ph, &q, &t, &cloud, &mut td);
                let rng = |p: f64| {
                    if p < 44000.0 {
                        0
                    } else if p < 68000.0 {
                        1
                    } else {
                        2
                    }
                };
                for r in 0..3 {
                    let ks: Vec<usize> = (0..l).filter(|&k| rng(pf[k]) == r).collect();
                    if ks.is_empty() {
                        continue;
                    }
                    let h = &mut hr[band][r];
                    let cl: Vec<f64> = ks.iter().map(|&k| cloud[k]).collect();
                    h[0] += a * total_cover(&cl);
                    for &k in &ks {
                        h[1] += a * rh[k];
                        h[2] += a * cv[k];
                        h[3] += a * sr[k];
                        h[4] += a * cloud[k] * (1.0 - (-td[k]).exp());
                        h[5] += a * cloud[k];
                        h[6] += a * q[k] / isotherm_sim::model::saturation(t[k], pf[k]).0;
                    }
                    h[7] += a * ks.len() as f64;
                }
                if let Some(k) = (0..l).find(|&k| cloud[k] > 0.05) {
                    tops[band][0] += a * cover * t[k];
                    tops[band][1] += a * cover * pf[k];
                    tops[band][2] += a * cover;
                }
            }
            for k in 0..l {
                if band == 5 || band == 6 {
                    rht[k][0] += a * q[k] / isotherm_sim::model::saturation(t[k], pf[k]).0;
                    rht[k][1] += a * t[k];
                }
                rhm[k] += a * q[k] / isotherm_sim::model::saturation(t[k], pf[k]).0;
            }
            if b.share[i * TILES + 1] > 0.5 {
                let k7 = (0..l)
                    .min_by(|&u, &v| {
                        (pf[u] - 0.7 * ps)
                            .abs()
                            .total_cmp(&(pf[v] - 0.7 * ps).abs())
                    })
                    .unwrap();
                let th = |tt: f64, pp: f64| tt * (ps / pp).powf(0.2857);
                lts[band][0] += a * (th(t[k7], pf[k7]) - th(t[l - 1], pf[l - 1]));
                lts[band][1] += a;
            }
            // Cloud effects.
            let ins = [b.insolation[2 * i], b.insolation[2 * i + 1]];
            let (mut h1, mut h2) = (vec![0.0; l], vec![0.0; l]);
            let absorbed = |cl: &[f64], cov: f64, h: &mut [f64]| {
                let sw = radiation::shortwave(
                    phys,
                    &ph,
                    &q,
                    &t,
                    cl,
                    cov,
                    ins,
                    radiation::MU0_EFFECTIVE,
                    h,
                );
                let mut s = sw.air;
                for bd in 0..BANDS {
                    for tl in 0..TILES {
                        let al = b.albedo[(i * TILES + tl) * BANDS + bd];
                        s += b.share[i * TILES + tl] * sw.down_surface[bd] * (1.0 - al)
                            / (1.0 - al * sw.reflectance[bd]);
                    }
                }
                s
            };
            let zero = vec![0.0; l];
            let sw_cre = absorbed(&cloud, cover, &mut h1) - absorbed(&zero, 0.0, &mut h2);
            let (mut tau, mut tau_w) = (vec![0.0; l + 1], vec![0.0; l + 1]);
            radiation::optical_depth(phys, dry, &ph, &q, &t, &mut tau, &mut tau_w);
            let t4: f64 = (0..TILES)
                .map(|tl| b.share[i * TILES + tl] * b.ts[i * TILES + tl].powi(4))
                .sum();
            let lwf = |cl: &[f64]| {
                let (mut up, mut dn, mut bi, mut h) = (
                    vec![0.0; l + 1],
                    vec![0.0; l + 1],
                    vec![0.0; radiation::lw_work_len(l)],
                    vec![0.0; l],
                );
                radiation::longwave(
                    phys, &ph, &tau, &tau_w, cl, &q, &t, t4, &mut up, &mut dn, &mut bi, &mut h,
                )
                .olr
            };
            let lw_cre = lwf(&zero) - lwf(&cloud);
            let zb = &mut z[band];
            zb[0] += a * cover;
            zb[1] += a * total_cover(&rh);
            zb[2] += a * total_cover(&cv);
            zb[3] += a * total_cover(&sr);
            zb[4] += a * sw_cre;
            zb[5] += a * lw_cre;
            zb[6] += a;
        }
        println!(
            "month {} zonal: lat | cover rh conv strat | SW LW  (ref cover SW LW)",
            month + 1
        );
        let mut tot = [0.0; 6];
        for (bi, zb) in z.iter().enumerate() {
            let lat = -82.5 + 15.0 * bi as f64;
            println!(
                "{lat:6.1} | {:.2} {:.2} {:.2} {:.2} | {:6.1} {:5.1} | {:.2} {:6.1} {:5.1}",
                zb[0] / zb[6],
                zb[1] / zb[6],
                zb[2] / zb[6],
                zb[3] / zb[6],
                zb[4] / zb[6],
                zb[5] / zb[6],
                COVER[bi],
                SW[bi],
                LW[bi]
            );
            for j in 0..6 {
                tot[j] += zb[j];
            }
        }
        println!(
            "global: cover {:.3} rh {:.3} conv {:.3} strat {:.3} SW {:.1} LW {:.1}",
            tot[0] / area_all,
            tot[1] / area_all,
            tot[2] / area_all,
            tot[3] / area_all,
            tot[4] / area_all,
            tot[5] / area_all
        );
        println!(
            "month {} ranges (saturation over liquid water at all T, Bolton)",
            month + 1
        );
        println!(
            "lat | cover hi mid low | rh-share hi mid low | conv-share | strat-share | emis hi mid low | RH hi mid low | top T K, p hPa"
        );
        for bi in 0..12 {
            let lat = -82.5 + 15.0 * bi as f64;
            let ar = z[bi][6];
            let sh = |kind: usize| {
                (0..3)
                    .map(|r| {
                        let h = &hr[bi][r];
                        let tot = h[1] + h[2] + h[3];
                        format!("{:.2}", h[kind] / tot.max(1e-12))
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let em = (0..3)
                .map(|r| format!("{:.2}", hr[bi][r][4] / hr[bi][r][5].max(1e-12)))
                .collect::<Vec<_>>()
                .join(" ");
            let rhs = (0..3)
                .map(|r| format!("{:.2}", hr[bi][r][6] / hr[bi][r][7].max(1e-12)))
                .collect::<Vec<_>>()
                .join(" ");
            let cv3 = (0..3)
                .map(|r| format!("{:.2}", hr[bi][r][0] / ar))
                .collect::<Vec<_>>()
                .join(" ");
            let w = tops[bi][2].max(1e-12);
            println!(
                "{lat:6.1} | {cv3} | rh {} | conv {} | strat {} | emis {em} | RH {rhs} | {:.0} {:.0}",
                sh(1),
                sh(2),
                sh(3),
                tops[bi][0] / w,
                tops[bi][1] / w / 100.0
            );
        }
        if month == 0 {
            let ltsz: Vec<String> = lts
                .iter()
                .map(|v| format!("{:.1}", v[0] / v[1].max(1e-9)))
                .collect();
            let tpz: Vec<String> = (0..12)
                .map(|b| format!("{:.0}", tp[b] / z[b][6] / 100.0))
                .collect();
            println!("cloud top limit hPa by band: {}", tpz.join(" "));
            println!("ocean LTS by band: {}", ltsz.join(" "));
            for k in 0..l {
                println!(
                    "k{k:2} mean RH {:.3} tropics RH {:.3} T {:.1}",
                    rhm[k] / area_all,
                    rht[k][0] / (z[5][6] + z[6][6]),
                    rht[k][1] / (z[5][6] + z[6][6])
                );
            }
            println!("level mean cloud fraction rh conv strat (pressure at ps=1e5):");
            for k in 0..l {
                let p = 0.5 * (atm.half_pressure(k, 1e5) + atm.half_pressure(k + 1, 1e5)) / 100.0;
                println!(
                    "k{k:2} {p:6.0} hPa {:.3} {:.3} {:.3}",
                    lev[k][0] / area_all,
                    lev[k][1] / area_all,
                    lev[k][2] / area_all
                );
            }
        }
    }
}

/// The sums of one column for the radiation table of [`manual_warm_radiation`].
const RAD: [&str; 16] = [
    "OLRclr", "OLR", "LWcre", "SWcre", "net", "ASR", "ASRclr", "Rclr", "Rsfc", "cover", "high",
    "mid", "low", "CWV", "RHhi", "RHmid",
];
const AREA: usize = 17;

/// The radiation and the clouds of one column of `model`: the entries of
/// [`RAD`], then the RH of the low range and 1.
fn radiation_column(model: &Model, i: usize) -> [f64; 18] {
    let atm = model.atmosphere();
    let cells = atm.core_grid().len();
    let l = LEVELS;
    let st = atm.state();
    let (t0, e, c) = (cells + 2 * cells * l, 2 * cells * l, cells * l);
    let q0 = t0 + cells * l;
    let base = cells + e + 2 * c + 9 * e + 6 * c + 4 + i * (3 * l + 14);
    let phys = &atm.phys;
    let b = model.blocks();
    let ps = st[i];
    let ph: Vec<f64> = (0..=l).map(|k| atm.half_pressure(k, ps)).collect();
    let pf: Vec<f64> = (0..l).map(|k| 0.5 * (ph[k] + ph[k + 1])).collect();
    let t: Vec<f64> = (0..l).map(|k| st[t0 + k * cells + i]).collect();
    let q: Vec<f64> = (0..l).map(|k| st[q0 + k * cells + i]).collect();
    let cloud: Vec<f64> = st[base + 2 * l..base + 3 * l].to_vec();
    let zero = vec![0.0; l];
    let ins = [b.insolation[2 * i], b.insolation[2 * i + 1]];
    // Absorbed light, and the reflection at the top by the air and by the
    // ground, as the column of the model sums them.
    let sw = |cl: &[f64]| {
        let mut h = vec![0.0; l];
        let o = radiation::shortwave(
            phys,
            &ph,
            &q,
            &t,
            cl,
            total_cover(cl),
            ins,
            radiation::MU0_EFFECTIVE,
            &mut h,
        );
        let (mut abs, mut r_air, mut r_sfc) = (o.air, 0.0, 0.0);
        for (bd, &s_top) in ins.iter().enumerate() {
            let r = o.reflectance[bd];
            r_air += s_top * r;
            for tl in 0..TILES {
                let (s, a) = (
                    b.share[i * TILES + tl],
                    b.albedo[(i * TILES + tl) * BANDS + bd],
                );
                let d = o.down_surface[bd];
                abs += s * d * (1.0 - a) / (1.0 - a * r);
                r_sfc += s * d * a * (1.0 - r) / (1.0 - a * r);
            }
        }
        (abs, r_air, r_sfc)
    };
    let (mut tau, mut tau_w) = (vec![0.0; l + 1], vec![0.0; l + 1]);
    radiation::optical_depth(
        phys,
        model.setup().dry_tau,
        &ph,
        &q,
        &t,
        &mut tau,
        &mut tau_w,
    );
    let t4: f64 = (0..TILES)
        .map(|tl| b.share[i * TILES + tl] * b.ts[i * TILES + tl].powi(4))
        .sum();
    let olr = |cl: &[f64]| {
        let (mut up, mut dn, mut w, mut h) = (
            vec![0.0; l + 1],
            vec![0.0; l + 1],
            vec![0.0; radiation::lw_work_len(l)],
            vec![0.0; l],
        );
        radiation::longwave(
            phys, &ph, &tau, &tau_w, cl, &q, &t, t4, &mut up, &mut dn, &mut w, &mut h,
        )
        .olr
    };
    let (asr, _, _) = sw(&cloud);
    let (asr_clr, r_air_clr, r_sfc_clr) = sw(&zero);
    let (olr_all, olr_clr) = (olr(&cloud), olr(&zero));
    // Ranges: high p < 440 hPa, middle, low p > 680 hPa. RH is the mean
    // over the pressure of the range.
    let range = |p: f64| (p >= 44000.0) as usize + (p > 68000.0) as usize;
    let cover = [0, 1, 2].map(|r| {
        let cl: Vec<f64> = (0..l)
            .filter(|&k| range(pf[k]) == r)
            .map(|k| cloud[k])
            .collect();
        total_cover(&cl)
    });
    let mut rh = [[0.0; 2]; 3];
    let mut cwv = 0.0;
    for k in 0..l {
        let dp = ph[k + 1] - ph[k];
        cwv += q[k] * dp / phys.g;
        let h = &mut rh[range(pf[k])];
        h[0] += dp * q[k] / isotherm_sim::model::saturation(t[k], pf[k]).0;
        h[1] += dp;
    }
    let rh = |r: usize| rh[r][0] / rh[r][1].max(1e-9);
    let (lw_cre, sw_cre) = (olr_clr - olr_all, asr - asr_clr);
    [
        olr_clr,
        olr_all,
        lw_cre,
        sw_cre,
        lw_cre + sw_cre,
        asr,
        asr_clr,
        r_air_clr + r_sfc_clr,
        r_sfc_clr,
        total_cover(&cloud),
        cover[0],
        cover[1],
        cover[2],
        cwv,
        rh(0),
        rh(1),
        rh(2),
        1.0,
    ]
}

/// The radiation and the clouds of the settled Earth at grid 128 from the
/// warm state `DIAG_WARM`: the clouds-on and clouds-off radiation of each
/// core column at the end of each of `DIAG_MONTHS` months (12), as zonal
/// means in 15 degree bands of the mean over the months. `Rclr` is the
/// clear-sky light that leaves at the top, `Rsfc` its part from the ground.
///
/// Reference: CERES EBAF (Loeb et al. 2018), global clear-sky OLR 265,
/// OLR 240, LW CRE +28, SW CRE -47, ASR 240 W/m²; column water vapor
/// 24-25 kg/m² (ERA5, NVAP).
#[test]
#[ignore = "manual: warm state at 128"]
fn manual_warm_radiation() {
    let path = std::env::var("DIAG_WARM")
        .unwrap_or_else(|_| "/tmp/764runs/warm-base/earth-128.run".to_owned());
    let state = isotherm_store::load_warm_state(std::path::Path::new(&path))
        .unwrap()
        .expect("a warm state");
    let world = isotherm_import::earth().unwrap();
    let mut model = Model::restore_with_core(&world, state, Some(16)).unwrap();
    apply_env(&mut model);
    let months: usize = std::env::var("DIAG_MONTHS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(12);
    let mut year = [[0.0_f64; 18]; 12];
    for month in 0..months {
        let start = std::time::Instant::now();
        for _ in 0..STEPS_PER_MONTH {
            model.step();
        }
        let core = model.atmosphere().core_grid();
        let mut z = [[0.0_f64; 18]; 12];
        for i in 0..core.len() {
            let a = core.area(i);
            let band = (((core.center(i)[2].asin().to_degrees() + 90.0) / 15.0) as usize).min(11);
            for (s, v) in z[band].iter_mut().zip(radiation_column(&model, i)) {
                *s += a * v;
            }
        }
        let g = global(&z);
        println!(
            "month {:2} ({:.0} s): OLRclr {:.1} OLR {:.1} LWcre {:.1} SWcre {:.1} ASR {:.1} Rclr {:.1} Rsfc {:.1} cover {:.3} CWV {:.1}",
            month + 1,
            start.elapsed().as_secs_f64(),
            g[0],
            g[1],
            g[2],
            g[3],
            g[5],
            g[7],
            g[8],
            g[9],
            g[13]
        );
        for (y, zb) in year.iter_mut().zip(z) {
            for (s, v) in y.iter_mut().zip(zb) {
                *s += v;
            }
        }
    }
    println!("mean of {months} months, zonal (ref cover SW LW at the right):");
    let head: Vec<String> = RAD.iter().map(|n| format!("{n:>6}")).collect();
    println!(
        "   lat {} {:>6} |  cover     SW     LW",
        head.join(" "),
        "RHlow"
    );
    for (bi, zb) in year.iter().enumerate() {
        let row: Vec<String> = (0..AREA).map(|j| fmt(j, zb[j] / zb[AREA])).collect();
        let lat = -82.5 + 15.0 * bi as f64;
        println!(
            "{lat:6.1} {} | {:6.2} {:6.1} {:6.1}",
            row.join(" "),
            COVER[bi],
            SW[bi],
            LW[bi]
        );
    }
    let g = global(&year);
    let row: Vec<String> = (0..AREA).map(|j| fmt(j, g[j])).collect();
    println!("global {}", row.join(" "));
    println!(
        "CERES  {:>6} {:>6} {:>6} {:>6} {:>6} {:>6}",
        "265", "240", "28", "-47", "-19", "240"
    );
}

fn global(z: &[[f64; 18]; 12]) -> [f64; 18] {
    let mut g = [0.0; 18];
    for zb in z {
        for (s, v) in g.iter_mut().zip(zb) {
            *s += v;
        }
    }
    let a = g[AREA];
    g.map(|v| v / a)
}

fn fmt(j: usize, v: f64) -> String {
    if (9..13).contains(&j) || j >= 14 {
        format!("{v:6.2}")
    } else {
        format!("{v:6.1}")
    }
}

/// The length of the sums of [`kinds_column`].
const KN: usize = 35;

/// The kinds of cloud of one column of `model`, from `cloud_types` on the
/// state: per range (high, mid, low) the sums over its levels of the
/// layer, convective, and stratus fractions, of the cloud of the levels
/// where each kind is the largest, of the cloud, and the count of levels
/// (8 each); then the LW and SW cloud effects with only the layer, only
/// the convective, only the stratus, and all clouds on; the convective
/// rain in mm/day, 1 if the column convects, and 1.
fn kinds_column(model: &Model, i: usize) -> [f64; KN] {
    let atm = model.atmosphere();
    let cells = atm.core_grid().len();
    let l = LEVELS;
    let st = atm.state();
    let (t0, e, c) = (cells + 2 * cells * l, 2 * cells * l, cells * l);
    let q0 = t0 + cells * l;
    let base = cells + e + 2 * c + 9 * e + 6 * c + 4 + i * (3 * l + 14);
    let phys = &atm.phys;
    let b = model.blocks();
    let ps = st[i];
    let ph: Vec<f64> = (0..=l).map(|k| atm.half_pressure(k, ps)).collect();
    let pf: Vec<f64> = (0..l).map(|k| 0.5 * (ph[k] + ph[k + 1])).collect();
    let t: Vec<f64> = (0..l).map(|k| st[t0 + k * cells + i]).collect();
    let q: Vec<f64> = (0..l).map(|k| st[q0 + k * cells + i]).collect();
    let rain = st[base + 3 * l + 10];
    let ct = st[base + 3 * l + 12];
    let x = CloudIn {
        p_full: &pf,
        t: &t,
        q: &q,
        p_s: ps,
        conv_rain: rain,
        conv_base: st[base + 3 * l + 11] as usize,
        conv_top: if ct >= 0.0 { Some(ct as usize) } else { None },
        water_share: b.share[i * TILES + 1],
    };
    let mut kind = [vec![0.0; l], vec![0.0; l], vec![0.0; l]];
    {
        let [rh, cv, sr] = &mut kind;
        cloud_types(phys, &x, rh, cv, sr);
    }
    let all: Vec<f64> = (0..l)
        .map(|k| kind[0][k].max(kind[1][k]).max(kind[2][k]))
        .collect();
    let mut out = [0.0; KN];
    let range = |p: f64| (p >= 44000.0) as usize + (p > 68000.0) as usize;
    for k in 0..l {
        let o = &mut out[8 * range(pf[k])..];
        for j in 0..3 {
            o[j] += kind[j][k];
        }
        let top = (0..3)
            .max_by(|&u, &v| kind[u][k].total_cmp(&kind[v][k]))
            .unwrap();
        o[3 + top] += all[k];
        o[6] += all[k];
        o[7] += 1.0;
    }
    let ins = [b.insolation[2 * i], b.insolation[2 * i + 1]];
    let absorbed = |cl: &[f64]| {
        let mut h = vec![0.0; l];
        let o = radiation::shortwave(
            phys,
            &ph,
            &q,
            &t,
            cl,
            total_cover(cl),
            ins,
            radiation::MU0_EFFECTIVE,
            &mut h,
        );
        let mut s = o.air;
        for bd in 0..BANDS {
            for tl in 0..TILES {
                let a = b.albedo[(i * TILES + tl) * BANDS + bd];
                s += b.share[i * TILES + tl] * o.down_surface[bd] * (1.0 - a)
                    / (1.0 - a * o.reflectance[bd]);
            }
        }
        s
    };
    let (mut tau, mut tau_w) = (vec![0.0; l + 1], vec![0.0; l + 1]);
    radiation::optical_depth(
        phys,
        model.setup().dry_tau,
        &ph,
        &q,
        &t,
        &mut tau,
        &mut tau_w,
    );
    let t4: f64 = (0..TILES)
        .map(|tl| b.share[i * TILES + tl] * b.ts[i * TILES + tl].powi(4))
        .sum();
    let olr = |cl: &[f64]| {
        let (mut up, mut dn, mut w, mut h) = (
            vec![0.0; l + 1],
            vec![0.0; l + 1],
            vec![0.0; radiation::lw_work_len(l)],
            vec![0.0; l],
        );
        radiation::longwave(
            phys, &ph, &tau, &tau_w, cl, &q, &t, t4, &mut up, &mut dn, &mut w, &mut h,
        )
        .olr
    };
    let zero = vec![0.0; l];
    let (olr0, asr0) = (olr(&zero), absorbed(&zero));
    for (j, cl) in [&kind[0], &kind[1], &kind[2], &all].into_iter().enumerate() {
        out[24 + 2 * j] = olr0 - olr(cl);
        out[25 + 2 * j] = absorbed(cl) - asr0;
    }
    out[32] = rain * 86400.0;
    out[33] = (rain > 0.0 && ct >= 0.0) as u8 as f64;
    out[34] = 1.0;
    out
}

/// The kinds of cloud of the settled Earth at grid 128 from the warm state
/// `DIAG_WARM`, at the end of each of `DIAG_MONTHS` months (12): by range
/// the mean fraction of each kind over the levels and the share of the
/// cloud from the levels where each kind is the largest; the cloud effects
/// of each kind alone; the convective rain and the share of convecting
/// columns.
#[test]
#[ignore = "manual: warm state at 128"]
fn manual_warm_cloud_kinds() {
    let path = std::env::var("DIAG_WARM")
        .unwrap_or_else(|_| "/tmp/764runs/warm-base/earth-128.run".to_owned());
    let state = isotherm_store::load_warm_state(std::path::Path::new(&path))
        .unwrap()
        .expect("a warm state");
    let world = isotherm_import::earth().unwrap();
    let mut model = Model::restore_with_core(&world, state, Some(16)).unwrap();
    apply_env(&mut model);
    let months: usize = std::env::var("DIAG_MONTHS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(12);
    // Bands 0 to 11, then the globe.
    let mut z = [[0.0_f64; KN]; 13];
    for _ in 0..months {
        for _ in 0..STEPS_PER_MONTH {
            model.step();
        }
        let core = model.atmosphere().core_grid();
        for i in 0..core.len() {
            let a = core.area(i);
            let band = (((core.center(i)[2].asin().to_degrees() + 90.0) / 15.0) as usize).min(11);
            let v = kinds_column(&model, i);
            for bd in [band, 12] {
                for (s, v) in z[bd].iter_mut().zip(v) {
                    *s += a * v;
                }
            }
        }
    }
    let name = |bi: usize| {
        if bi == 12 {
            "global".to_owned()
        } else {
            format!("{:6.1}", -82.5 + 15.0 * bi as f64)
        }
    };
    for (r, rn) in ["high", "mid", "low"].iter().enumerate() {
        println!("{rn}: mean fraction of levels rh conv strat | share of cloud from rh conv strat");
        for (bi, zb) in z.iter().enumerate() {
            let o = &zb[8 * r..8 * r + 8];
            println!(
                "{} | {:.3} {:.3} {:.3} | {:.2} {:.2} {:.2}",
                name(bi),
                o[0] / o[7],
                o[1] / o[7],
                o[2] / o[7],
                o[3] / o[6].max(1e-12),
                o[4] / o[6].max(1e-12),
                o[5] / o[6].max(1e-12)
            );
        }
    }
    println!(
        "cloud effects W/m² (LW SW) of rh only | conv only | strat only | all; conv rain mm/day, convecting share"
    );
    for (bi, zb) in z.iter().enumerate() {
        let v: Vec<f64> = zb[24..34].iter().map(|s| s / zb[34]).collect();
        println!(
            "{} | {:5.1} {:6.1} | {:5.1} {:6.1} | {:5.1} {:6.1} | {:5.1} {:6.1} | {:5.2} {:.2}",
            name(bi),
            v[0],
            v[1],
            v[2],
            v[3],
            v[4],
            v[5],
            v[6],
            v[7],
            v[8],
            v[9]
        );
    }
}

/// The sums of one column for [`manual_warm_cloud_optics`]: SW cloud effect
/// with `r_cloud` and with `R_cl`; `C τ_c`, `C R_cl`, `C LWP`, `C`; the
/// absorbed light and the SW cloud effect with `R_cl` and `r_clear` 0.08;
/// the absorbed light with `r_cloud`, and 1.
fn optics_column(model: &Model, i: usize) -> [f64; 10] {
    use isotherm_sim::atmos::R_D;
    let atm = model.atmosphere();
    let cells = atm.core_grid().len();
    let l = LEVELS;
    let st = atm.state();
    let (t0, e, c) = (cells + 2 * cells * l, 2 * cells * l, cells * l);
    let q0 = t0 + cells * l;
    let base = cells + e + 2 * c + 9 * e + 6 * c + 4 + i * (3 * l + 14);
    let phys = &atm.phys;
    let b = model.blocks();
    let ps = st[i];
    let ph: Vec<f64> = (0..=l).map(|k| atm.half_pressure(k, ps)).collect();
    let t: Vec<f64> = (0..l).map(|k| st[t0 + k * cells + i]).collect();
    let q: Vec<f64> = (0..l).map(|k| st[q0 + k * cells + i]).collect();
    let cloud: Vec<f64> = st[base + 2 * l..base + 3 * l].to_vec();
    // The cloud water of `radiation::cloud_depths`, and the visible optical
    // depth 3 CWP / (2 ρ r_e) (Stephens 1978) of each level.
    let h = radiation::CLOUD_HEIGHT_A * (1.0 + radiation::column_water(&q, &ph, phys.g)).ln();
    let (mut z, mut ctau, mut clwp) = (0.0, 0.0, 0.0);
    for k in (0..l).rev() {
        let dz = R_D * t[k] / phys.g * (ph[k + 1] / ph[k].max(1e-9)).ln();
        let zm = z + 0.5 * dz;
        z += dz;
        if cloud[k] <= 0.0 || h <= 0.0 {
            continue;
        }
        let cwp = phys.cloud_water * (-zm / h).exp() * dz;
        let fi = radiation::ice_share(t[k]);
        let sigma = 0.5 * (ph[k] + ph[k + 1]) / ps;
        let tau_l = 3.0 * cwp / (2.0 * 1.0e6 * 10.0e-6);
        let tau_i = 3.0 * cwp / (2.0 * 0.917e6 * radiation::ice_radius(sigma) * 1e-6);
        ctau += cloud[k] * ((1.0 - fi) * tau_l + fi * tau_i);
        clwp += cloud[k] * cwp;
    }
    let cover = total_cover(&cloud);
    let tau_c = if cover > 0.0 { ctau / cover } else { 0.0 };
    let x = 0.75 * (1.0 - 0.85) * tau_c;
    let r_cl = x / (1.0 + x);
    let ins = [b.insolation[2 * i], b.insolation[2 * i + 1]];
    let absorbed = |ph_: &isotherm_sim::atmos::Physics, cl: &[f64]| {
        let mut hh = vec![0.0; l];
        let o = radiation::shortwave(
            ph_,
            &ph,
            &q,
            &t,
            cl,
            total_cover(cl),
            ins,
            radiation::MU0_EFFECTIVE,
            &mut hh,
        );
        let mut s = o.air;
        for bd in 0..BANDS {
            for tl in 0..TILES {
                let a = b.albedo[(i * TILES + tl) * BANDS + bd];
                s += b.share[i * TILES + tl] * o.down_surface[bd] * (1.0 - a)
                    / (1.0 - a * o.reflectance[bd]);
            }
        }
        s
    };
    let zero = vec![0.0; l];
    let mut new = phys.clone();
    new.r_cloud = [r_cl; BANDS];
    let mut v2 = new.clone();
    v2.r_clear = [0.08; BANDS];
    let asr = absorbed(phys, &cloud);
    let asr_v2 = absorbed(&v2, &cloud);
    [
        asr - absorbed(phys, &zero),
        absorbed(&new, &cloud) - absorbed(&new, &zero),
        cover * tau_c,
        cover * r_cl,
        clwp,
        cover,
        asr_v2,
        asr_v2 - absorbed(&v2, &zero),
        asr,
        1.0,
    ]
}

/// An offline test of a cloud reflectance from the cloud water: the SW
/// cloud effect with the fixed `r_cloud` and with the two-stream
/// reflectance `R_cl = 0.75 (1 − g) τ_c / (1 + 0.75 (1 − g) τ_c)`, g = 0.85
/// (Sagan and Pollack 1967, NASA TM 83901 Sect. 2.7), on the radiation of
/// the warm state `DIAG_WARM` at the end of each of `DIAG_MONTHS` months
/// (12). The model runs with its own scheme.
#[test]
#[ignore = "manual: warm state at 128"]
fn manual_warm_cloud_optics() {
    let path = std::env::var("DIAG_WARM")
        .unwrap_or_else(|_| "/tmp/764runs/warm-base/earth-128.run".to_owned());
    let state = isotherm_store::load_warm_state(std::path::Path::new(&path))
        .unwrap()
        .expect("a warm state");
    let world = isotherm_import::earth().unwrap();
    let mut model = Model::restore_with_core(&world, state, Some(16)).unwrap();
    apply_env(&mut model);
    let months: usize = std::env::var("DIAG_MONTHS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(12);
    // Bands 0 to 11, then the globe.
    let mut z = [[0.0_f64; 10]; 13];
    for _ in 0..months {
        for _ in 0..STEPS_PER_MONTH {
            model.step();
        }
        let core = model.atmosphere().core_grid();
        for i in 0..core.len() {
            let a = core.area(i);
            let band = (((core.center(i)[2].asin().to_degrees() + 90.0) / 15.0) as usize).min(11);
            let v = optics_column(&model, i);
            for bd in [band, 12] {
                for (s, v) in z[bd].iter_mut().zip(v) {
                    *s += a * v;
                }
            }
        }
    }
    println!("lat | SWcre r_cloud  R_cl | tau_c R_cl LWP g/m2 (cover-weighted) | cover | ref SW");
    for (bi, zb) in z.iter().enumerate() {
        let (lat, rf) = if bi == 12 {
            ("global".to_owned(), "-47".to_owned())
        } else {
            (
                format!("{:6.1}", -82.5 + 15.0 * bi as f64),
                format!("{:.0}", SW[bi]),
            )
        };
        let (a, c) = (zb[9], zb[5].max(1e-12));
        println!(
            "{lat} | {:6.1} {:6.1} | {:5.1} {:.3} {:6.1} | {:.2} | {rf}",
            zb[0] / a,
            zb[1] / a,
            zb[2] / c,
            zb[3] / c,
            zb[4] / c,
            zb[5] / a
        );
    }
    let g = &z[12];
    println!(
        "global ASR: r_cloud {:.1}; R_cl with r_clear 0.08: ASR {:.1} SWcre {:.1}",
        g[8] / g[9],
        g[6] / g[9],
        g[7] / g[9]
    );
}

/// The profile of the clouds by level of the settled Earth at grid 128 from
/// the warm state `DIAG_WARM`, at the end of each of `DIAG_MONTHS` months
/// (12), in three regions: the tropics (|φ| < 20°), the middle latitudes
/// (30° to 60°), and the poles (> 60°). Per level: the pressure, the
/// temperature, the relative humidity, the layer cloud, the share of columns
/// with a layer cloud over 0.5 and with `RH` ≥ 0.98, the cloud of the level,
/// and the LW and SW cloud effects that the cloud of the level adds to the
/// rest of the column.
#[test]
#[ignore = "manual: warm state at 128"]
fn manual_warm_cloud_levels() {
    let path = std::env::var("DIAG_WARM")
        .unwrap_or_else(|_| "/tmp/764runs/warm-base/earth-128.run".to_owned());
    let state = isotherm_store::load_warm_state(std::path::Path::new(&path))
        .unwrap()
        .expect("a warm state");
    let world = isotherm_import::earth().unwrap();
    let mut model = Model::restore_with_core(&world, state, Some(16)).unwrap();
    apply_env(&mut model);
    let months: usize = std::env::var("DIAG_MONTHS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(12);
    let l = LEVELS;
    const NV: usize = 10;
    let mut z = vec![[[0.0_f64; NV]; 3]; l];
    let mut area = [0.0_f64; 3];
    for _ in 0..months {
        for _ in 0..STEPS_PER_MONTH {
            model.step();
        }
        let atm = model.atmosphere();
        let core = atm.core_grid();
        let cells = core.len();
        let st = atm.state();
        let (t0, e, c) = (cells + 2 * cells * l, 2 * cells * l, cells * l);
        let q0 = t0 + cells * l;
        let phys = &atm.phys;
        let b = model.blocks();
        for i in 0..cells {
            let lat = core.center(i)[2].asin().to_degrees().abs();
            let r = if lat < 20.0 {
                0
            } else if (30.0..60.0).contains(&lat) {
                1
            } else if lat > 60.0 {
                2
            } else {
                continue;
            };
            let a = core.area(i);
            area[r] += a;
            let base = cells + e + 2 * c + 9 * e + 6 * c + 4 + i * (3 * l + 14);
            let ps = st[i];
            let ph: Vec<f64> = (0..=l).map(|k| atm.half_pressure(k, ps)).collect();
            let pf: Vec<f64> = (0..l).map(|k| 0.5 * (ph[k] + ph[k + 1])).collect();
            let t: Vec<f64> = (0..l).map(|k| st[t0 + k * cells + i]).collect();
            let q: Vec<f64> = (0..l).map(|k| st[q0 + k * cells + i]).collect();
            let cloud: Vec<f64> = st[base + 2 * l..base + 3 * l].to_vec();
            let rain = st[base + 3 * l + 10];
            let ct = st[base + 3 * l + 12];
            let x = CloudIn {
                p_full: &pf,
                t: &t,
                q: &q,
                p_s: ps,
                conv_rain: rain,
                conv_base: st[base + 3 * l + 11] as usize,
                conv_top: if ct >= 0.0 { Some(ct as usize) } else { None },
                water_share: b.share[i * TILES + 1],
            };
            let (mut rh, mut cv, mut sr) = (vec![0.0; l], vec![0.0; l], vec![0.0; l]);
            cloud_types(phys, &x, &mut rh, &mut cv, &mut sr);
            let ins = [b.insolation[2 * i], b.insolation[2 * i + 1]];
            let absorbed = |cl: &[f64]| {
                let mut h = vec![0.0; l];
                let o = radiation::shortwave(
                    phys,
                    &ph,
                    &q,
                    &t,
                    cl,
                    total_cover(cl),
                    ins,
                    radiation::MU0_EFFECTIVE,
                    &mut h,
                );
                let mut s = o.air;
                for bd in 0..BANDS {
                    for tl in 0..TILES {
                        let al = b.albedo[(i * TILES + tl) * BANDS + bd];
                        s += b.share[i * TILES + tl] * o.down_surface[bd] * (1.0 - al)
                            / (1.0 - al * o.reflectance[bd]);
                    }
                }
                s
            };
            let (mut tau, mut tau_w) = (vec![0.0; l + 1], vec![0.0; l + 1]);
            radiation::optical_depth(
                phys,
                model.setup().dry_tau,
                &ph,
                &q,
                &t,
                &mut tau,
                &mut tau_w,
            );
            let t4: f64 = (0..TILES)
                .map(|tl| b.share[i * TILES + tl] * b.ts[i * TILES + tl].powi(4))
                .sum();
            let olr = |cl: &[f64]| {
                let (mut up, mut dn, mut w, mut h) = (
                    vec![0.0; l + 1],
                    vec![0.0; l + 1],
                    vec![0.0; radiation::lw_work_len(l)],
                    vec![0.0; l],
                );
                radiation::longwave(
                    phys, &ph, &tau, &tau_w, cl, &q, &t, t4, &mut up, &mut dn, &mut w, &mut h,
                )
                .olr
            };
            let (olr_all, asr_all) = (olr(&cloud), absorbed(&cloud));
            for k in 0..l {
                let relh = q[k] / isotherm_sim::model::saturation(t[k], pf[k]).0;
                let mut without = cloud.clone();
                without[k] = 0.0;
                let (lw, sw) = if cloud[k] > 0.0 {
                    (olr(&without) - olr_all, asr_all - absorbed(&without))
                } else {
                    (0.0, 0.0)
                };
                let v = [
                    pf[k] / 100.0,
                    t[k],
                    relh,
                    rh[k],
                    (rh[k] > 0.5) as u8 as f64,
                    (relh >= 0.98) as u8 as f64,
                    cloud[k],
                    lw,
                    sw,
                    cv[k],
                ];
                for (s, v) in z[k][r].iter_mut().zip(v) {
                    *s += a * v;
                }
            }
        }
    }
    for (r, name) in ["tropics", "middle latitudes", "poles"].iter().enumerate() {
        println!(
            "{name}: level p T RH layer f(layer>0.5) f(RH>=0.98) cloud conv | LW SW added by the level"
        );
        let mut sum = [0.0; 2];
        for (k, zk) in z.iter().enumerate() {
            let v: Vec<f64> = zk[r].iter().map(|s| s / area[r]).collect();
            sum[0] += v[7];
            sum[1] += v[8];
            println!(
                "{k:2} {:6.0} {:5.1} {:.2} {:.3} {:.3} {:.3} {:.3} {:.3} | {:5.1} {:6.1}",
                v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[9], v[7], v[8]
            );
        }
        println!("sum of the levels: LW {:.1} SW {:.1}", sum[0], sum[1]);
    }
}

/// Sets the constants of the clouds of `model` from the variables
/// `DIAG_RE` (liquid radius), `DIAG_CHI` (inhomogeneity), `DIAG_RHC`
/// (critical humidity), and `DIAG_SBM` (humidity of the convection), so
/// that a test can try a change offline.
fn apply_env(model: &mut Model) {
    let env = |k: &str| std::env::var(k).ok().and_then(|s| s.parse::<f64>().ok());
    let p = &mut model.atmosphere_mut().phys;
    if let Some(v) = env("DIAG_RE") {
        p.cloud_radius = v;
    }
    if let Some(v) = env("DIAG_CHI") {
        p.cloud_inhomogeneity = v;
    }
    if let Some(v) = env("DIAG_RHC") {
        p.rh_crit = v;
    }
    if let Some(v) = env("DIAG_RCLR0") {
        p.r_clear[0] = v;
    }
    if let Some(v) = env("DIAG_RCLR1") {
        p.r_clear[1] = v;
    }
    if let Some(v) = env("DIAG_O3K") {
        p.ozone_lw = v;
    }
    if let Some(v) = env("DIAG_W0") {
        p.cloud_water = v;
    }
    if let Some(v) = env("DIAG_SBM") {
        p.rh_sbm = v;
    }
}
