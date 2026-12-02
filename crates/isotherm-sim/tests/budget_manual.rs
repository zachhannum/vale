//! Zonal energy budget of the Earth preset in its last year, by 10 degree
//! band and for the globe, for all cells and for sea cells. The means are
//! over the 12 months of the last year. `BUDGET_GRID` (32), `BUDGET_CORE`
//! (16), and `BUDGET_YEARS` (8) set the run.
//!
//! The fluxes come from the means of each step of the atmosphere, on the
//! core grid. The cloud effects come from a clouds-on and a clouds-off call
//! of the radiation on the instantaneous state at the end of each month
//! (the column state of the month end, the insolation of the last step),
//! as `cloud_diag_manual` does; the clear-sky values are the means of the
//! steps minus the cloud effect of the sample. Heat from the ocean
//! transport and the ice is implied: the surface flux minus the storage
//! change of the mixed layer and the ice over the year.

use isotherm_sim::atmos::atmosphere::LEVELS;
use isotherm_sim::atmos::clouds::total_cover;
use isotherm_sim::atmos::{BANDS, TILES, radiation};
use isotherm_sim::{Model, Params, STEPS_PER_MONTH};

const NB: usize = 18;
const SIGMA_YEAR_MONTHS: usize = 12;
/// Fields of the core grid, then fields of the model grid.
const CORE: usize = 9;
const FINE: usize = 6;
const COLS: [&str; 21] = [
    "t2m", "sst", "ice", "cloud", "insol", "asr", "asr_clr", "olr", "olr_clr", "swcre", "lwcre",
    "sw_net", "lw_net", "sh", "lh", "f_sfc", "toa_net", "atm_conv", "ocn_conv", "precip", "evap",
];

fn env(key: &str, default: usize) -> usize {
    std::env::var(key)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
}

fn band(z: f64) -> usize {
    (((z.asin().to_degrees() + 90.0) / 10.0) as usize).min(NB - 1)
}

/// The cloud effects of each core cell on the state now: shortwave
/// (absorbed with clouds minus without) and longwave (OLR without minus
/// with), in W/m².
fn cloud_effects(model: &Model) -> (Vec<f64>, Vec<f64>) {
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
    let mut sw = vec![0.0; cells];
    let mut lw = vec![0.0; cells];
    for i in 0..cells {
        let ps = st[i];
        let ph: Vec<f64> = (0..=l).map(|k| atm.half_pressure(k, ps)).collect();
        let t: Vec<f64> = (0..l).map(|k| st[t0 + k * cells + i]).collect();
        let q: Vec<f64> = (0..l).map(|k| st[q0 + k * cells + i]).collect();
        let base = col0 + i * stride;
        let cloud: Vec<f64> = st[base + 2 * l..base + 3 * l].to_vec();
        let cover = total_cover(&cloud);
        let ins = [b.insolation[2 * i], b.insolation[2 * i + 1]];
        let absorbed = |cl: &[f64], cov: f64| {
            let mut h = vec![0.0; l];
            let s = radiation::shortwave(
                phys,
                &ph,
                &q,
                &t,
                cl,
                cov,
                ins,
                radiation::MU0_EFFECTIVE,
                &mut h,
            );
            let mut a = s.air;
            for bd in 0..BANDS {
                for tl in 0..TILES {
                    let al = b.albedo[(i * TILES + tl) * BANDS + bd];
                    a += b.share[i * TILES + tl] * s.down_surface[bd] * (1.0 - al)
                        / (1.0 - al * s.reflectance[bd]);
                }
            }
            a
        };
        let zero = vec![0.0; l];
        sw[i] = absorbed(&cloud, cover) - absorbed(&zero, 0.0);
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
        lw[i] = lwf(&zero) - lwf(&cloud);
    }
    (sw, lw)
}

/// Sums by band of the fields of one table.
struct Table {
    /// Core fields: insol asr olr sw_net lw_net sh lh swcre lwcre.
    core: [[f64; NB]; CORE],
    core_w: [f64; NB],
    /// Model fields: t2m sst ice cloud precip evap, and the storage.
    fine: [[f64; NB]; FINE],
    storage: [f64; NB],
    fine_w: [f64; NB],
}

