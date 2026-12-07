# Isotherm

Isotherm is a climate simulator for invented planets. You give it a heightmap, a star, an orbit, and an atmosphere. It computes the temperature, the winds, the rain, the ocean currents, the ice, and the climate zones, and it shows them on a globe and on a flat map. It exports the results as GeoJSON, GeoTIFF, PNG, and as layers for Vale.

Isotherm is the working name. A final name must not contain "World Climate Lab" or a name like it.

## Goals

- The feature set of World Climate Lab, as its public Steam page describes it, in a design of our own.
- One Rust workspace for Windows, macOS, Linux, iPadOS, and iOS. The iOS app is equal to the desktop app, not a reduced port.
- Vector export of each result as RFC 7946 GeoJSON, so that QGIS, Vale, and web maps read it.
- Two-way exchange with Vale: a Vale heightmap goes in, and climate layers go back to a Vale project.
- Results that do not depend on the frame rate or on the quality setting of the display.

## Non-goals

- A copy of the code, the text, the names, or the art of World Climate Lab.
- A research-grade climate model that is tuned to match a specific general circulation model. The goal is plausible climates for invented planets, not a copy of one model.
- A terrain editor or procedural world generation. Vale is the tool for terrain. Isotherm imports a heightmap, and it sets the sea level.

## Sources

Isotherm is an original app. The project uses public information about other apps, but it does not copy their code, text, names, or art.

The science comes from published papers and textbooks, cited in `docs/isotherm/SCIENCE.md`. Examples are energy balance models (North 1975, Budyko 1969, Sellers 1969), moist energy balance models (Hwang and Frierson 2010), the damped response of the tropical air to heating (Gill 1980, Lindzen and Nigam 1987), Ekman and Sverdrup ocean theory, and the Köppen thresholds of Peel et al. (2007). Code from open climate models such as PlaSim, ExoPlaSim, and Isca is GPL or of unclear license. You can read their papers, but you must not copy or closely translate their code. Code under a license that allows `MIT OR Apache-2.0` can be used with its notice. Each constant has a cited source, preferably a paper. A constant that only the code of a model gives names that model and its version, and it is marked as tuned in that model.

The classes for slow rotators and tidally locked worlds are our own design, from the literature. World Climate Lab has such classes too. This document says only that the feature exists, not what its classes are.

## Platforms

| Platform | Shell | GPU | Distribution |
| --- | --- | --- | --- |
| macOS | eframe | wgpu on Metal | Notarized app, later the Mac App Store |
| Windows | eframe | wgpu on Vulkan or DX12 | Installer |
| Linux | eframe | wgpu on Vulkan | AppImage or Flatpak |
| iPadOS and iOS | eframe in a UIKit host, as in Vale | wgpu on Metal | TestFlight, then the App Store |
| Web | Not in version 1 | WebGPU | A later option, because the core crates have no platform code |

The iOS app covers iPad and iPhone from phase 1. The layout follows the breakpoints of Vale: the full layout at 1,000 points and wider, a reduced top row below 1,000 points, and the compact layout with a sheet below 600 points. An iPhone in portrait is always in the compact layout.

## Version 1

Version 1 of Isotherm does these things.

- Inputs: one heightmap that holds the land and the sea floor, from PNG, TIFF, GeoTIFF, or a height layer of a Vale project file. The planet settings are the radius, the gravity, the star or two stars, the orbit, the tilt, the day length, the atmosphere, and the moons.
- Outputs: the grids of the section "Outputs", with twelve monthly values and a yearly value, and the climate classes of the section "The climate model".
- Views: each output on the globe or on the flat map, with a legend, contour lines, a readout under the pointer, a month slider, and the satellite view.
- The terrain: import of the heightmap, and the sea level.
- Exports: GeoJSON, GeoPackage, GeoTIFF, PNG maps and posters, animations of a year, and a Vale project file.

## Architecture

Isotherm lives in the Vale repository, in the same Rust workspace. Its crates are in `crates/` with an `isotherm-` prefix, next to the `vale-` crates. One `Cargo.lock` gives both apps the same versions of egui, wgpu, and PROJ, and one PROJ build serves both. The core crates have no UI dependency. The app crate is the only crate that depends on egui.

```
               app (egui shell, panels, globe and map views, iOS host)

import ──> world ──> sim ──> fields ──> classify ──> vector ──> export
                      │        ^
                      └─> gpu ─┘  (wgpu compute)
```

| Crate | Role |
| --- | --- |
| `isotherm-world` | Planet record: radius, gravity, star, orbit, rotation, atmosphere, moons. The heightmap on a cube map, its range in meters, and the sea level. |
| `isotherm-sim` | The climate model. A CPU reference version of each step, and a schedule of steps. |
| `isotherm-gpu` | The wgpu compute shaders of each step of `isotherm-sim`. |
| `isotherm-fields` | The result grids: monthly and yearly means, minimums, and maximums of each output. |
| `isotherm-classify` | Köppen-Geiger, the classes for slow rotators and tidally locked worlds, vegetation, and habitability. |
| `isotherm-vector` | Raster to vector: class polygons, contour lines, isobands, streamlines, river lines. |
| `isotherm-export` | GeoJSON, GeoTIFF, PNG maps and posters, animations, and the Vale project writer. |
| `isotherm-store` | The world file, a GeoPackage of its own, with an undo log. |
| `isotherm-import` | Heightmaps from PNG, TIFF, and GeoTIFF, and height layers from Vale project files. |
| `isotherm-app` | egui shell, globe and map views, panels, headless commands, and the iOS target. |

### What comes from Vale

Isotherm uses the Vale crates through path dependencies. A change to a shared crate and the change to each app that uses it go in one PR, so the two apps cannot drift apart.

The globe renderer is in the crate `vale-globe`. The pad theme, widgets, and glass cards, the dock and the Panels menu, the shader compiles, the screen renderer of the screenshots, the iOS lifecycle, the working copy, and the resume file are in the crate `vale-shell`. The shared crates keep the `vale-` prefix. They must not depend on `vale-app` or on any `isotherm-` crate. Each app gives them its own layers and its own colors.

No `vale-` crate depends on an `isotherm-` crate. The one exception is the Vale export of `isotherm-export`, which writes a Vale project through `vale-store`, in that direction only.

These parts stay specific to Vale: the labeler, the style rules, the atlas and its export, the vector editing tools, the heightmap brushes, and the pen input. Isotherm uses the flow network of `vale-terrain`.

The table lists the parts that Isotherm uses, and the parts that it copies as a pattern.

