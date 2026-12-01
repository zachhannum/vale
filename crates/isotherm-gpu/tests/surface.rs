//! The surface step of the GPU model against the CPU. The CPU model of the
//! Earth preset at grid 32 with core 16 runs some steps. Then `step_air` gives
//! the air of each cell. The GPU takes the same state, blocks, means, and air,
//! and runs one surface step, as the CPU does after it.
//!
//! Run them with `DISPLAY=:99 cargo test -p isotherm-gpu --test surface -- --ignored`.

#![allow(clippy::needless_range_loop)]

use std::sync::OnceLock;

use isotherm_gpu::physics::GpuPhysics;
use isotherm_gpu::surface::{GpuSurface, out};
use isotherm_gpu::{Gpu, GpuCoupling};
use isotherm_sim::atmos::Physics;
use isotherm_sim::coupling::Downscale;
use isotherm_sim::dycore::vertical::Levels;
use isotherm_sim::{Grid, Model, Params};

const FACE: usize = 32;
const CORE: usize = 16;
const WARM_UP_STEPS: usize = 30;

fn gpu() -> &'static Gpu {
    static GPU: OnceLock<Gpu> = OnceLock::new();
    GPU.get_or_init(|| {
        let gpu = Gpu::new(true).expect("the GPU tests need a wgpu adapter");
        eprintln!("adapter: {} ({:?})", gpu.info.name, gpu.info.backend);
        gpu
    })
}

/// The CPU and the GPU after the same surface step, in f64.
struct Case {
    dt: f64,
    cap_land: f64,
    cap_sea: f64,
    latent: f64,
    land: Vec<bool>,
    /// The state before the step.
    before: Fields,
    cpu: Fields,
    gpu: Fields,
    /// The light that the surface absorbed and the heat that melted the snow
    /// of the GPU, and the precipitation.
    sw: Vec<f64>,
    melt: Vec<f64>,
    precip: Vec<f64>,
    spill_water: Vec<f64>,
    /// The carry of the blocks.
    cpu_carry: Vec<[f64; 2]>,
    gpu_carry: Vec<[f64; 2]>,
}

/// The state and the fluxes of the cells.
#[derive(Clone, Default)]
struct Fields {
    temperature: Vec<f64>,
    ground: Vec<f64>,
    ice: Vec<f64>,
    ice_fraction: Vec<f64>,
    snow: Vec<f64>,
    soil: Vec<f64>,
    lai: Vec<f64>,
    canopy: Vec<f64>,
    t2m: Vec<f64>,
    evaporation: Vec<f64>,
    snowfall: Vec<f64>,
    runoff: Vec<f64>,
    flux: Vec<f64>,
}

fn case() -> &'static Case {
    static CASE: OnceLock<Case> = OnceLock::new();
    CASE.get_or_init(build_case)
}