impl Table {
    fn new() -> Table {
        Table {
            core: [[0.0; NB]; CORE],
            core_w: [0.0; NB],
            fine: [[0.0; NB]; FINE],
            storage: [0.0; NB],
            fine_w: [0.0; NB],
        }
    }

    fn print(&self, title: &str, sea: bool) {
        println!("{title}");
        print!("{:>9}", "lat");
        for c in COLS {
            print!(" {c:>8}");
        }
        println!();
        for row in 0..=NB {
            let (cw, fw, cs, fs, st);
            let pick = |a: &[f64; NB]| -> f64 { if row < NB { a[row] } else { a.iter().sum() } };
            cw = pick(&self.core_w);
            fw = pick(&self.fine_w);
            cs = |k: usize| pick(&self.core[k]) / cw;
            fs = |k: usize| pick(&self.fine[k]) / fw;
            st = pick(&self.storage) / fw;
            let (ins, asr, olr, swn, lwn, sh, lh, swc, lwc) = (
                cs(0),
                cs(1),
                cs(2),
                cs(3),
                cs(4),
                cs(5),
                cs(6),
                cs(7),
                cs(8),
            );
            let fsfc = swn + lwn - sh - lh;
            let toa = asr - olr;
            let na = f64::NAN;
            let v = [
                fs(0),
                if sea { fs(1) } else { na },
                if sea { fs(2) } else { na },
                fs(3),
                ins,
                asr,
                asr - swc,
                olr,
                olr + lwc,
                swc,
                lwc,
                swn,
                lwn,
                sh,
                lh,
                fsfc,
                toa,
                toa - fsfc,
                if sea { fsfc - st } else { na },
                fs(4),
                fs(5),
            ];
            if row < NB {
                print!("{:>4}..{:>3}", -90 + 10 * row as i32, -80 + 10 * row as i32);
            } else {
                print!("{:>9}", "global");
            }
            for x in v {
                if x.is_nan() {
                    print!(" {:>8}", "-");
                } else {
                    print!(" {x:8.2}");
                }
            }
            println!();
        }
    }
}