| Vale part | Use in Isotherm |
| --- | --- |
| `vale-sphere` | Projections through PROJ on a sphere of any radius, clipping, the graticule. Used as is. |
| `vale-terrain` cube map, tiles, and `equirect.rs` | The grid of the model is a cube sphere, so the same cube map holds the terrain and the results. |
| `vale-terrain` flow network | Rivers and basins from the heightmap. |
| `vale-import` | PNG, 16-bit TIFF, and GeoTIFF read and write. |
| `vale-store` | Reads the height layers of a Vale project for the import. The world file of Isotherm copies the GeoPackage and the undo log of `vale-store` as a pattern. Its tables have the prefix `isotherm_`. |
| `vale-globe` | The globe renderer, navigation, and the flat view. |
| `vale-shell` pad module and backdrop | The theme, the touch-size widgets, and the glass cards. Each card, menu, and hint is glass over the globe when the app has a wgpu renderer. The panels of Vale stay in `vale-app`. |
| `vale-shell` dock module | The dock with its panes, headers, and width handle, and the Panels menu. The app gives the panels: their ids, titles, icons, summaries, and bodies, and the tiles of the Panels menu. |
| `vale-shell` lifecycle, working copy, and resume file | Save on background, the working copy, and the restore of the last session on iOS. Each app gives its own project file and its own view. |
| `vale-app/src/headless.rs`, `cli.rs` (copied as a pattern) | The headless flags `--screenshot`, `--export`, `--size`, and `--layout pad`. |
| `vale-app/ios` (copied as a pattern) | `project.yml` for xcodegen, `build-rust.sh`, `toolchain.cmake` for PROJ, and the app icon setup. |
| `.github/workflows/ios.yml` and `scripts/testflight` (extended) | The same workflows build both apps. Each app has its own bundle ID and its own TestFlight app. A path filter skips the build of an app that a PR does not touch. |
| `CLAUDE.md` (extended) | The shared rules stay at the top. A section for Isotherm adds its own rules. |

## The climate model

The model runs on a cube-sphere grid. A cube sphere is a cube whose six faces are pressed onto the sphere. It has no pole singularity, and its cells are close to equal in area. The grid has the layout of the cube map of `vale-terrain`, so a cell of the model is a texel of a cube map of the same size.

### Grid, time step, and memory

The simulation runs on a grid of 32 cells on each face. A finishing step brings the monthly results to a finer grid. The quality setting gives the number of cells on each face of that finishing grid: 32 (Coarse), 64 (Medium), 128 (Fine), or 256 (Finest). The finishing grid is never finer than the terrain. At Coarse, the finishing grid is the simulation grid, and the step does nothing. A new world starts at Fine, or at the finest quality below it that fits in memory. The world file saves the quality, and the world opens at it if it fits in memory. A change of the quality keeps the result of the run, and the finishing step gives its values again. A world file can hold the saved result of a run at 64, 128, or 256. The world opens and shows that result, and a new run uses the SD model at 32. The methods of the model are the current choices. They change with evidence.

A year has 360 steps, and a month has 30 steps. The time step is the orbital period divided by 360, so a step of the Earth is about 1.01 days. The step is implicit, so it is stable on each orbit. The run has no speed setting. The targets are recent devices: a recent iPhone, iPad, or laptop. Each decision of speed comes from timings on a quiet machine. A worker thread runs the model, with the GPU step of `isotherm-gpu` or the CPU step of `isotherm-sim`. While a run is on, the worker steps with no wait for the UI, and it sends a report when each month ends. It reads a pause, a request for a copy of the state, and the end of the app between two steps. The UI takes the reports at each frame, so the rate of a run does not depend on the frame rate.

This table gives the time of a model year of the Earth preset. The desktop has an AMD Ryzen 7 5800X and an NVIDIA GeForce GTX 1080, and its times are full years after one month of warm-up. Other jobs used its CPU during the desktop times, so the times of a quiet desktop are shorter. The iPhone times come from one month after a month of warm-up, times 12.

| Cells on each face | Desktop CPU | Desktop GPU | iPhone CPU | iPhone GPU |
| --- | --- | --- | --- | --- |
| 32 | 7.5 s | 11.2 s | not measured | not measured |
| 64 | 22.4 s | 10.6 s | not measured | not measured |
| 128 | 94.9 s | 23.4 s | not measured | not measured |

The Time model button of the Run panel times a model year of the Earth preset as a run of the app takes it: the SD model at 32 on the CPU and on the GPU, plus the finishing step of each quality that fits in memory. It shows one line for each quality and engine. The app does not use these times to choose the quality or the engine. At 128, the air and the solve of the heat take most of the time. The gyres take one factorization at the start of a run and two triangular solves each month. On the grid of the gyres of 128, the factors of the Earth take 55 MB, the factorization takes 0.5 s, and a solve takes about 10 ms. A run becomes stable after about 36 years, so a full run at 32 takes about 4 minutes on an iPhone. The finishing step of one month of the Earth preset takes 14 ms at 64, 38 ms at 128, and 133 ms at 256 on the desktop CPU, on one thread for each face. It runs on the CPU. The estimate for an iPhone 16 is 3 times the desktop time, so the step adds about 0.5 s to each model year at Medium, 1.4 s at Fine, and 4.8 s at Finest. To a run of about 5 s for each model year, that is about 10 % at Medium, 30 % at Fine, and 100 % at Finest. This estimate is not yet measured on an iPhone. A thread builds the tables of the finishing step, so a change of the quality does not stop the UI. Until the new tables are built, the maps show the finished values of the old quality. A new run keeps the tables of the quality.

The GPU step has a fixed time for each step, for its dispatches, and a time for each cell. Thus on a slow GPU the CPU step is faster at a small grid.

At the start, the app measures the device on worker threads, so the start never waits for it. The measure times 4 steps of the SD model at 32 on the CPU and on the GPU. A run uses the GPU step if its time is less than the time of the CPU step and its memory fits. The app does not use a software GPU. Before the GPU measure ends, and on a device with no GPU, the app uses the CPU step.

Each grid size has a fixed memory. The table gives the estimate of the memory of a run, in MB of 2²⁰ bytes. A unit test makes sure that the estimate is within 0.05 % of the bytes that a model allocates, so a buffer that the estimate leaves out makes the test fail. The count includes the grid tables, the state, the work buffers of the solver, an allowance for the LU factors of the gyres and the buffers of their factorization, the monthly and yearly means of the run and of its last 3 years, one copy of the state while the app saves it, and the tables of the values at the resolution of the terrain.

| Cells on each face | Cells | Memory of a run on the CPU | Memory of a run on the GPU |
| --- | --- | --- | --- |
| 32 | 6,144 | 72.9 MB | 72.2 MB |

The finishing step adds its tables, the work of one month, three copies of the finished maps (the year of the worker, the copy in its report, and the old maps of the app), and the tables of the fine values of the finishing grid. A unit test makes sure that the estimate of its tables is within 10 % of the bytes that they allocate. The table gives the memory of a run at 32 on the engine that needs more, with the finishing step at each quality, in MB of 2²⁰ bytes.

| Quality | Memory of a run with the finishing step |
| --- | --- |
| Coarse | 72.9 MB |
| Medium | 97.9 MB |
| Fine | 172.1 MB |
| Finest | 469.0 MB |

A run on the GPU keeps its state and the work buffers of the solve on the GPU. On iOS, the memory of the GPU counts against the memory of the app, so the table adds the buffers on the GPU to the main memory of the run. The peak of a run on the GPU is at its start, while it makes the tables of the grids and sends them to the GPU.