fn build_case() -> Case {
    let world = isotherm_import::earth().expect("the Earth preset");
    let mut model = Model::with_core(&world, FACE, Params::earth(), CORE);
    for _ in 0..WARM_UP_STEPS {
        model.step();
    }
    model.step_air();
    let n = model.grid().len();
    let before = Fields {
        temperature: model.state().temperature.clone(),
        ground: model.state().ground.clone(),
        ice: model.state().ice.clone(),
        ice_fraction: model.state().ice_fraction.clone(),
        snow: model.state().snow.clone(),
        soil: model.water().soil.clone(),
        lai: model.water().lai.clone(),
        canopy: model.water().canopy.clone(),
        ..Fields::default()
    };

    // The GPU takes the inputs before the CPU step changes them.
    let core = Grid::new(CORE);
    assert_eq!(model.atmosphere().core_grid().n(), CORE);
    let physics = GpuPhysics::new(
        gpu(),
        core.len(),
        &Levels::sigma(Levels::plan_eta(16), 1.0e5),
        &Physics::earth(),
    )
    .expect("the physics");
    let downscale = Downscale::new(model.grid(), &core, model.setup());
    let coupling = GpuCoupling::new(
        gpu(),
        model.grid(),
        &core,
        model.setup(),
        &downscale,
        &physics,
        None,
    )
    .expect("the coupling");
    let surface = GpuSurface::new(gpu(), &coupling, model.grid(), model.setup()).expect("surface");
    coupling.write_blocks(model.blocks(), &vec![0.0; core.len()]);
    coupling.write_means(model.atmosphere().means());
    coupling.write_air(model.cell_air());
    coupling.upload_surface(model.state(), model.water(), &vec![0.0; n]);
    coupling.set_step(model.setup().dt, 1.0);
    surface.run();
    coupling.run(&["carry_blocks"]);
    let outputs = surface.read_outputs();
    let state = surface.read_state();
    let (gpu_flux, gpu_evap) = surface.read_fluxes(&coupling);
    let gpu_carry = coupling.read_blocks();

    model.step_surface();
    let col = |k: usize| -> Vec<f64> {
        (0..n)
            .map(|i| f64::from(outputs[k * n + i]))
            .collect::<Vec<_>>()
    };
    let cpu = Fields {
        temperature: model.state().temperature.clone(),
        ground: model.state().ground.clone(),
        ice: model.state().ice.clone(),
        ice_fraction: model.state().ice_fraction.clone(),
        snow: model.state().snow.clone(),
        soil: model.water().soil.clone(),
        lai: model.water().lai.clone(),
        canopy: model.water().canopy.clone(),
        t2m: model.air_2m_k().to_vec(),
        evaporation: model.evaporation().to_vec(),
        snowfall: model.snowfall_mm_day().to_vec(),
        runoff: model.runoff_mm_day().to_vec(),
        flux: model.air_flux().to_vec(),
    };
    let gpu_fields = Fields {
        temperature: state.temperature,
        ground: state.ground,
        ice: state.ice,
        ice_fraction: state.ice_fraction,
        snow: state.snow,
        soil: state.soil,
        lai: state.lai,
        canopy: state.canopy,
        t2m: col(out::T2M),
        evaporation: gpu_evap.iter().map(|&x| f64::from(x)).collect(),
        snowfall: col(out::SNOWFALL),
        runoff: col(out::RUNOFF),
        flux: gpu_flux.iter().map(|&x| f64::from(x)).collect(),
    };
    let p = &model.setup().params;
    let gb = &gpu_carry;
    let cb = model.blocks();
    Case {
        dt: model.setup().dt,
        cap_land: p.land_capacity,
        cap_sea: p.ocean_capacity,
        latent: p.ice_density * p.fusion,
        land: model.land().to_vec(),
        before,
        cpu,
        gpu: gpu_fields,
        sw: col(out::SW),
        melt: col(out::MELT),
        precip: col(out::PRECIP),
        spill_water: col(out::WATER_OUT),
        cpu_carry: (0..core.len())
            .map(|c| [cb.carry_e[c], cb.carry_w[c]])
            .collect(),
        gpu_carry: (0..core.len())
            .map(|c| [gb.carry_e[c], gb.carry_w[c]])
            .collect(),
    }
}