#[test]
#[ignore = "manual: coupled model, years of the Earth"]
fn manual_zonal_energy_budget() {
    let grid = env("BUDGET_GRID", 32);
    let core_n = env("BUDGET_CORE", 16);
    let years = env("BUDGET_YEARS", 8);
    let world = isotherm_import::earth().unwrap();
    let mut model = Model::with_core(&world, grid, Params::earth(), core_n);
    let sphere = 4.0 * std::f64::consts::PI;
    let km2 = 6.371e6_f64.powi(2) / 1e12;
    let p = model.params().clone();
    let year_s = (SIGMA_YEAR_MONTHS as f64) * f64::from(STEPS_PER_MONTH) * model.dt_s();
    let steps = f64::from(STEPS_PER_MONTH) * SIGMA_YEAR_MONTHS as f64;
    println!("year t2m_C asr olr iceN_Mkm2 iceS_Mkm2");
    let mut all = Table::new();
    let mut seat = Table::new();
    for year in 0..years {
        all = Table::new();
        seat = Table::new();
        let sst0 = model.sea_level_temperature_k().to_vec();
        let ice0 = model.ice_m().to_vec();
        let (mut g_t2, mut g_asr, mut g_olr) = (0.0, 0.0, 0.0);
        for _month in 0..SIGMA_YEAR_MONTHS {
            for _ in 0..STEPS_PER_MONTH {
                model.step();
                let atm = model.atmosphere();
                let core = atm.core_grid();
                let m = atm.means();
                let b = model.blocks();
                for i in 0..core.len() {
                    let a = core.area(i);
                    let bd = band(core.center(i)[2]);
                    let sh_ = &b.share[i * TILES..(i + 1) * TILES];
                    let s = sh_[1] + sh_[2];
                    let ins = b.insolation[2 * i] + b.insolation[2 * i + 1];
                    let tile = |f: &dyn Fn(usize) -> f64, t0: usize| -> f64 {
                        (t0..TILES).map(|t| sh_[t] * f(t)).sum()
                    };
                    let swn = |t: usize| -> f64 {
                        (0..BANDS)
                            .map(|k| {
                                let al = b.albedo[(i * TILES + t) * BANDS + k];
                                m.sw_down[i * BANDS + k] * (1.0 - al)
                                    / (1.0 - al * m.r_up[i * BANDS + k])
                            })
                            .sum()
                    };
                    let sw_surf = tile(&swn, 0);
                    let asr = m.sw_air[i] + sw_surf;
                    let lwn = |t: usize| m.lw_net[i * TILES + t];
                    let sh = |t: usize| m.sensible[i * TILES + t];
                    let lh = |t: usize| m.latent[i * TILES + t];
                    let vals_all = [
                        ins,
                        asr,
                        m.olr[i],
                        sw_surf,
                        tile(&lwn, 0),
                        tile(&sh, 0),
                        tile(&lh, 0),
                    ];
                    let vals_sea = [
                        ins * s,
                        asr * s,
                        m.olr[i] * s,
                        tile(&swn, 1),
                        tile(&lwn, 1),
                        tile(&sh, 1),
                        tile(&lh, 1),
                    ];
                    for k in 0..7 {
                        all.core[k][bd] += a * vals_all[k] / steps;
                        seat.core[k][bd] += a * vals_sea[k] / steps;
                    }
                    all.core_w[bd] += a / steps;
                    seat.core_w[bd] += a * s / steps;
                    g_asr += a * asr / sphere / steps;
                    g_olr += a * m.olr[i] / sphere / steps;
                }
                let g = model.grid();
                let t2 = model.air_2m_k();
                let sst = model.sea_level_temperature_k();
                let ice = model.ice_fraction();
                let cl = model.cloud_cover();
                let pr = model.precipitation_mm_day();
                let ev = model.evaporation();
                for i in 0..g.len() {
                    let a = g.area(i) / steps;
                    let bd = band(g.center(i)[2]);
                    let v = [
                        t2[i] - 273.15,
                        sst[i] - 273.15,
                        ice[i],
                        cl[i],
                        pr[i],
                        ev[i] * 86400.0,
                    ];
                    for (k, x) in v.iter().enumerate() {
                        all.fine[k][bd] += a * x;
                        if !model.land()[i] {
                            seat.fine[k][bd] += a * x;
                        }
                    }
                    all.fine_w[bd] += a;
                    if !model.land()[i] {
                        seat.fine_w[bd] += a;
                    }
                    g_t2 += a * v[0] / sphere;
                }
            }
            let (sw, lw) = cloud_effects(&model);
            let core = model.atmosphere().core_grid();
            let b = model.blocks();
            for i in 0..core.len() {
                let a = core.area(i);
                let bd = band(core.center(i)[2]);
                let s = b.share[i * TILES + 1] + b.share[i * TILES + 2];
                let w = a / SIGMA_YEAR_MONTHS as f64;
                all.core[7][bd] += w * sw[i];
                all.core[8][bd] += w * lw[i];
                seat.core[7][bd] += w * s * sw[i];
                seat.core[8][bd] += w * s * lw[i];
            }
        }
        // Storage of the mixed layer and the ice over the year, in W/m².
        let g = model.grid();
        let sst1 = model.sea_level_temperature_k();
        let ice1 = model.ice_m();
        for i in 0..g.len() {
            if model.land()[i] {
                continue;
            }
            let bd = band(g.center(i)[2]);
            let de = p.ocean_capacity * (sst1[i] - sst0[i])
                - p.ice_density * p.fusion * (ice1[i] - ice0[i]);
            seat.storage[bd] += g.area(i) * de / year_s;
        }
        let (mut north, mut south) = (0.0, 0.0);
        for i in 0..g.len() {
            if !model.land()[i] {
                let a = g.area(i) * km2 * model.ice_fraction()[i];
                if g.center(i)[2] >= 0.0 {
                    north += a;
                } else {
                    south += a;
                }
            }
        }
        println!(
            "{:2} {g_t2:7.2} {g_asr:7.1} {g_olr:7.1} {north:6.2} {south:6.2}",
            year + 1
        );
    }
    all.print("ALL CELLS, means of the last year (W/m2, mm/day, C)", false);
    seat.print("SEA CELLS, means of the last year (W/m2, mm/day, C)", true);
}