At the start, the app reads the memory that the system still gives it. On iOS, this is the value of `os_proc_available_memory`. On macOS, Linux, and Windows, the app reads the physical memory that is free (`MemAvailable` in `/proc/meminfo`, the free, inactive, and purgeable pages of the host statistics, or `ullAvailPhys` of `GlobalMemoryStatusEx`) and uses 75 % of it. If the read fails, the app uses a fixed budget of 1 GB. The layer of the globe has the resolution of the terrain. At its peak, it needs 10 bytes for each texel of the terrain: a copy of the terrain for the values at its resolution, and the levels of the layer on a worker thread, on the globe, on their way to the GPU, and on the GPU. That is 3.8 MB for the Earth preset and 240 MB for a terrain of 2,048 texels on each face. The memory of a run fits if the memory of the run with the finishing step, plus the layer, plus 256 MB for the terrain, the globe, and the rest of the app, fits in that memory. The quality setting offers the qualities that fit. The Coarse quality is always offered. The oldest supported iPhone is the iPhone 8, with 2 GB of memory and iOS 16.

`docs/isotherm/SCIENCE.md` gives the equations of the model and the published source of each part.

The model has three tiers. Each tier is a phase. Each tier works alone, and a later tier replaces parts of an earlier tier.

### Tier 1: energy balance

- Insolation from the star, the orbit, the tilt, and the day length, for each cell and each step. A tidally locked world and a 3:2 resonance follow from the same geometry.
- A star spectrum from a black body at the temperature of the star, in a visible band and an infrared band. Snow and ice take a different albedo in each band, so a red dwarf melts ice faster.
- Binary stars as two light sources.
- A gray atmosphere with a window band: the optical depth comes from the pressure and the amounts of CO2, H2O, and CH4. In the window band, ozone and the continuum of water vapor absorb, and the clouds are black at their tops.
- The air reflects and absorbs the light of the star in proportion to its mass above the ground, so high ground gets more light.
- Heat capacity of the air, of the ground, and of a slab ocean (a mixed layer of fixed depth). The ground has its own temperature, and it gives heat to the air through the surface layer, so a high plateau warms the air above it.
- Sea ice with a share of each cell under floes, open water between the floes, and snow on the floes. The floes drift with the wind, and they get darker as they melt.
- Heat transport as diffusion of moist static energy (the heat of the air plus the heat in its water vapor), with a diffusivity in each hemisphere that grows with the gradient of the temperature. The mixed layer of the ocean also carries heat between the sea cells.
- Snow and ice with an albedo feedback. The land of each cell has bands of height, each with its own snow, so peaks keep their snow above a warm plateau.
- A lapse rate correction of the temperature with height, and a surface air temperature between the ground and the air.
- Tidal heating from the moons, as a flux from below.

At the end of tier 1, the model gives monthly temperatures and ice cover.

### Tier 2: circulation and water

The air of tier 2 is a statistical-dynamical model. It gives the climate of each month from the heating, with no weather of single days:

- Surface pressure and winds from a zonal model with two layers and a damped mode. The rotation rate enters through the Coriolis force and the deformation radius, with the same equations for each rotation rate.

- A forcing of the damped mode from the temperature and the latent heat of the rain. A warm anomaly over dry land counts more, and the mean wind carries the forcing downstream.

- Heat of the boundary layer carried by the rotational part of the lower wind, in addition to the eddy diffusion of the bands.

- Humidity carried by the winds and mixed by the eddies. Rain from the supply of vapor to each column, from a drizzle over land, and where the air saturates, with a stronger effect where the wind climbs a slope.

- Clouds as a function of humidity and lift, a low cloud over the sea from the strength of the inversion, and anvils whose heating spreads near the equator.

- A soil water bucket, rain and snow, and runoff to the rivers of the flow network.

- A vegetation cover in each land cell that follows its soil water and its temperature, and a canopy that hides the snow.

- Wind-driven ocean currents from Ekman and Sverdrup theory, with stronger currents at the western edge of each basin, a current around Antarctica, and the heat of the Ekman transport in two layers. The currents carry heat, and the deep layer moves with the gyres. An equatorial thermocline tilts with the wind and sets the temperature of the upwelled water.
- An overturning circulation from the salinity of two layers of the sea. Surface water sinks in open polar seas without a channel around the planet, where it is denser than the far end of the cell and near the densest surface water of its sea, and it rises over the whole sea. It carries heat and salt, as the overturning of the Atlantic does.

- The model runs on the CPU or on the GPU. The app picks the faster step.

A finishing step runs at the end of each month. It brings the temperature, the rain, and the snow from the simulation grid to the finishing grid:

- The temperature at the height of each point, with the lapse rate.

- The orographic rain and the rain shadow from the linear model of Smith and Barstad (2004).

- The snow from the finished temperature and rain.

The finishing step is a diagnostic, and the water budget of the model stays on the simulation grid. The finished rain keeps the total rain of each month. A bound of 0.8 to 1.25 holds only for the last scale of each cell of the simulation grid, so the rain of a cell has no bound of its own, and two cells next to each other can differ by a factor of 1.56 at their edge after that scale. Near a dry cell next to wet cells, the step keeps the rain of the neighborhood. Measured over the 12 months at Fine, the mean finished rain is within 25 % of the rain of the cell of the simulation grid in 93.2 % of all cells and in 98.7 % of the cells with more than 0.5 mm/day on the Earth preset, and in 92.1 % and 98.6 % on the world Naos. The rain of the tiles and the faces of the orographic rain blends across their edges, so the finished rain has no steps there. The layers of the temperature, the precipitation, the snow, the aridity, and the climate classes, the Point panel, and the legend read the finished values. The other layers read the values of the simulation grid.

The finishing step does not change the simulation. At the end of tier 2, the model gives the outputs that the Köppen classes need, so the classes are first in this tier.

### Tier 3: detail

- A deep ocean with a few layers, as an experimental option.
- Tides from the moons and the star, over the bathymetry.
- A runaway test: the energy balance of the Run panel shows whether the planet is in balance, warming, cooling, or in a runaway greenhouse.

### Correctness

Each GPU step has a CPU reference version in `isotherm-sim`. A test runs both on a small grid and compares the results within a tolerance. GPU floats differ between vendors, so the goal is equal results within a tolerance, not equal bits.

The GPU step uses f32, and the CPU step uses f64. These tests compare them:

- One step and one month of the Earth preset at 16 and 32 cells on each face, from the state in January after a year, with sea ice and snow. After one step, at least 99.5 % of the cells agree within 0.01 K in the temperature of the air and of the ground, within 1 mm plus 0.1 % in the thickness of the ice, within 0.01 kg/m² plus 0.1 % in the snow, within 10⁻⁵ kg/kg plus 0.5 % in the humidity, within 0.1 kg/m² plus 0.1 % in the soil water, and within 0.1 mm/day plus 2 % in the precipitation. The cloud cover agrees within 0.02 on average. After one month, the monthly mean temperature of each cell agrees within 0.05 K, or within 0.2 K in a cell whose ice cover differs by more than 0.01, because a cell at the freezing point amplifies a small difference of heat, and the ice cover agrees within 0.01 on average and within 0.1 in each cell.
- The first year of the Earth preset at the simulation grid. The global mean temperature agrees within 0.02 K, the absorbed light and the outgoing infrared within 0.05 W/m², the zonal mean temperature of each month within an RMS of 0.1 K, the ice extent of each hemisphere in each month within 2 %, and the zonal mean precipitation of each month within an RMS of 0.05 mm/day. The test compares with a stored digest of the CPU year. A fast test makes sure that the digest matches the CPU model.

