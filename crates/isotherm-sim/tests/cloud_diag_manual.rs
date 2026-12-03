//! Zonal means of the clouds of the coupled Earth (grid 32, core 16) at the
//! end of months 1 to 3: cover by kind and the cloud effects, from a
//! clouds-on and a clouds-off radiation call on the same state.
//! `DIAG_MONTHS` sets the number of months.
//!
//! Reference, by 15 degree band from the south (approximate, read from
//! plots): total cover from ISCCP-H and ERA5 climatologies; the cloud
//! effects from the CERES EBAF annual zonal means (Loeb et al. 2018).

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
