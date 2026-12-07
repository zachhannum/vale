# Hand-off of D 2f2 (#802): transport of heat by the rotational SD wind

Branch `feat/802-tuning-f2`, pushed, based on `bb01138a` (origin/isotherm/sd-model). No PR yet. Parent supervisor session: `session_01RsmJvhFzE2LZN6K3FPgsdW`. This file is not for commit.

## Commits

- `efaa4417` CPU: `crates/isotherm-sim/src/advection.rs` (new: `Corners`, `Streamfunction`, `Advection`), `air.rs` (psi_z from u2, psi_d from a Poisson solve of the vorticity of the lower-layer damped-mode wind, `Air::psi()`, `Air::heat_substeps(dt)` from psi on the damped-mode grid times the grid ratio), `preview.rs` (`transport_heat` after the update loop, before `transport_ocean_heat`; yearly stderr line with `ISOTHERM_LOG_TRANSPORT=1`), `setup.rs` (`moving_capacity = p_s c_p/g (1 − exp(−boundary_layer_m/H_s))`), memory tables of isotherm-sim, `model::F64_PER_CELL` +1, `Solver::krylov_bytes`. 6 unit tests in advection.rs pass. The band fit uses `min(90, 2n)` bands (90 was singular below grid 16).
- `3eeb0829` accessors for the GPU (`Advection::fit`, `Projection::tables`).
- `e1964b40` GPU port by a subagent (`crates/isotherm-gpu`: preview_model.wgsl kernels heat_prepare, heat_advect, heat_change, heat_bands, heat_fit, heat_apply; model.rs buffers; `GpuPreviewModel::heat_substeps()`; the CPU digest renewed). NOT YET RUN ON A GPU. `a_gpu_step_matches_the_cpu_step` now also asserts that the CPU and the GPU take the same count of sub-steps. GPU bytes per cell 596 → 732.
- `bee3ca60` WIP: SCIENCE.md section "Transport of heat by the wind" (after "Eddies of the zonal model"), and the humidity experiment `Humidity::prepare_with` behind `ISOTHERM_HUMIDITY_PSI` (rotational part of the edge wind from the corner fluxes of SURFACE_FACTOR·psi). Remove the env var before the PR: keep the experiment only if it helps (see below), else delete `prepare_with` and the branch in `start_water`.

Untracked scratch: `crates/isotherm-sim/tests/scratch_psi.rs` (the evidence for the Poisson choice; do not commit).

## Approved plan and supervisor answers

- Wind: psi = psi_z + psi_d with the Poisson solve (evidence: the geostrophic form f/(ε²+f²)·η matches the rotational wind poleward of 25° with correlation 0.98, but only 0.06 within 10°, where the rotational part has 67 % of the kinetic energy of wind_d in July). v_surface (divergent) left out.
- Scheme: corner fluxes as in the B flux of `Stencil::damped`, upwind flux form, ground and floes keep their balances, cap 32 sub-steps, CFL 0.8. Log the count and the largest share in the yearly print of one run (done on the CPU with `ISOTHERM_LOG_TRANSPORT=1`; put that output in the PR). Test that CPU and GPU take the same count (done, needs a GPU run).
- Band removal of the change of heat: approved. Report the removed share of the advective change in the PR (from the log line).
- Share of the column: use `boundary_layer_m` (1.5 km, share 0.163), not a new constant (supervisor answer 2). Done.
- Köppen: below 70 is acceptable in 2f2 with a floor of 66, if the PR shows that the loss is north of 50 N and comes from the cold summer North Atlantic (a table or map of the cells that change class, and the JJA SST bias of the North Atlantic). Do not tune the heat depth or the diffusion to hide the Atlantic fault. 2h must reach 70.
- East China rain is a 2f3 item. 2f2 reports the east China (east of 100 E, 20-40 N) Köppen classes, temperature, and rain before and after, with the Earth Köppen map.
- Diffusion constants: retune only inside their ranges; the PR lists old and new values.
- Humidity: keep only if the six all-cell rain checks do not get worse in sum and east China gets wetter. Record the result either way.
- Ask the supervisor before each GPU job, report when it ends. Pictures (Earth T-bias DJF/JJA, Köppen, rain, and the Naos class map, before and after) go to the supervisor as file paths.

## Results so far (cold Earth runs at 32 on the CPU)

Base (bb01138a): `/home/zhannum/f2-out/base/` (earth.txt, checks/earth-32, regions.txt via the script). East China DJF bias +10.3 K, annual +8.0, rain 1.05 vs 3.10 mm/day, classes BSh 20, BWh 11, BWk 11, Aw 4 (ref Cfa 19, Cwa 10, Dwa 8). N America DJF +7.5, Europe DJF −3.2, Siberia DJF +9.0, NA SST 6.20 K, land_range 6.657, global_mean 1.472, koppen_main 70.185.