On Lavapipe and on a GTX 1080, the differences are about 100 times smaller than these tolerances.

The Earth preset is the main test. It uses public data only: ETOPO 2022 for the terrain (public domain) and the Köppen-Geiger maps of Beck et al. (2023) for 1991 to 2020 (CC BY 4.0), with the monthly temperature and precipitation that the maps come from. A CI job runs the preset at 32 cells on each face and fails if the agreement of the land classes drops below its last value. The score counts the agreement of the five main classes and of the 30 classes. The first target is 70 % of land cells in the five main classes, and the later target is 80 %. The score of the 30 classes has no fixed target, but it must not drop below its last value. Beck et al. report that their own maps of 1991 to 2020 agree with weather stations in 92 % of the main classes and 79 % of the 30 classes.

The Köppen score alone is not sufficient. A class depends only on the monthly temperature and precipitation, so errors that cancel can give the right class, and wrong winds, currents, or clouds can still give plausible classes. Each output of the Earth preset therefore has its own check against observations, from the phase that adds the output.

| Phase | Output | Observations | Check | First target |
| --- | --- | --- | --- | --- |
| 3 | Surface air temperature over land | Climatology of Beck et al. (2023) | RMS error of the seasonal range (warmest month minus coldest month) | 5 K |
| 2 | Surface air temperature over the sea | ERA5 | RMS error of the seasonal range | 5 K |
| 2 | Sea ice | ERA5 | Error of the extent of each hemisphere in the month of the largest extent, and of the Antarctic in the month of the smallest extent | 30 % |
| 3 | Sea ice | ERA5 | Error of the extent of the Arctic in the month of the smallest extent | 30 % |
| 2 | Surface air temperature over land | Climatology of Beck et al. (2023) | RMS error of the yearly mean of each land cell, at the mean height of the cell | 3 K |
| 2 | Surface air temperature over land | 1° climatology of Beck et al. (2023), with the heights of ETOPO 2022 | RMS error of the yearly mean of each land point, from the temperature at the resolution of the terrain at the mean height of the point | 3.5 K |
| 3 | Precipitation | Climatology of Beck et al. (2023) over land, GPCP over the sea | Latitude of the zonal-mean peak near the equator, in January and July | 5° |
| 3 | Precipitation over land | Climatology of Beck et al. (2023) | Pattern correlation of the yearly mean | 0.6 |
| 3 | Precipitation | Climatology of Beck et al. (2023) over land, GPCP over the sea | RMS error and pattern correlation of each cell, land and sea, for the yearly mean, June to August, and December to February | Not worse than the last value |
| 3 | Precipitation over land | Climatology of Beck et al. (2023) | Factor between the share of the land with less than 10 mm a year in the model and in the observations | 2 |
| 3 | Precipitation over land | Climatology of Beck et al. (2023) | Share of cells where more than 70 % of the yearly precipitation falls in the same half of the year as in the observations, or in neither half in both | 70 % |
| 3 | Sea-level pressure | ERA5 | Latitude of the subtropical highs in the zonal mean | 5° |
| 3 | Surface wind | ERA5 | Latitude where the zonal-mean east-west wind changes sign, between the trade winds and the westerlies | 5° |
| 3 | Surface wind | ERA5 | Pattern correlation of the vector wind, in the worst month | 0.7 |
| 3 | Sea surface temperature | ERA5 | RMS error of the yearly mean | 2.5 K |
| 3 | Ocean currents | Hourly drifter data of the NOAA Global Drifter Program | Pattern correlation of the yearly mean surface current | 0.5 |
| 3 | Ocean currents | Hourly drifter data of the NOAA Global Drifter Program | Ratio of the mean speed of the western boundary currents to the mean speed of the interior of each basin, in the model and in the observations | Within a factor of 2 |
| 3 | Surface air temperature over land | Climatology of Beck et al. (2023) | RMS error of the monthly temperature of each land cell | 4 K |
| 3 | Surface air temperature over the sea | ERA5 | RMS error of the monthly temperature of each sea cell | 2.5 K |
| 3 | Sea surface temperature | ERA5 | RMS error of the monthly value of each sea cell | 2 K |
| 3 | Precipitation over land | Climatology of Beck et al. (2023) | RMS error of the monthly value of each land cell | 2.5 mm/day |
| 3 | Precipitation over the sea | GPCP | RMS error of the monthly value of each sea cell | 2 mm/day |
| 3 | Sea-level pressure over land | ERA5 | RMS error of the monthly value of each land cell | 4 hPa |
| 3 | Sea-level pressure over the sea | ERA5 | RMS error of the monthly value of each sea cell | 4 hPa |
| 3 | Surface wind over land | ERA5 | RMS error of the monthly wind vector of each land cell | 2 m/s |
| 3 | Surface wind over the sea | ERA5 | RMS error of the monthly wind vector of each sea cell | 2.5 m/s |
| 3 | Cloud cover over land | ERA5 | RMS error of the monthly value of each land cell | 0.15 |
| 3 | Cloud cover over the sea | ERA5 | RMS error of the monthly value of each sea cell | 0.15 |
| 3 | Clear-sky outgoing infrared | CERES EBAF Ed4.1 | Error of the yearly global mean | 5 W/m² |
| 3 | Clear-sky reflected light | CERES EBAF Ed4.1 | Error of the yearly global mean | 5 W/m² |
| 3 | Longwave cloud effect | CERES EBAF Ed4.1 | Error of the yearly global mean | 5 W/m² |
| 3 | Shortwave cloud effect | CERES EBAF Ed4.1 | Error of the yearly global mean | 5 W/m² |
| 3 | Dew point over land | ERA5 | RMS error of the monthly value of each land cell | 5 K |
| 3 | Dew point over the sea | ERA5 | RMS error of the monthly value of each sea cell | 4 K |
| 3 | Snowfall, soil water, and runoff | As above | RMS error of the monthly values of each cell, over land and over the sea | No worse than its last value |
| 3 | Precipitation over land | Climatology of Beck et al. (2023) | Mean bias of the year in the Sahara, Arabia, the Australian interior, the Amazon, the Indian monsoon, and the dry middle latitudes of Asia | No worse than its last value |
| 3 | Sea-level pressure | ERA5 | Latitude of the subtropical high of each hemisphere in the zonal mean, in January and July | 5° |
| 3 | Surface wind | ERA5 | Latitude of the edge of the trade winds of each hemisphere, in January and July | 5° |
| 3 | Precipitation over land | Climatology of Beck et al. (2023) | Relative error of the rain of June to September on the Deccan plateau | 30 % |
| 3 | Precipitation over land | Climatology of Beck et al. (2023) | Error of the share of the yearly rain of the Deccan plateau in June to September | 10 percentage points |
| 3 | Precipitation over land | Climatology of Beck et al. (2023) | Relative error of the yearly rain of the US Great Plains, of Patagonia east of the Andes, of western Argentina, and of northeast Brazil | 30 % |
| 3 | Precipitation over land | Climatology of Beck et al. (2023) | Sign of the difference of the yearly rain between the east and the west of the US Great Plains | The sign of the observations |
| 3 | Precipitation over land | Climatology of Beck et al. (2023) | Error of the month of the peak of the rain of northeast Brazil | 1 month |
| 3 | Sea surface temperature | ERA5 | Error of the yearly mean of the North Atlantic from 40° N to 65° N | 2 K |

