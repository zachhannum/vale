# Draft: Isotherm with the statistical-dynamical air only

This file is a temporary draft. It is removed before any merge. Nothing here is applied to the live issues until the user approves.

The direction: retire the primitive-equation core, keep the statistical-dynamical (SD) air model of grid 32 as the only air model, add a diagnostic finishing step on the fine terrain once a month, and tune the SD model with a fast loop of experiments. Experiments confirm the direction. Placeholders in the form `[[X: ...]]` wait for numbers from the experiments session.

## 1. Inventory

Open issues with the label `isotherm` (16), the closed phase issues, and the open draft PRs.

| Issue | Title | What it is | Effect of the direction |
| --- | --- | --- | --- |
| #647 | Epic: Isotherm version 1 | The epic with the phase table | Rewrite the rows of phases 3 and 7 and one principle. |
| #637, #638, #639 | Phases 0, 1, 2 | Closed | None. |
| #640 | Phase 3: Circulation and water | Tier 2, the Köppen score of 70 %, the checks in CI | Rewrite: the SD air is the only air, the finishing step is in the phase, and all checks run in CI at the simulation grid. Stays open. |
| #764 | Find and fix the errors of the Earth preset with the new air model | The tuning task of the core, parts 1 to 4 | Close as replaced. The new tuning task of the SD model takes its targets. The findings of part 1 carry over as a separate task. |
| #795 (PR) | Fix the cold bias of the polar regions (part 4 of #764) | Paused draft: sea-ice drift, the surface layer of Viterbo, the melt albedo | Decision for the user. Recommendation: close the PR, and port the drift and the melt albedo to the shared sea ice in a new task (section 2.4). |
| #785 | Show the wind, the pressure, and the temperature at 850, 500, and 250 hPa, and the clouds by height | Level pickers that read the 16 levels of the core | Close. The SD air has no pressure levels. Section 2.2 offers a smaller rewrite as an option. |
| #779 | Spike: run the model in the background on iOS | Spike, finished: its last comment says that the spike is done | Close as done. |
| #786 (PR) | Spike prototype of the background run | Draft, do not merge | Close with #796. |
| #796 | Continue a run in the background on iOS and iPadOS | The feature from the spike, for runs of over an hour | Close. An SD run takes about 2 minutes on an iPhone. Two of its fixes stay as a small new task (section 2.3, task G). |
| #727 | Show a climograph of the point | Point panel | Keep. The climograph reads the finished values at the point. |
| #728 | Show this world in the climate of each preset on its tile | Short runs on the coarse grid | Keep. Shorter runs now. |
| #684 | Export the Köppen-Geiger classes as GeoJSON | Phase 4 | Keep. Add one line: the classes come from the finished fields. |
| #687 | Export the other outputs as GeoJSON, GeoPackage, and to a Vale project | Phase 4 | Keep. Add one line: contours come from the finished fields. |
| #729 | Export the fields as GeoTIFF | Phase 4 | Keep. The resolution option reads the finished fields. |
| #641 | Phase 4: Vector export | Phase issue | Keep. |
| #642 | Phase 5: Other worlds | Phase issue | Keep. Add one line: each regime of the SD air is tested on the gallery worlds. |
| #644 | Phase 6: Presentation | Phase issue | Keep. |
| #645 | Phase 7: Detailed model | Tier 3 | Rewrite: the two-layer shallow-water winds become an option to study, not an item; the 80 % target applies to the SD model. |
| #646 | Phase 8: Version 1 release | Phase issue | Keep. |

No open issue tracks the land areas with 0 mm of rain a year. A new task does (section 2.3, task B).

## 2. The reworked plan

### 2.1 Issues to close, with the closing comment

#### #764

Closing comment:

> The project retires the primitive-equation core. The statistical-dynamical model of grid 32 becomes the only air model, so the targets of this task at 64, 128, and 256 no longer apply.
>
> These results of the parts of this task stay:
>
> - Part 2 (#793) and part 3 (#794) fixed the ocean, which both air models share: the current around Antarctica, the Ekman heat transport of Codron (2012), the bottom friction that depends on the depth, and the eddy diffusivity of Roach et al. (2018).
>
> - After #794, the SD model at 32 has a global mean error of 0.20 K, a Köppen score of 57.2 % in the main classes, and a yearly SST error of 2.99 K. The North Atlantic is 7.5 K too cold at 32.
>
> - The findings of part 1 about the radiation and the clouds go to #[[NEW-E]] as findings, not as code.
>
> - The drift of the sea ice of part 4 goes to #[[NEW-F]].
>
> The tuning of the SD model continues in #[[NEW-D]].

#### #785

Closing comment:

> The project retires the primitive-equation core, which computed the 16 levels that this task reads. The statistical-dynamical air has no pressure levels, so the level picker has no data. A later task can show the upper layer of the two-layer air or the cloud bands, if the SD model computes them.

#### #779

Closing comment:

> The spike is done. Its answers are in the comment above. The project retires the primitive-equation core, so a run takes minutes and not hours, and the feature #796 is closed. The findings stay here for a later need.

#### #796 and the draft PR #786

Closing comment on #796:

> The project retires the primitive-equation core. An SD run at 32 takes about 5 s for each model year on an iPhone and becomes stable after about 21 years, so a full run takes about 2 minutes. A background task with its prompts and its Live Activity is no longer needed. Two faults that the spike found stay, in #[[NEW-G]]: the save on leaving runs on the main thread, and the app can write a failed run over a good run. The prototype of #786 is closed with this issue.

Closing comment on PR #786:

> Closed with #796. The branch stays for reference.

### 2.2 Issues to rewrite, with the new body

#### #640 Isotherm phase 3: Circulation and water (new body)

This phase adds tier 2 of the model: winds, humidity, rain and snow, soil water, ocean currents, and clouds. With these outputs, the Köppen-Geiger classes become possible.

The air of tier 2 is the statistical-dynamical (SD) model on the simulation grid. A finishing step adds the detail of the terrain once a month.

This phase is done when all of these are true:

- Winds, pressure, rain, snow, soil water, currents, and clouds show in the Layers panel, and the winds, the currents, and the rivers show as overlays.

- A slow rotator and a tidally locked world get their own circulation regime.

- The Köppen-Geiger classes show as a layer, with their share of the land in the Legend panel and the class of the point in the Point panel.

- The finishing step gives the temperature and the rain at the resolution of the finishing grid, with the rain shadow of mountains.

- A CI job scores the Earth preset against the maps of Beck et al. (2023) at the simulation grid, and 70 % of land cells agree.

- The precipitation, the pressure, the winds, the clouds, the sea surface temperature, and the currents of the Earth preset pass their checks against observations in CI, and so do the temperature over land, the Arctic sea ice in September, and the regional checks.

- No land area of a custom world gets 0 mm of rain a year from a fault of the model.

The tasks are the sub-issues of this issue, in the suggested order.

#### #645 Isotherm phase 7: Detailed model (new body)

This phase adds tier 3 of the model.

This phase is done when all of these are true:

- A deep ocean option with a few layers exists, as an experimental feature.

- Tides follow the bathymetry.

- The energy balance of the Run panel shows whether the planet is in balance, warming, cooling, or in a runaway greenhouse. A runaway stops the run, and the run capsule shows "Runaway · year N".

- The Earth preset reaches 80 % agreement in CI.

- Each check of the Earth preset against observations has a stricter target than in phase 3.

The tasks of this phase are not issues yet. The earlier phases change their details, so each task becomes a sub-issue when the phase starts. These are the planned tasks:

- Add the deep ocean option

- Add tides over the bathymetry

- Add the runaway test and the Runaway state of the run capsule

- Study a two-layer shallow-water model for the winds of the SD air, if the regional checks show that the diagnostic winds limit the score

#### #647 Epic (changed lines only)

- Principle "Each step of the model has a CPU reference and a test. A run gives the same result at each frame rate and quality setting." becomes: "Each step of the model has a CPU reference and a test. A run gives the same result at each frame rate."

- Row of phase 3: "Winds, rain, currents, and clouds run on the statistical-dynamical air, a finishing step adds the detail of the terrain, and the Köppen classes of the Earth preset agree with 70 % of land cells."

- Row of phase 7: "Tier 3 of the model runs, and the Earth preset reaches 80 %."

#### #684, #687, #729 (one added line each)

- #684: "The classes come from the finished temperature and rain of the finishing step."

- #687: "Contours and isobands of the temperature and the rain come from the finished fields."

- #729: "The GeoTIFF of the temperature and the rain holds the finished fields. Its resolution is at most the resolution of the finishing grid."

#### Option for #785, if the user wants to keep it

Title: "Show the clouds by height". The task keeps only the cloud picker (Total, Low, Middle, High), if the SD clouds of Slingo (1987) give the three bands. `[[EXP: does the SD cloud scheme compute low, middle, and high cloud separately?]]`

### 2.3 New issues

The order below is the suggested order of the work. All go under phase 3 (#640). Suggested order: B, E, I, D, with A, G, and H in parallel, then C and F.

#### Task A: Retire the primitive-equation core

Phase 3. Branch `chore/<n>-retire-core`.

The project keeps one air model, the statistical-dynamical (SD) model. This task removes the primitive-equation core and everything that serves only the core: the code in `crates/isotherm-sim/src/atmos/` and `crates/isotherm-sim/src/dycore/`, the coupling of the model grid to the core grid, the GPU code of the core, its tests, its CI steps, its app choices, and its text in the documents.

The quality setting keeps its names Coarse, Medium, Fine, and Finest. They set the resolution of the finishing step of #[[NEW-C]], not the grid of the simulation. The simulation grid is 32 for every quality. A grid of 64 costs about 100 s for each model year on the desktop, mostly in the gyre solve, so it waits for task H. Until #[[NEW-C]] lands, the quality setting shows only the simulation grid.

The world files of runs at 64, 128, and 256 still open. Their saved result shows, and a new run uses the SD model.

This task is done when all of these are true:

- The workspace has no code of the core: no `atmos/` or `dycore/` module in `isotherm-sim`, no core shaders (`core_common.wgsl`, `core_dyn.wgsl`, `core_sums.wgsl`, `core_tracer.wgsl`, `modes.wgsl`, `physics.wgsl`, `physics_couple.wgsl`, `coupling.wgsl`, or the parts of them that only the core uses) and no `core/` module in `isotherm-gpu`, and no flag `--core` in `isotherm-app`.

- The tests and the manual tests of the core are removed. The tests of the SD model, the ocean, the sea ice, the rivers, and the classes pass on the CPU and on the GPU.

- The device measure times only the SD model. It gives the time of a model year within a factor of 2 of a real run on the desktop and on an iPhone. A unit test proves the scaling.

- The memory table of `docs/isotherm/DESIGN.md` and its unit test count only the SD model.

- The app never starts a run of the core. A world file with a result of the core opens, shows its result, and starts a new run with the SD model. A test proves this.

- The margins of the core (`CORE_MARGINS`) and the last values of 64, 128, and 256 are removed. The checks at the simulation grid have no margin, because the SD run is deterministic.

- The legend of a result no longer says "Preview".

- `docs/isotherm/DESIGN.md` and `docs/isotherm/SCIENCE.md` describe only the SD model, as section 3 of the draft of this plan gives.

- `CLAUDE.md` no longer names the core or the local GPU runs at 64, 128, and 256.

- The PR gives the drop of the lines of code of `isotherm-sim` and `isotherm-gpu`. The candidate files hold about 16,500 lines: 9,369 in `atmos/`, `dycore/`, and `coupling.rs` of `isotherm-sim`, 3,543 in `core/`, `coupling.rs`, and `physics.rs` of `isotherm-gpu`, and 3,591 in the core shaders. Some of them can serve the SD model, and the task keeps those parts.

#### Task B: Find and fix the land areas with 0 mm of rain a year

Phase 3. Branch `fix/<n>-zero-rain`. Do this task early, before the tuning.

Users see large land areas with 0 mm of rain a year on custom worlds. On Earth, only the driest deserts get less than 10 mm a year, and even they get some rain in most years. A large area at exactly 0 mm comes from a fault of the model, not from the climate.

The fault is in the SD air. Its rain is the excess of the humidity over 0.81 of the saturation humidity, plus the rain of the upslope wind. Below a relative humidity of 0.81, a cell gets no rain, its soil dries, and the cell stays dry. On the Earth preset at 32, 7.1 % of the land gets less than 1 mm a year, and on the world Naos also 7.1 %.

A fix that the experiments tested: a spread of the humidity inside the cell after Smith (1990), with a width `w`, so a part of the cell saturates below the mean threshold. With `w = 0.3`, the Earth preset at 32 gives 59.8 % in the main Köppen classes (from 57.2 %), 29.9 % in the 30 classes (from 27.2 %), and 2.5 % of the land below 1 mm a year, but the error of the global mean grows from 0.20 K to 0.55 K. With `w = 0.5`, Naos goes from 7.1 % to 1.6 %. The width needs a published range.

The fix is partial. The interiors of the continents, for example the US Great Plains, stay dry because the transport of the SD air brings too little water vapor. Task I covers that cause.

The rain of Naos also shows the edges of the cube faces.

This task is done when all of these are true:

- The PR names the cause of the 0 mm areas and the change that fixes it.

- The rain of the SD air uses a spread of the humidity inside the cell, after Smith (1990), with a width inside a published range, on the CPU and in `preview_model.wgsl`. The GPU matches the CPU.

- On Naos, less than 2 % of the land gets less than 1 mm a year, after a run until it is stable.

- The rain of Naos shows no step at the edges of the cube faces. The PR names the cause.

- On the Earth preset, the share of the land with less than 10 mm a year is within a factor of 2 of its share in the climatology of Beck et al. (2023).

- The Köppen score and the checks of the Earth preset at the simulation grid do not get worse than their last values.

- A unit test covers the fixed code.

#### Task C: Add the finishing step on the fine terrain

Phase 3. Branch `feat/<n>-finishing-step`. Plan the open decisions below with a planning subagent before the first edit.

The SD model runs on a coarse grid. A cell at 32 is about 300 km wide on the Earth, so a mountain range is one or two cells, and its rain shadow is lost. The finishing step adds the detail of the terrain once a month, from the monthly means of the run. It does not feed back into the simulation.

`isotherm-sim` already gives the temperature at the resolution of the terrain, with a spline over the cells and the lapse rate, and the snow and ice cover on the coldest texels. The finishing step extends this:

- The temperature at the height of each point of the finishing grid, from the lapse rate, as today.

- The orographic rain and the rain shadow from the linear model of Smith and Barstad (2004), with the monthly low wind and the moist stability of the SD model. The model solves a linear equation in Fourier space on each face of the cube, with a margin from the next faces.

- The snow from the finished temperature and rain.

- Other cheap detail, chosen in the plan of this task. Examples are the humidity by height and the cooler coast where the sea is cold.

The quality setting gives the resolution of the finishing grid: Coarse, Medium, Fine, and Finest are 32, 64, 128, and 256 cells on each face, or the resolution of the terrain if it is smaller.

Open decisions for the plan of this task:

- Water budget. Recommendation: the finished rain keeps the yearly rain of each cell of the simulation grid, and the finishing step moves the rain inside the cell. The water budget and the score at the simulation grid then do not change. The other choice is a free field, which can move rain across cells but changes the budget.

- The part of the orographic rain that the SD model already gives on its grid, so that the finishing step does not count it twice.

- The time of the step on an iPhone at Finest, and whether it runs on the GPU.

Evidence of the prototype at 128 from 32, on the Earth preset: the Köppen score of the main classes was 55.5 % with no detail, 56.7 % with the lapse rate, and 55.1 % with the lapse rate and the orographic rain, all inside the noise margin of 4.3 points. The orographic rain moved the yearly rain of western Argentina from 2.01 to 1.63 mm a day, against 1.37 mm a day in the observations. The errors of the coarse grid decide the score, so this task follows tasks B, D, and I in value, but it can run at the same time.

This task is done when all of these are true:

- At the end of each month of a run, the finishing step gives the temperature, the rain, and the snow on the finishing grid of the quality setting. The layers, the Point panel, the legend, and the Köppen layer read the finished values.

- The orographic rain follows Smith and Barstad (2004), and a unit test compares it with the analytic answer of their paper for a Gaussian hill.

- The rain shadow shows in the Earth preset: the yearly rain east of the southern Andes, at 40 to 50° S, is less than a third of the rain west of them, at the Fine quality.

- The finished rain keeps the water budget as the plan decides, and a unit test proves it.

- The step for one month at Finest takes at most 1 s on an iPhone 16 and at most 0.2 s on the desktop. A prototype at 128 from the SD model at 32 took about 60 ms a month on the desktop: 22 ms for the interpolation and 39 ms for the rain of Smith and Barstad.

- The CPU and the GPU give the same finished values within the tolerance of the other outputs, if the step runs on the GPU.

- The checks of the land points against the 1° climatology use the finished values, and the RMS error of the yearly temperature of the land points is not worse than its last value. The check of the land precipitation gets a version on the 1° points.

- A world file saved before this change opens, and a new run gives the finished values.

- `docs/isotherm/SCIENCE.md` gives the equations of the finishing step with their sources. `docs/isotherm/DESIGN.md` describes the quality setting as the resolution of the finishing grid.

- The iPad layout, the iPhone layout, and the desktop layout show the quality setting with touch-size controls.

#### Task D: Tune the SD model with a fast loop of experiments and regional checks

Phase 3. Branch `feat/<n>-tune-sd`. This task takes over the targets of #764 for the SD model.

An SD run at 32 takes about 9 s for each model year on the desktop CPU, so a run of 30 years takes about 5 minutes, and the 8 cores of the desktop can run 8 experiments at once. This task builds a loop that runs many experiments with constants inside their published ranges, scores each run, and keeps the best set. The fixes of the physics come first, and the constants second, as in #764.

Each constant of the loop has a published range. Three closure constants of the SD model have no published range: `[[EXP: names of the three constants]]`. For each of them, the task finds a source, or derives a range from a published relation, or asks the user to accept it as a tuned constant with the range of the loop.

These regional checks are added to the checks of the Earth preset, from the climatology of Beck et al. (2023) over land and ERA5 over the sea:

- The Deccan monsoon: the rain of June to September over the Deccan plateau, and the share of the yearly rain in those months.

- The US Great Plains: the yearly rain and its gradient from east to west.

- Patagonia and western Argentina: the yearly rain east of the Andes from 35 to 50° S.

- Northeast Brazil: the yearly rain and the month of its peak.

- The North Atlantic: the yearly SST from 40 to 65° N. The SD model at 32 is 7.5 K too cold there, and the same ocean is within 0.3 K under the core.

- The northern subtropical high and the trade edge: the latitude of the high and of the change of sign of the zonal wind, in January and July. These exist as global checks, and this task adds them for each hemisphere.

Known faults of the SD model that are in scope: the coastal winds are too weak, and the error of the global mean was about 1.2 K before #794 and 0.20 K after it. The Earth preset at 32 does not become stable within 30 years. The Deccan monsoon is weak and late, the Great Plains are dry, and the North Atlantic is about 6 K too cold.

This task is done when all of these are true:

- A command runs a set of experiments at the simulation grid in parallel, each with its own constants, and writes one table with the score, each check, and each regional check of each run. `docs/isotherm/DESIGN.md` gives the command.

- Each constant that the loop changes is inside the range of its source, and `docs/isotherm/SCIENCE.md` gives the source and the range. A constant with no published range is marked as tuned, with the user's approval in the PR.

- The PR lists each error that the regional checks found, its cause in the model, and the change that fixed it. Each fix of the physics or of the code has a test.

- The regional checks run in the CI job of the Earth preset, and their last values come from the final run.

- The Köppen score of the main classes is at least 70 % at the simulation grid. `[[EXP: score after the experiments]]`

- The checks of the precipitation, the pressure, the winds, the clouds, the sea surface temperature, and the currents meet their first targets at the simulation grid, and so do the checks of the temperature over land and of the Arctic sea ice in September.

- The Earth preset at the simulation grid becomes stable within 30 years.

- The North Atlantic SST is within 2 K of ERA5 in the yearly mean.

- The other worlds of the gallery run until they are stable, with no failure, after the change.

- The last values come from one cold run of the final code with `ISOTHERM_UPDATE_LAST=1`.

#### Task E: Carry the findings of the radiation and the clouds over to the SD model

Phase 3. Branch `feat/<n>-sd-radiation`. Do this task before task D, or as the first part of it.

Part 1 of #764 found errors of the radiation and the clouds of the core. Three of the findings apply to any air model. The SD model uses the gray atmosphere of tier 1 and the clouds of Slingo (1987), so the code of the core does not carry over, only the findings:

- The shortwave reflectance of the clouds comes from the cloud water, not from a fixed value. The cloud water and the reflectance change together.

- The longwave has a window band, and ozone absorbs in the window band.

- The clear sky has a Rayleigh term and an aerosol term in the shortwave. The clear sky of the core reflected about 8 W/m² too much between 30° S and 45° N.

`[[EXP: clear-sky reflected shortwave, OLR, and the cloud effects of the SD model at 32, against the CERES values in the table of #764]]`

This task is done when all of these are true:

- The global means of the clear-sky OLR, the reflected clear-sky shortwave, and the longwave and the shortwave cloud effects of the Earth preset at the simulation grid are within 5 W/m² of the CERES values. The checks print these values.

- Each change follows a published source, which `docs/isotherm/SCIENCE.md` gives.

- Each change has a test, and the GPU matches the CPU.

- A change that removes a compensating error stays, and the PR names the pair and the next fix.

- The last values come from one cold run of the final code with `ISOTHERM_UPDATE_LAST=1`.

#### Task F: Move the drift and the melt albedo of the sea ice to the shared sea ice (only if the user picks this choice for #795)

Phase 3. Branch `feat/<n>-ice-drift`.

The draft PR #795 added a free drift of the sea ice with the wind (Thorndike and Colony 1982, with the cavitating fluid of Flato and Hibler 1992) and the melt albedo of Briegleb et al. (2004), on the CPU and the GPU, for the core. The sea ice is shared code. Without a motion, ice that survives a summer grows without a bound.

`[[EXP: thickness of the sea ice in the SD run at 32 after it is stable: the share of the volume in cells thicker than 10 m]]`

This task is done when all of these are true:

- The sea ice of the SD model drifts with the surface wind of the SD model, with the scheme of #795, on the CPU and the GPU.

- The melt albedo of Briegleb et al. (2004) applies to the floes.

- The tests of #795 (the pack that drifts into a corner of the coast for 365 days, and the melt albedo) pass with the SD winds.

- In the stable Earth run at the simulation grid, cells thicker than 10 m hold less than 10 % of the volume of the sea ice.

- The errors of the extent of the sea ice are not worse than their last values.

- `docs/isotherm/SCIENCE.md` gives the drift and the melt albedo with their sources.

#### Task G: Save the run off the main thread, and never save a failed run

Phase 3. Branch `fix/<n>-safe-save`.

The spike #779 found two faults. When the app leaves the foreground, it saves the run on the main thread, and iOS ended the app when the save took more than 10 s. A run that failed was written over the good run.

This task is done when all of these are true:

- The save on leaving takes the snapshot on the main thread and writes it on its own thread, inside `beginBackgroundTask` on iOS. It runs once for each leave.

- The app never writes a failed run. A unit test proves this.

- A GPU run pauses when the app leaves and continues when it returns, with no loss of work.

#### Task H: Make the gyre solve cheaper

Phase 3. Branch `feat/<n>-gyre-solve`.

At grid 64, a model year of the Earth takes 92 to 118 s on the desktop CPU and 99 s on the GPU. The gyre solve takes about 100 s of it. It solves the streamfunction with BiCGSTAB on a gyre grid of 128, and it runs on the CPU also in the GPU path. Without it, a year at 64 on the CPU takes about 17 s. At 128, a year takes 169 s on the CPU (93 s in the gyres, 25 s in the air, 26 s in the heat solve, and 14 s in the ocean heat) and 115 s on the GPU. Without the gyres, a year at 128 on the CPU takes about 76 s. At 32, the air takes 5.9 s of the 8.4 s of a year.

The user's iPhone gives these times for a model year of the Earth preset. Each comes from one month after a month of warm-up, times 12, while the times of the desktop are full years. The phone is faster than the desktop at each grid.

| Grid | CPU | Gyres | Air | Heat solve | Ocean heat | GPU |
| --- | --- | --- | --- | --- | --- | --- |
| 32 | 5.05 s | 0.31 s | 3.78 s | 0.61 s | | 5.38 s |
| 64 | 32.5 s | 22.4 s | 5.65 s | 2.69 s | | 30.8 s |
| 128 | 61.2 s | 24.1 s | 13.1 s | 13.0 s | 5.5 s | 36.2 s |

This task is done when all of these are true:

- A model year of the Earth preset at 64 takes at most 25 s on the desktop CPU.

- The streamfunction of the faster solve agrees with the current solve within `[[N]]` % in the RMS of the yearly mean, and a test proves this on the Earth preset.

- The checks of the currents at 32 do not get worse than their last values.

- The PR gives the times at 32 and 64 on the CPU and the GPU, and on an iPhone, and recommends the simulation grid with the evidence.

- `docs/isotherm/SCIENCE.md` describes the solve.

#### Task I: Bring water vapor to the interiors of the continents

Phase 3. Branch `fix/<n>-interior-moisture`.

After the fix of task B, the interiors of the continents stay too dry. The US Great Plains are the clearest case. The transport of the SD air brings too little water vapor from the sea. The task finds the cause, in the winds, in the transport of the humidity, or in the evaporation and recycling over land, and fixes it from published sources.

This task is done when all of these are true:

- The PR names the cause, with the budget of the water vapor of the Great Plains in the model and in ERA5.

- The yearly rain of the Great Plains is within 30 % of the climatology of Beck et al. (2023), and its gradient from east to west has the right sign.

- The regional checks of task D and the Köppen score do not get worse than their last values.

- Each change has a test and a source in `docs/isotherm/SCIENCE.md`, and the GPU matches the CPU.

### 2.4 Decision for the user: the draft PR #795

The PR is part 4 of #764. It adds the drift of the sea ice, the long-tail stable functions of Viterbo et al. (1999) in the surface layer of the core, and the melt albedo, for the core. Its runs are not done.

| Choice | Result |
| --- | --- |
| Finish the PR | Work on code that task A removes. Not useful. |
| Close the PR | The drift and the melt albedo are lost, and the sea ice of the SD model can grow without a bound. |
| Close the PR, and port the drift and the melt albedo to the shared sea ice (recommended) | Task F. The surface layer of Viterbo belongs to the core and does not carry over. |

Recommendation: close #795 with a comment that points to task F, and do task F only if the experiments show that the SD sea ice grows too thick. `[[EXP: see the placeholder of task F]]`

Closing comment on #795:

> The project retires the primitive-equation core. The drift of the sea ice and the melt albedo move to the shared sea ice in #[[NEW-F]]. The stable functions of the surface layer belong to the core and are not kept. The branch stays for reference.

## 3. Changes to the documents

### 3.1 `docs/isotherm/DESIGN.md`

#### Non-goals, second item (new text)

- A research-grade climate model that is tuned to match a specific general circulation model. The goal is plausible climates for invented planets, not a copy of one model.

#### Grid, time step, and memory (new text)

The simulation runs on a grid of 32 cells on each face. A finishing step brings the monthly results to a finer grid. The quality setting gives the number of cells on each face of that finishing grid: 32 (Coarse), 64 (Medium), 128 (Fine), or 256 (Finest). The methods of the model are the current choices. They change with evidence.

A year has 360 steps, and a month has 30 steps. The time step is the orbital period divided by 360, so a step of the Earth is about 1.01 days. The step is implicit, so it is stable on each orbit. The run has no speed setting. The targets are recent devices: a recent iPhone, iPad, or laptop. Each decision of speed comes from timings on a quiet machine. A worker thread runs the model, with the GPU step of `isotherm-gpu` or the CPU step of `isotherm-sim`. While a run is on, the worker steps with no wait for the UI, and it sends a report when each month ends. It reads a pause, a request for a copy of the state, and the end of the app between two steps. The UI takes the reports at each frame, so the rate of a run does not depend on the frame rate.

A model year of the Earth preset at 32 takes 8.4 s on the CPU and 9.3 s on the GPU of the desktop, and about 5 s on the CPU of an iPhone, from one month times 12. The desktop has an AMD Ryzen 7 5800X and an NVIDIA GeForce GTX 1080. A run becomes stable after about 21 years, so a full run takes about 2 minutes on an iPhone. The finishing step takes about 60 ms for each month at Fine on the desktop. `[[EXP: the time at Finest, and the times on an iPhone]]`

The GPU step has a fixed time for each step, for its dispatches, and a time for each cell. Thus on a slow GPU the CPU step is faster at a small grid.

At the start, the app measures the device on worker threads, so the start never waits for it. The measure times 2 steps of the SD model on the CPU and 4 steps on the GPU. A run uses the GPU step if its time is less than the time of the CPU step and its memory fits. The app does not use a software GPU. Before the GPU measure ends, and on a device with no GPU, the app uses the CPU step.

Each grid size has a fixed memory. A unit test counts the bytes that the model allocates, and the table gives these counts, in MB of 2²⁰ bytes. The count includes the grid tables, the state, the work buffers of the solver, the monthly and yearly means of the run and of its last 3 years, one copy of the state while the app saves it, and the tables of the finishing step.

| Finishing grid | Memory of a run on the CPU | Memory of a run on the GPU |
| --- | --- | --- |
| 32 | `[[EXP]]` | `[[EXP]]` |
| 64 | `[[EXP]]` | `[[EXP]]` |
| 128 | `[[EXP]]` | `[[EXP]]` |
| 256 | `[[EXP]]` | `[[EXP]]` |

The two paragraphs on the memory that the system gives (from "A run on the GPU keeps its state" to "The oldest supported iPhone is the iPhone 8") stay, with "The grid of 32 is always offered" changed to "The Coarse quality is always offered."

#### Tier 2: circulation and water (new text)

The air of tier 2 is a statistical-dynamical model. It gives the climate of each month from the heating, with no weather of single days:

- Surface pressure and winds from a zonal model with two layers and a damped mode. The Hadley cell width scales with the rotation rate, as Held and Hou describe. A slow-rotator regime and a day-night regime are chosen by the Rossby number (the ratio of inertia to the Coriolis force).

- Humidity carried by the winds, precipitation where the air saturates, with a stronger effect where the wind climbs a slope, and clouds as a function of humidity and lift.

- A soil water bucket, rain and snow, and runoff to the rivers of the flow network.

- A vegetation cover in each land cell that follows its soil water and its temperature, and a canopy that hides the snow.

- Wind-driven ocean currents from Ekman and Sverdrup theory, with stronger currents at the western edge of each basin, a current around Antarctica, and the heat of the Ekman transport in two layers. The currents carry heat.

- The model runs on the CPU or on the GPU. The app picks the faster step.

A finishing step runs at the end of each month. It brings the temperature, the rain, and the snow from the simulation grid to the finishing grid:

- The temperature at the height of each point, with the lapse rate.

- The orographic rain and the rain shadow from the linear model of Smith and Barstad (2004).

- `[[TASK C: the other detail that its plan chooses, and the rule of the water budget]]`

The finishing step does not change the simulation. At the end of tier 2, the model gives the outputs that the Köppen classes need, so the classes are first in this tier.

#### Correctness (changed lines)

- "The first year of the Earth preset at each grid of the quality setting" becomes "The first year of the Earth preset at the simulation grid".

- "The script averages the climatology of Beck et al. onto the cells of each grid of the quality setting" stays: the finishing grids keep their reference files for the checks of the finished values.

- The sentence "On a grid finer than 64, the checks of the currents compare the area means over the cells of the grid of 64" is removed with task A, because the currents come from the simulation grid.

- The regional checks of task D join the table of checks, as rows of phase 3.

#### Testing a change of the model (new text)

CI runs the fast tier, the UI tier, and the Earth checks at the simulation grid. The SD run is deterministic on the CPU, so a check has no margin: it fails if it gets worse than its last value, or if it misses a first target that its last value met.

Test a change of the model with these runs:

- After each change, run the Earth preset as the CI job does:

  ```sh
  cargo run --release -p isotherm-app -- --preset earth --grid 32 --run-years 30 --score-observations --score-koppen
  ```

- To compare constants, run the loop of experiments of task D: `[[TASK D: command]]`.

- After a change of the air model, run the other worlds of the gallery.

- Before a PR, make one cold run with `ISOTHERM_UPDATE_LAST=1`. It writes all the values of the run to `crates/isotherm-sim/data/observations/last-<grid>.txt`. Do not mix the values of two runs in one file. The PR lists each check that got worse.

A run of the checks with `--warm-start` starts from the last state of the same world, in `target/isotherm/warm`.

A run is stable when the least-squares slope of the last 8 yearly means of the global temperature is below 0.02 K per year. A stable run stops.

#### Phases (rows that change)

| Phase | Name | At the end of the phase |
| --- | --- | --- |
| 3 | Circulation and water | Tier 2 runs on the statistical-dynamical air, and the finishing step gives the temperature and the rain on the finishing grid. Winds, rain, snow, currents, and clouds show. The Köppen classes show, and the Earth preset reaches 70 % agreement in CI. The precipitation, the pressure, the winds, the clouds, the sea surface temperature, the currents, and the regional checks of the Earth preset pass in CI, and so do the temperature over land and the Arctic sea ice in September. |
| 7 | Tier 3 | The deep ocean option, tides, and the runaway test. The Earth preset reaches 80 %, and each check against observations has a stricter target. |

#### Risks (rows that change)

| Risk | Answer |
| --- | --- |
| The model is too slow on an iPhone. | The SD model at 32 takes about 5 s for each model year on an iPhone, and a run takes about 2 minutes. The finishing step runs once a month. |
| iOS memory limits. | Keep only the monthly means, not each step. A unit test counts the memory of each finishing grid, and the app offers only the qualities that fit in the memory that the system gives at the start. On a desktop system, that is 75 % of the free memory. |
| The SD model cannot reach the targets, because its winds come from a diagnostic. | The regional checks show where the winds limit the score. Phase 7 can study a two-layer shallow-water model for the winds. |
| The finishing step moves rain in a way that the simulation does not support. | The finished rain keeps the rain of each cell of the simulation grid, and the checks compare the finished values with the 1° climatology. |

The rows "The results are not plausible", "The GPU results differ by vendor", and the rest stay.

### 3.2 Parts of `docs/isotherm/SCIENCE.md` that describe only the core

Task A removes or rewrites these parts.

- The intro of "Tier 2: circulation and water": rewrite, because it names the core of the grids from 64.

- "Clouds": the second part, after the scheme of Slingo (1987), if it describes the clouds of the core. `[[CHECK in task A]]`

- "Radiation of the air column": the three-band longwave and the shortwave of the core. Task E writes the new radiation of the SD model.

- "Vertical diffusion of the free air".

- "The dynamical core".

- "Convection, condensation, and dry adjustment".

- "Clouds of the core and their overlap".

- "Turbulent orographic form drag".

- "Constants of the water cycle": the rows that only the core uses. `[[CHECK in task A]]`

- "Observations for the checks": the text on the margins of the core and the grids 128 and 256, if any. `[[CHECK in task A]]`

- "References": the sources that only the removed parts cite.

These parts serve the SD model and stay: tier 1, "Surface pressure and winds", "Regimes of rotation", "Eddies of the zonal model", "Humidity and evaporation", "Precipitation", "Rain and snow", "Soil water and runoff", "Vegetation", "Ocean currents", "Rivers", "Derived values", "Köppen-Geiger classes", "Stability of a run", and the values of the cards.

### 3.3 `CLAUDE.md`, section "Current phase of Isotherm"

Remove the sentences on the primitive-equation core, the preview, and the commands at 64, 128, and 256. The new text:

> A run uses the energy balance of tier 1, and the statistical-dynamical air, the water cycle, and the clouds of tier 2. A finishing step brings the monthly temperature and rain to the finishing grid of the quality setting. The app runs the model on the GPU where the GPU step is faster than the CPU step, and on the CPU elsewhere. A run stops when the climate is stable.

The command of the CI job at 32 stays. The command at 128 on the GPU is removed.