/// How many cells differ by more than `abs + rel |cpu|`, and the worst cells
/// in the units of the tolerance. Returns the share of the cells within it.
fn compare(name: &str, cpu: &[f64], gpu: &[f64], per: usize, abs: f64, rel: f64) -> f64 {
    let len = cpu.len() / per;
    let mut worst: Vec<(f64, usize, f64, f64)> = Vec::new();
    let (mut max_diff, mut bad) = (0.0f64, 0usize);
    for i in 0..len {
        let mut cell_ratio: f64 = 0.0;
        let mut pair = (0.0, 0.0);
        for k in 0..per {
            let (c, g) = (cpu[i * per + k], gpu[i * per + k]);
            let diff = (c - g).abs();
            let ratio = diff / (abs + rel * c.abs());
            max_diff = max_diff.max(diff);
            if ratio >= cell_ratio {
                cell_ratio = ratio;
                pair = (c, g);
            }
        }
        if cell_ratio.is_nan() || cell_ratio > 1.0 {
            bad += 1;
        }
        worst.push((cell_ratio, i, pair.0, pair.1));
    }
    worst.sort_by(|a, b| b.0.total_cmp(&a.0));
    let share = 1.0 - bad as f64 / len as f64;
    eprintln!(
        "{name}: {:.3} % within abs {abs:e} + rel {rel:e}, max diff {max_diff:.3e}; worst cells: {}",
        100.0 * share,
        worst
            .iter()
            .take(3)
            .map(|(r, i, c, g)| format!("#{i} cpu {c:.6e} gpu {g:.6e} ({r:.2}x)"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    share
}

const SHARE: f64 = 0.995;

#[test]
#[ignore = "gpu"]
fn the_surface_state_matches_the_cpu() {
    let c = case();
    let (n_land, n_floe) = (
        c.land.iter().filter(|&&l| l).count(),
        (0..c.land.len())
            .filter(|&i| !c.land[i] && c.before.ice[i] > 0.0)
            .count(),
    );
    eprintln!(
        "cells {}: land {n_land}, floes {n_floe}, open sea {}",
        c.land.len(),
        c.land.len() - n_land - n_floe
    );
    assert!(n_floe > 0, "the test needs sea ice");
    let (a, g) = (&c.cpu, &c.gpu);
    let shares = [
        compare(
            "temperature of the sea",
            &a.temperature,
            &g.temperature,
            1,
            2e-3,
            0.0,
        ),
        compare("ground", &a.ground, &g.ground, 1, 2e-3, 0.0),
        compare("ice thickness", &a.ice, &g.ice, 1, 1e-3, 1e-3),
        compare("ice cover", &a.ice_fraction, &g.ice_fraction, 1, 1e-3, 1e-3),
        compare("snow", &a.snow, &g.snow, 4, 2e-3, 1e-4),
        compare("soil water", &a.soil, &g.soil, 1, 2e-3, 1e-4),
        compare("leaf area", &a.lai, &g.lai, 1, 1e-4, 1e-4),
        compare("canopy", &a.canopy, &g.canopy, 1, 1e-4, 1e-4),
        compare("temperature at 2 m", &a.t2m, &g.t2m, 1, 2e-3, 0.0),
        compare("evaporation", &a.evaporation, &g.evaporation, 1, 2e-9, 1e-3),
        compare("snowfall", &a.snowfall, &g.snowfall, 1, 2e-9, 1e-3),
        compare("runoff", &a.runoff, &g.runoff, 1, 2e-9, 1e-3),
        compare("flux into the air", &a.flux, &g.flux, 1, 0.1, 1e-3),
    ];
    let carry = |k: usize| -> (Vec<f64>, Vec<f64>) {
        (
            c.cpu_carry.iter().map(|x| x[k]).collect(),
            c.gpu_carry.iter().map(|x| x[k]).collect(),
        )
    };
    let (ce, ge) = carry(0);
    let (cw, gw) = carry(1);
    let carries = [
        compare("carry of energy", &ce, &ge, 1, 100.0, 1e-3),
        compare("carry of water", &cw, &gw, 1, 1e-4, 1e-3),
    ];
    for (k, s) in shares.iter().chain(&carries).enumerate() {
        assert!(
            *s >= SHARE,
            "field {k}: only {:.2} % of the cells match",
            100.0 * s
        );
    }
}

#[test]
#[ignore = "gpu"]
fn the_balance_of_the_surface_step_closes_in_f32() {
    let c = case();
    let (b, g) = (&c.before, &c.gpu);
    let n = c.land.len();
    let eps = f64::from(f32::EPSILON);
    let (mut land_w, mut land_e, mut sea_e) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..n {
        let precip = c.precip[i];
        if c.land[i] {
            // The water: what the soil and the snow gained and the cell gave
            // away equals the rain and the snow that fell.
            let mean = |s: &[f64]| s[i * 4..i * 4 + 4].iter().sum::<f64>() / 4.0;
            let stored = g.soil[i] - b.soil[i] + mean(&g.snow) - mean(&b.snow);
            let given = c.dt * (g.evaporation[i] + g.runoff[i]);
            let scale = g.soil[i] + b.soil[i] + mean(&g.snow) + mean(&b.snow) + c.dt * precip;
            land_w.push(((stored + given - c.dt * precip).abs(), 8.0 * eps * scale, i));
            // The heat of the ground: the ground and the snow melt took what
            // the light gave less the flux into the air.
            let air = g.flux[i] - 3.34e5 * g.snowfall[i];
            let heat = c.cap_land * (g.ground[i] - b.ground[i]) + c.melt[i];
            let net = c.dt * (c.sw[i] - air);
            let scale = c.cap_land * b.ground[i] + c.dt * (c.sw[i].abs() + air.abs());
            land_e.push(((heat - net).abs(), 8.0 * eps * scale, i));
        } else if b.ice[i] <= 0.0 {
            // The heat of the sea: the slab and the ice that it froze.
            let heat = c.cap_sea * (g.temperature[i] - b.temperature[i]) - c.latent * g.ice[i];
            let net = c.dt * (c.sw[i] - g.flux[i]);
            let scale = c.cap_sea * b.temperature[i] + c.dt * (c.sw[i].abs() + g.flux[i].abs());
            sea_e.push(((heat - net).abs(), 8.0 * eps * scale, i));
        }
    }
    for (name, v) in [
        ("water of land cells", &land_w),
        ("heat of land cells", &land_e),
        ("heat of open sea cells", &sea_e),
    ] {
        let bad: Vec<_> = v.iter().filter(|x| x.0 > x.1).collect();
        let mut worst: Vec<_> = v.iter().collect();
        worst.sort_by(|a, b| (b.0 / b.1).total_cmp(&(a.0 / a.1)));
        eprintln!(
            "{name}: {} of {} cells close within 8 eps of their magnitudes; worst: {}",
            v.len() - bad.len(),
            v.len(),
            worst
                .iter()
                .take(3)
                .map(|x| format!("#{} residual {:.3e} (limit {:.3e})", x.2, x.0, x.1))
                .collect::<Vec<_>>()
                .join(", ")
        );
        assert!(!v.is_empty());
        let share = 1.0 - bad.len() as f64 / v.len() as f64;
        assert!(share >= SHARE, "{name}: only {:.2} % close", 100.0 * share);
    }
    let _ = &c.spill_water;
}