The checks and the Köppen score use the same reference, so a model cannot pass one and fail the other for a reason in the data:

- The observations are the means of 1991 to 2020, the period of the Köppen maps.
- Over land, the checks of temperature and precipitation use the climatology of Beck et al., which is the input of their maps. ERA5 and GPCP give only the values over the sea and the outputs that the climatology does not have.
- `isotherm-classify` uses the thresholds of Beck et al. exactly, including the 0 °C boundary between C and D and their rule for summer and winter.
- The script averages the climatology of Beck et al. onto the cells of each grid of the quality setting, by area. The grids 32 and 64 use the 0.5° climatology, and the grids 128 and 256 use the 0.1° climatology, so that each pixel is smaller than a cell. The reference classes of a grid are the classes that `isotherm-classify` gives for that averaged climatology. The score compares the classes of the model with these reference classes, cell by cell. It also prints the agreement with the map of Beck et al. resampled to the same grid by majority, for comparison.
- A test compares the reference classes with that resampled map. A low agreement means a fault in the classifier or in the averaging. The task of the classifier records the value.
- The score and the checks over land count only the cells that are land in the preset and in the maps, without Antarctica, and they weight each cell by its area.
- The temperature of the climatology on a coarse cell is a mean over its heights. The model compares its temperature at the mean height of the same cell.
- The check of the land points uses each land point of the 1° climatology, without Antarctica, with the mean height of ETOPO 2022 over the land of the point. The model gives its temperature at the resolution of the terrain at that height. The first value of the check is 3.65 K.

ERA5 is under CC BY, and GPCP is under CC0. A script downloads each data set and reduces it to one reference file for each grid of the quality setting. The repository holds the files of 32 and 64 cells on each face, with their attribution, and not the data sets. The script writes the files of 128 and 256 to `target/isotherm-data/reference`. A run of the checks uses the reference file and the last values of its own grid. Before the reference values of a data set go into the repository, its task makes sure that the license allows it.

The checks compare the cells, not the zonal means, because a zonal mean hides the errors of regions that cancel. Only the checks of the latitude of a feature use zonal means. Tier 1 has no winds, no humidity of its own, and no clouds, so the checks of the seasonal range over land and of the Arctic sea ice in September hold from phase 3. Before phase 3, they must not get worse than their last value. The CI job of the Köppen score runs these checks too. A check fails if its result gets worse than its last value at the grid of the run, or if it misses a first target that its last value met. The report shows each check that misses its target. After the checks, the report gives the error of each output by region and season, and the cells with the largest errors. A run of the checks writes the values of each cell, the checks, the report, and the run as a world file to `target/isotherm/checks`, for later queries. The first targets are a start. A later phase can make a target stricter, but not looser, and phase 7 makes each target stricter. `docs/isotherm/SCIENCE.md` gives the citation of each data set.

### Testing a change of the model

CI runs the fast tier, the UI tier, and the Earth checks at the simulation grid. The SD run is deterministic on the CPU, so a check has no margin: it fails if it gets worse than its last value, or if it misses a first target that its last value met.

Test a change of the model with these runs:

- After each change, run the Earth preset as the CI job does:

  ```sh
  cargo run --release -p isotherm-app -- --preset earth --grid 32 --run-years 30 --score-observations --score-koppen
  ```

- After a change of the air model, run the other worlds of the gallery.

- Before a PR, check the grid dependence with one run of 3 years at grid 64 on the GPU. The run must not fail, and the PR gives its global mean beside the global mean of the run at 32. The grids above 32 are a developer tool, so this run has no targets:

  ```sh
  DISPLAY=:99 cargo run --release -p isotherm-app -- --preset earth --grid 64 --engine gpu --run-years 3
  ```

- Before a PR, make one cold run with `ISOTHERM_UPDATE_LAST=1`. It writes all the values of the run to `crates/isotherm-sim/data/observations/last-<grid>.txt`. Do not mix the values of two runs in one file. The PR lists each check that got worse.

A run of the checks with `--warm-start` starts from the last state of the same world, in `target/isotherm/warm`.

A set of experiments runs the Earth preset many times, each run with its own constants. Each run is a cold run in its own process on the CPU, with the checks and the Köppen score. This command runs the experiments of a file, with all cores but four:

```sh
cargo run --release -p isotherm-app -- --preset earth --grid 32 --run-years 30 --experiments experiments.txt
```

Each line of the file is one experiment: a name, then `CONSTANT=VALUE` for each constant that the run changes. A line with only a name runs the constants of the Earth. Lines that start with `#` are comments:

```text
base
wet relative_humidity=0.85 rain_humidity=0.83
closure eddy_factor=2.5 break_distance=4
```

`--experiment "NAME CONSTANT=VALUE ..."` adds one experiment on the command line, `--jobs N` sets the number of runs at the same time, and `--experiments-dir DIR` sets the folder of the results. The default folder is `target/isotherm/experiments`. It holds the log and the checks of each run, and `table.tsv`. The table has a column for each run, and a row for each constant that a run changes, the outcome of the run, the count of the checks that meet their first targets, and each check, with its target and its last value. The command also prints the table. A run never writes the last values.

`--set CONSTANT=VALUE` changes a constant of one cold run of `--run-years`. `--set`, `--experiments`, and `--experiment` need `--preset`, and they cannot be used with `--project`, so a run with changed constants never saves a world file. The constants that a run can change, and their ranges, are in "Constants of the experiments" of `docs/isotherm/SCIENCE.md`. A value outside its range is an error.

A run is stable when the least-squares slope of the last 8 yearly means of the global temperature is below 0.02 K per year, and the mean imbalance of the radiation at the top of the atmosphere over those 8 years is below 0.5 W/m². The imbalance keeps a run going while its deep ocean still takes or gives off heat at a slow rate. A stable run stops. If the trend stays below 0.02 K per year for 20 years in a row, but the imbalance stays above 0.5 W/m², the run stops as unbalanced. Its result is also the mean of its last years.

## Outputs

Each output is a grid of the cube map, with twelve monthly values and a yearly value.

| Group | Outputs |
| --- | --- |
| Surface | Topography, rivers and lakes, ice and snow cover |
| Climate | Temperature, rain, snow, aridity, climate class |
| Atmosphere | Pressure, wind, cloud, humidity, dew point, wet-bulb temperature, energy budget |
| Oceans | Surface currents, deep currents (tier 3), current paths, sea surface temperature, tides (tier 3) |
| Life | Vegetation cover, soil water, habitability |
| Satellite | A true-color view with clouds, a night side, and plants tinted by the light of the star |

The view shows any output on the globe or on the flat map, with a legend, contour lines, the coastline in blue, a readout under the pointer, and a month slider.