Sweep 1 (`/home/zhannum/f2-out/exp1/`, table.tsv, each run's regions.txt), all with boundary_layer_m share:

| run | EChina DJF | EChina yr | NAm DJF | Eur DJF | Sib DJF | global | land_range | NA SST | koppen_main | met |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| a0 (defaults) | +7.75 | +7.29 | +7.99 | −0.89 | +2.53 | 1.371 | 5.885 | 4.338 | 66.88 | 28/62 |
| d0 0.7e6 | +7.18 | +7.17 | +7.41 | −1.28 | +0.21 | 1.263 | 6.193 | 4.569 | 67.76 | 26 |
| d0 0.6e6 | +6.70 | +7.00 | +6.99 | −1.50 | −1.43 | 1.193 | 6.489 | 4.684 | 67.86 | 26 |
| d0 1.0e6 | +8.07 | +7.35 | +8.32 | −0.64 | +3.87 | 1.429 | 5.811 | 4.211 | 66.32 | 27 |
| eddy_exponent 2.0 | +7.55 | +7.01 | +7.91 | −1.05 | +1.74 | 1.412 | 5.982 | 4.417 | 69.12 | 28 |
| eddy_exponent 3.0 | +7.88 | +7.46 | +8.03 | −0.79 | +3.05 | 1.342 | 5.799 | 4.304 | 65.92 | 28 |
| ref_gradient 4.5e-6 | +8.11 | +6.35 | +10.41 | +0.40 | +11.04 | 1.720 | 6.484 | 3.283 | 69.09 | 28 |
| ref_gradient 8.0e-6 | +6.64 | +7.79 | +5.73 | −1.21 | −3.69 | 1.090 | 6.870 | 5.046 | 66.02 | 25 |
| d0 0.7e6, exp 2.3 | +7.02 | +7.02 | +7.31 | −1.39 | −0.40 | 1.274 | 6.261 | 4.628 | 68.56 | 26 |
| d0 0.7e6, grad 8e-6 | +5.69 | +7.61 | +4.96 | −1.52 | −6.13 | 0.985 | 7.774 | 5.360 | 65.49 | 20 |

Leading candidate: eddy_exponent 2.0 (range 2 to 3, tuned). Sweep 2 around it runs now (`/home/zhannum/f2-out/exp2/`, file `/home/zhannum/f2-out/exp2.txt`: e20 with d0 0.8/1.0/1.2e6, exponent 2.2, ref_gradient 5.5/7.0e-6). Sweeps 1 and 2 use the committed code (64 bands for the fit at grid 32). The first share sweep (`/home/zhannum/f2-out/s15 … s35`, `s25d06`, `eddy`, `v1`) used 90 bands and an env-var share; it is only evidence for the choice of the share (full column: land_range 10.1, koppen 62; share 0.15: koppen 67.2).

Cause of the Köppen loss (for the PR): almost all north of 50 N, D → E and D → B (script `/home/zhannum/f2-scripts/koppen_diff.py base RUN`, run dirs under /home/zhannum/f2-out). The base North Atlantic is 5-8 K too cold in JJA; the advection brings that air into Europe (northern Europe 50-70 N July bias +0.8 K base → −8.5 K at share 0.2; script `/home/zhannum/f2-scripts/boreal.py`). The JJA SST bias of the North Atlantic still needs a number or map for the PR.

## Scripts and outputs

- `/home/zhannum/f2-scripts/run.sh NAME [ENV=VAL]` (EXTRA="--set k=v" for constants; BIN to choose the binary), `regions.py CHECKS_DIR` (east China, NA, Europe, Siberia, main checks), `maps.py CHECKS_DIR OUT_PREFIX LABEL` (T-bias DJF/JJA, rain, Köppen maps), `koppen_diff.py`, `boreal.py`. Python venv: `/tmp/py2f/bin/python`.
- Base pictures: `/home/zhannum/f2-out/pictures/earth-base-*.png`.
- Target dirs: `/home/zhannum/f2-target` (app runs; the sweep 2 binary), `/home/zhannum/f2-target-dev` (tests), `/home/zhannum/f2-target-gpu` (the GPU subagent), `/home/zhannum/f2-target-base` (base worktree `/home/zhannum/f2-base`, at bb01138a).

## Next steps

1. Read sweep 2 (`/home/zhannum/f2-out/exp2/table.tsv`, run regions.py on each `RUN/earth-32`), choose the diffusion constants (inside ranges), set them in `model.rs` defaults, and mark them in SCIENCE.md (sections "Transport of moist static energy" and "Constants of the experiments").
2. Humidity experiment: one run with `ISOTHERM_HUMIDITY_PSI=1` and the chosen constants (binary from `/home/zhannum/f2-target-dev` has the experiment; rebuild after the constants). Compare the six precip_cells/pattern checks and east China rain. Keep or delete, then remove the env var (a kept version needs a GPU port too).
3. Ask the supervisor for a GPU grant; run `DISPLAY=:99 cargo test --release -p isotherm-gpu --test preview -- --ignored` (at least `a_gpu_step_matches_the_cpu_step`, `a_gpu_month_matches_the_cpu`, the wind/pressure spline test, the restore test) and `--test run -- --ignored a_gpu_year_matches_the_cpu_at_the_sizes_of_the_preview`. Report when done.
4. Update the app memory tables (`crates/isotherm-app/src/memory.rs` tests `the_memory_of_a_run_is_the_table_of_the_design`, `the_memory_of_a_gpu_run_is_the_table_of_the_design`, finished-run table) and the tables in `docs/isotherm/DESIGN.md` (~lines 130-140). Add the heat transport to DESIGN.md if it describes the SD step.
5. Gallery worlds and Naos (copy `/home/zhannum/wcl-share/Naos.gpkg`, never write it): stability within 30 years, the locked world (no new drift, Lv·P ≤ surface light test), the Naos class map before/after (commands in the PR body of #820).
6. Pictures before/after to the supervisor (paths). One cold Earth run with `ISOTHERM_UPDATE_LAST=1` of the final code from a fresh build, with `ISOTHERM_LOG_TRANSPORT=1` for the sub-step log.
7. fmt, clippy, tests of isotherm-sim, isotherm-gpu, isotherm-app; rebase on origin/isotherm/sd-model; PR into isotherm/sd-model with "Refs #802", listing every check worse than base last-32.txt, the Köppen scores, the east China table, the Köppen loss analysis, the removed share, the old and new diffusion constants; CI green; do not merge.