The view and the export show the outputs at the resolution of the terrain. The world file keeps the outputs on the grid of the model, and `isotherm-sim` gives the values at the resolution of the terrain from them, so the classes and the export can use them. `docs/isotherm/SCIENCE.md` gives the rules under "Lapse rate" and "Snow, ice, and albedo feedback". While a run steps, its maps change each year, and the view shows the values of the cells. When the run is paused or ended, the view and the readouts show the values at the resolution of the terrain. With the switch "Terrain detail" off, they show the values of the cells. A terrain has at most 2,048 texels on each face. On the desktop of the table of times, the values of one month at that size take about 30 ms for the temperature and 100 ms for the ice cover. A worker thread makes them, and the globe keeps its last picture until they are there.

## GeoJSON export

The export writes RFC 7946 GeoJSON. The coordinates are longitude and latitude on the sphere of the planet. RFC 7946 assumes the WGS 84 ellipsoid, so each file also has a foreign member `"isotherm": {"radius_km": …}` with the radius. A GeoPackage export with a sphere CRS of the planet radius, as in Vale, carries the radius in a standard way.

| Output kind | Geometry | Properties |
| --- | --- | --- |
| Class map (Köppen, other classes, vegetation) | Polygon and MultiPolygon | `code`, `name`, `system`, `group`, `color`, `area_km2` |
| Continuous field (temperature, rain, pressure) | LineString contours, or Polygon isobands | `variable`, `unit`, `month`, `value` or `min` and `max` |
| Wind and currents | LineString streamlines | `variable`, `month`, `mean_speed`, `max_speed` |
| Rivers | LineString | `strahler_order`, `discharge` |
| Coastline, lakes, sea ice extent | Polygon | `kind`, `month`, `area_km2` |
| Points (stations) | Point | All variables of the cell, by month |

The class map export merges small zones, traces the boundaries that two zones share, smooths and simplifies them without crossings, and splits polygons at the 180° meridian. Contours and isobands use marching squares on each cube face, joined across the face edges. Each export has options for the month, the minimum area, the smoothing, and the tolerance.

An export to Vale writes the class maps and the rivers as vector layers and the fields as raster layers into a Vale project file. Vale then labels and styles them for an atlas.

## The app

The UI follows the rules of Vale: iPad first, touch-size controls, the theme of `ui/pad`, and the desktop layout from the same panels. The mockups are in `docs/mockups/isotherm`.

### Layout

A world opens in one workspace. The canvas is the globe or the flat map. The inputs are at the left, the result is in the middle, and the details of the result are at the right, so a change to a setting shows on the globe with no switch of workspace.

| Place | Content |
| --- | --- |
| Top row, left | The world menu card: the Worlds button, and the world name with the world menu ("Export…", "Rename…", "Duplicate", "World file info") |
| Top row, center | The run capsule |
| Top row, right | The actions card: the view button, undo, redo, the Panels button, and the Dock button |
| Left edge | The section rail, 64 points wide, in the place of the tool column of Vale. Its cells are Terrain, Star, Orbit, Rotation, Air, and Moons, and below a divider, Presets. Each cell has an icon and a label. |
| Right edge | The dock of Vale, with the panels Legend, Layers, Point, and Run, in that order |
| Canvas, bottom center | The month bar: the 12 months and Annual |

The globe and the month bar are at the center of the window. They do not move when the dock or a section card opens or closes, and the dock can cover the edge of the globe.

The view button opens the view popover: Globe or Flat, the projection, the switch "Terrain detail", and the switches of the overlays Contours, Coastline, and Graticule. The Layers panel has the layers and the switches of the overlays Wind, Currents, and Rivers. The Wind overlay draws arrows of the surface wind over any layer, and the Currents overlay draws arrows of the surface currents over the sea. The Rivers overlay draws the rivers of the chosen month, or of the annual mean, in blue. A worker sends the runoff down the flow network of the terrain, and the overlay draws each river with at least 300 m³/s. The width of a river is `0.75 √(Q / 1000 m³/s)` points, from 0.6 to 5 points, because the width of a channel grows with the square root of its discharge `Q` (Leopold and Maddock 1953). The Panels button opens the Panels menu of Vale, with the tiles Legend, Layers, Point, and Run, "Close all", and "Reset layout".

The UI has short labels, values with units, and icons. A label shows only where an icon or a value alone is not clear. The cards and the panels have no hints.

The start screen, Worlds, is as in Vale. A world card shows the picture, the name, and an icon of the run state. "New world…" opens a form with three sources: a heightmap image, a Vale project, and a sample world.

The start screen has a search field and a sort by Recent or Name. The "…" button of a card, or a long press on the card, opens the card menu: "Rename…", "Duplicate", and "Delete". On the desktop, a sidebar holds the places (All worlds, iCloud Drive, and the folder of the device) and the recent worlds.

The new world form has three steps. The first step is the source. The second step is the heights of an image, or the height layer of a Vale project. The sample world and a project with one height layer skip the second step. The heights step has no globe. Its picture of the image has the colors of the globe, and the coast on it moves while you move the sea level. The histogram of the area at each height is the sea level slider. The last step is the name and, on a device with iCloud Drive, the location. A world from a Vale project gets the radius and the name of the project, and the Vale file does not change. World file info shows the file name, the folder, the size, and the date of the last change.

The parts that come from `vale-shell` are the world menu card, the actions card, the dock, the Panels menu, the frame and the cells of the tool column, the glass cards, menus, popovers, forms, and toasts, the compact layout with its sheet, and the controls.

### Sections

A tap on a cell of the rail opens the card of its section at the right of the rail, beside the cell. The card grows from the cell, as a card of the tool column of Vale, and it has no header and no Close button. A tap on the same cell closes it, a tap on another cell swaps it, and a tap outside the card closes it. A card shrinks back to its cell when it closes. The dock keeps its width, and where the window is narrow, the card shows over the dock. The globe does not move when a card opens. Each slider shows the Earth value as a small tick, with no label.

| Section | Content |
| --- | --- |
| Terrain | The sea level on a histogram of the area at each height, with the share of land. The source file, "Replace heightmap…", and the heights of black and white. |
| Star | The type, the temperature, the luminosity, and a second star |
| Orbit | A figure of the orbit and the habitable zone, the distance, the eccentricity, and the month of the closest approach |
| Rotation | A figure of the tilt, the tilt, the day length, and the lock: free, tidally locked, or 3:2 resonance |
| Air | Humidity (Drier, Earth-like, Wetter), the surface pressure, CO2, CH4, and the greenhouse warming in °C |
| Moons | The moons, with mass and distance |
| Presets | Tiles of presets, each with a picture of this world in its climate and the name of the preset |

A tap on a tile applies the preset. A preset changes the star, the orbit, the rotation, and the air. It does not change the terrain or the sea level. A preset is one undo step.

| Preset | Star | Distance | Eccentricity | Rotation | Tilt | Pressure | CO2 | CH4 | Humidity |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Earth-like | G: 5,772 K, 1 L☉, 1 M☉ | 1 AU | 0.0167 | 23.93 h | 23.44° | 1,013 hPa | 280 ppm | 0.722 ppm | Earth-like |
| Cold | G | 1.10 AU | 0.0167 | 23.93 h | 23.44° | 1,013 hPa | 180 ppm | 0.35 ppm | Earth-like |
| Hot house | G | 0.95 AU | 0.0167 | 23.93 h | 23.44° | 1,013 hPa | 2,000 ppm | 1.8 ppm | Earth-like |
| Tidally locked | M: 3,200 K, 0.01 L☉, 0.3 M☉ | 0.10 AU | 0 | Tidally locked | 0° | 1,013 hPa | 280 ppm | 0.722 ppm | Earth-like |
| Arid | G | 0.98 AU | 0.0167 | 23.93 h | 23.44° | 1,013 hPa | 280 ppm | 0.722 ppm | Drier |
| Humid | G | 1 AU | 0.0167 | 23.93 h | 23.44° | 1,013 hPa | 560 ppm | 1.8 ppm | Wetter |

Each preset has the perihelion of the Earth, 282.9°. The Earth values of the ticks are the values of Earth-like. The tile of the matching preset has a highlight. When two presets match, the tile that you tapped last has it, or else the first tile.

### Run

The run capsule is the only run control. A tap on its text opens the Run panel. A run has no known end, so the capsule shows no progress toward the end of the run. It shows the progress through the current model year: a ring fills from the top, clockwise, with the model days of the year that are done. During a run, the ring is a pill around the estimated time left in the year, for example "3 min". The estimate comes from the time of the last model days, as a mean with a weight that halves over about 21 days. The first model day holds a part of the spin-up, so it is not in the mean. Until the run has an estimate, the ring is around a spinner. The text names the current month of the model year. The text has the width of the longest month, so the capsule keeps its size through the year.

| State | Capsule |
| --- | --- |
| No run | "Run climate" |
| Preparing | A spinner, "Preparing…", Pause, and Restart. This is the time from the start of a run to the first model day: the build of the model and the spin-up. |
| Running | The time left in the ring, "Year 14 · June", Pause, and Restart |
| Paused | Play in the ring, "Paused · year 14 · June", and Restart |
| Stable | A check mark and "Stable · year 32" |
| Out of date | An amber dot and "Run" |
| Runaway | A warning sign and "Runaway · year 9". The run stops. This is a result, not an error. |
| Failed | A warning sign, "Run failed", and "Restart". A tap on the warning sign opens a card with the reason. |
| Unbalanced | A warning sign and "Unbalanced · year 52". A tap on the warning sign opens a card with the reason. |

These rules apply to the run:

- A run stops when the trend of the yearly global mean temperature over the last 8 years is below 0.02 K per year, and the mean imbalance of the radiation over those years is below 0.5 W/m². The trend is the slope of the least-squares line. If the trend stays below 0.02 K per year for 20 years, but the imbalance does not fall below 0.5 W/m², the run stops as unbalanced.
- The year in the capsule and the legend is the number of finished model years, so a new run shows year 0.
- A world keeps one run. A change to a setting makes its result out of date. The globe then dims, and the ramp of the legend has stripes. The result stays until the next run replaces it. When an undo or a redo brings back the settings of the run, the result is current again.
- A run starts from a fixed initial state, so the result does not depend on the order of the edits.
- The month bar selects one of 13 maps of the result: the mean of each month, and the annual mean. It is a control of the view, not of the run. It always works, also during a run. During a run, the globe shows the chosen month of the last finished model year and updates at the end of each model year, and the legend reads "Temperature · July · year 14". A stable result shows the mean of each month over the last years of the run.

Restart discards the run and starts again from year 0. The Run panel holds the quality, the time per year and the time left in the year, the global mean with a chart of each year, the energy balance (absorbed sunlight and outgoing heat), and the Timing list. The time per year is the mean time of the finished model years of the run, from the first one that the app timed in full. It includes the finishing step. The Timing list gives the seconds of each part of a model year, the longest first. The parts are the parts of the step on the CPU, the ocean currents and the finishing step of each month, and, on the GPU, the wait of the CPU for the GPU. A second list gives the parts that run on the GPU. The GPU times them with timestamp queries on one step in ten, if the device has timestamp queries. Their time is inside the wait for the GPU. The time left in the year is the estimate of the capsule, and shows only while the run goes on. A quality that does not fit in memory is off.

### Climate panels

- Legend: the layer on the globe, the month, and the ramp with its unit, or the classes with their share of the land.
- Layers: the outputs in groups, with one choice, and the overlays as switches. A highlight marks the layer on the globe. A layer of the sea shows the land in gray, and a layer of the land shows the sea in gray. The app hides an output that the model of the build cannot make.

| Group | Layers |
| --- | --- |
| Climate | Temperature, Precipitation, Snow, Aridity, Climate class |
| Atmosphere | Pressure, Wind speed, Humidity, Dew point, Wet-bulb temperature, Cloud cover |
| Oceans | Current speed, Sea surface temperature |
| Life | Vegetation, Soil water |
| Surface | Terrain, Ice and snow |

Snow is the snowfall as water, in mm/day. Humidity is the relative humidity. The app derives Humidity, Dew point, Wet-bulb temperature, and Aridity from the outputs, as `docs/isotherm/SCIENCE.md` gives under "Derived values". The annual map of a value of the air is the mean of its twelve monthly values. Aridity is the precipitation over the potential evapotranspiration, of the year on the annual map and of the month on a monthly map. A place with no evapotranspiration is humid. Only the temperature, the ice cover, and the climate class have values at the resolution of the terrain. The climate class of a texel comes from its fine temperature and from the precipitation of the land cells around it, and it is the same in each month. The other layers show the values of the cells, and a layer of the sea or of the land blends the cells to the coast of the terrain.
- Point: a tap on the globe places the point marker. The panel shows the coordinates, the height, the climate class, and a climograph of the monthly temperature and precipitation. On the desktop, the status bar also shows the value under the pointer.

### Terrain and world file

A world has one heightmap that holds the land and the sea floor. A grey or color image of 8 or 16 bits has no units, so the import asks for the lowest height, of black, and the highest height, of white, with defaults of −8,000 m and 8,000 m. An 8-bit image shows a warning that the heights can show steps. A GeoTIFF with samples in meters keeps its heights. A Vale project file shows its height layers, and you pick one. A project with one height layer needs no pick. The sea level slider runs from the height of black to the height of white, and the globe shows the new coast while you drag. One drag is one undo step.

The world file is a GeoPackage that only Isotherm writes. It holds the planet record, the tiles of the heightmap, the range in meters, the sea level, the result of the run, and the undo log. Isotherm refuses a Vale project as a world file.

On iOS, the app saves the state of the model to the world file once each time it leaves the foreground. The main thread takes the state, and another thread writes it, inside a background task of the system. A newer state is never replaced by an older one. A run on the GPU, and a run whose model still builds, pause when the app leaves, because iOS does not allow GPU work in the background. They continue when the app comes back. The system stops the frames in the background, and a run on the CPU continues when the app comes back. The working copy goes to iCloud Drive at a frame after the return, or at the next start if the system ends the app. The app never saves a failed run. A pause also saves the run, and so does the end of the app on the desktop. The saved state also holds the running mean of the rain, the supply of vapor, the heating of the anvils, and the streamfunction of the damped mode, so a restored run on the CPU continues bit for bit. A tidally locked planet has a sidereal day equal to its orbital period, and it stays locked when its distance or its star changes. The quality setting offers only the grids that fit, as the section "Grid, time step, and memory" says.

### Export

"Export…" in the world menu opens the export form, as in Vale. The form exports the last result. It holds the layers, the format, the months, and the options of the format with their units. A preview shows the first layer in the chosen format, with the number of files and the size.

### Compact and desktop layouts

Below 600 points, the app has the compact layout of Vale, from `vale-shell`. The globe fills the screen. The top row holds a card with the world menu button and the view button, the run capsule, and a card with undo and the Panels button. The first row of the world menu is "Worlds". The capsule has short texts, for example "Stable". During a run, the text has two lines: the year, and the short name of the month below it. The ring is around Pause or Play, and the capsule has no time left.

The sheet shows one panel. The open panels are the tabs of its header, and its Close button closes the panel that shows. The Panels menu opens a panel in the sheet. The legend is a panel, as on the iPad. A tap on the text of the capsule opens the Run panel. A drag on the header moves the sheet to one of three places: the full height, the half height, or the title row.

Below 450 points, the section cells are a row card at the bottom. The sheet grows up from the card, and the cells are its footer. From 450 points, for example on the outer screen of iPhone Duo, the cells are a rail at the right edge, below the camera, and the sheet is at the left of the rail. The cells show icons only. A tap on a cell opens the card of its section above the row card or at the left of the rail. The card closes as on the iPad.

The month bar is above the sheet or the row card. It shows the name of the period and a track with a slot for each month. After a gap, the last slot is Annual. A tap or a drag on the track moves the knob to the nearest slot.

The desktop layout follows the section "Desktop layout" of the Vale design. The title bar holds the world name, the run capsule, and the view menu. The section rail and the column of the open section are at the left, and the dock is a column at the right. The column of the section has a header with no Close button, and a tap on the cell of the section closes it. The legend is a card at the top right of the canvas. The status bar shows the value under the pointer.

Headless commands run the same crates as the app, as in Vale:

```sh
cargo run --release -p isotherm-app -- --project world.gpkg --run-years 30 --export-geojson koppen zones.geojson
cargo run --release -p isotherm-app -- --project world.gpkg --run-years 30
cargo run --release -p isotherm-app -- --preset earth --grid 32 --run-years 30 --score-observations
cargo run --release -p isotherm-app -- --preset earth --grid 32 --run-years 30 --score-koppen
cargo run --release -p isotherm-app -- --layout pad --screenshot target/app/pad.png --size 1194x834
```

## Phases

Each phase has a "done when" list in its GitHub issue, as in Vale. From phase 1 on, a phase is done only when it works on desktop, on iPad, and on iPhone.

| Phase | Name | At the end of the phase |
| --- | --- | --- |
| 0 | Specification and skeleton | `docs/isotherm/DESIGN.md` and `docs/isotherm/SCIENCE.md` exist. `vale-globe` and `vale-shell` exist, and Vale builds and passes its tests with them. Isotherm shows a sample world on the globe on four platforms in CI, and each PR arrives on an iPad and an iPhone through TestFlight. |
| 1 | World and globe | You import a heightmap, set the sea level, and see the world on the globe and the flat map, on desktop, iPad, and iPhone. The project file saves and opens. |
| 2 | Energy balance | Tier 1 runs on the GPU with a CPU reference. You set the star, the orbit, the tilt, and the day length, and you see the temperature and the ice, month by month. The temperature and the sea ice of the Earth preset pass the checks of phase 2 against observations in CI. |
| 3 | Circulation and water | Tier 2 runs on the statistical-dynamical air, and the finishing step gives the temperature and the rain on the finishing grid. Winds, rain, snow, currents, and clouds show. The Köppen classes show, and the Earth preset reaches 70 % agreement in CI. The precipitation, the pressure, the winds, the clouds, the sea surface temperature, the currents, and the regional checks of the Earth preset pass in CI, and so do the temperature over land and the Arctic sea ice in September. |
| 4 | Vector export | GeoJSON and GeoPackage export of all output kinds, from the app and from the command line. The Vale project export works, and Vale opens the file. |
| 5 | Other worlds | Classes for slow rotators and tidally locked worlds, binary stars, moons and tidal heating, thick and thin atmospheres, and the habitability profile. |
| 6 | Presentation | The satellite view, posters with a title and a legend, and animations of a year. |
| 7 | Tier 3 | The deep ocean option, tides, and the runaway test. The Earth preset reaches 80 %, and each check against observations has a stricter target. |
| 8 | Version 1 release | The App Store, a notarized macOS build, and Windows and Linux builds. |

Phase 4 comes before phase 5 on purpose. The GeoJSON export then exists early, and the export of each later output is a small step.

## Changes to the Vale repository

The Vale repository holds both apps. These rules of the repository apply to Isotherm.

- `README.md` and `CLAUDE.md` say that the repository holds two apps.
- The rule "give each crate a `vale-` prefix" allows the `isotherm-` prefix for the crates of Isotherm.
- The documents of Isotherm are in `docs/isotherm/`: `DESIGN.md`, which is this document, and `SCIENCE.md`.
- The documents can use public information about other apps. They forbid only copying the code, the text, the names, and the art of other apps.
- The GitHub issues of Isotherm have the label `isotherm`, and Isotherm has its own epic issue.
- The license is `MIT OR Apache-2.0` for all crates.

## Risks

| Risk | Answer |
| --- | --- |
| The model is too slow on an iPhone. | The SD model at 32 takes about 5 s for each model year on an iPhone, and a run takes about 2 minutes. The finishing step runs once a month. |
| iOS memory limits. | Keep only the monthly means, not each step. A unit test counts the memory of each finishing grid, and the app offers only the qualities that fit in the memory that the system gives at the start. On a desktop system, that is 75 % of the free memory. |
| The SD model cannot reach the targets, because its winds come from a diagnostic. | The regional checks show where the winds limit the score. Phase 7 can study a two-layer shallow-water model for the winds. |
| The finishing step moves rain in a way that the simulation does not support. | The finished rain keeps the rain of each cell of the simulation grid, and the checks compare the finished values with the 1° climatology. |
| The results are not plausible. | The checks of the Earth preset against observations in CI from phase 2, the Köppen score from phase 3, and a gallery of reference worlds (a desert world, an ocean world, a tidally locked world) with screenshot tests. |
| The GPU results differ by vendor. | The CPU reference and the tolerance tests. The class maps compare by agreement, not by exact pixels. |
| A slower CI for both apps. | Path filters, and the existing rule to test only the crates that a change touches. |
| egui on a small phone screen. | Vale already has the sheet layout below 600 points. Test the iPhone layout with `--layout pad --size 390x844` screenshots from phase 1. |
| A name or a look that is too close to the original. | Before the release, search the App Store for a conflict with the name. |

## Decisions

1. Isotherm is the working name.
2. Isotherm lives in the Vale repository and workspace. The shared parts become `vale-` crates.
3. iPhone support starts in phase 1.
4. The desktop builds do not go to Steam.
5. The statistical-dynamical model is the only air model. A finishing step adds the detail of the terrain.
