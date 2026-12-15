# Vale and Isotherm

This repository holds two apps in one Rust workspace.

- Vale is a GIS for fictional worlds, for desktop, iPad, and iPhone. You draw the world in the app, on a globe. The design is in `docs/DESIGN.md`.
- Isotherm is a climate simulator for invented planets, for the same platforms. The design is in `docs/isotherm/DESIGN.md`, and the sources of its climate model are in `docs/isotherm/SCIENCE.md`.

Read the design of the app that a task changes before you plan or write code. The rules below apply to both apps, unless a rule names one app.

## Current phase of Vale

The labeling prototype is done. The `vale-labeler` library labels points and lines from Natural Earth data, and the demo writes a PNG. This command makes the PNG:

```sh
cargo run --release -p vale-labeler-demo -- --preset world --out target/demo/world.png
```

An app prototype also exists. It is a vertical slice through phases 2, 4, 6, 8, and 9, ahead of the phase order. None of those phases is done. The first start opens on a start screen that lists the projects, and a later start opens the project of the last run. A project opens on the globe workspace, and the workspace switch opens the Atlas workspace, with the pages and the map frames. The globe workspace has a list of the layers, and the globe draws the vector layers. On the desktop, the app opens in the desktop layout of `docs/DESIGN.md`. The flag `--layout` chooses `desktop`, `plain`, or `pad`, `--theme` chooses `stone` or `fog`, and `--platform` chooses `mac`, `win`, or `linux`. This command opens the window:

```sh
cargo run --release -p vale-app
```

This command renders the full UI to a PNG without a window:

```sh
cargo run --release -p vale-app -- --screenshot target/app/ui.png --size 1440x900 --report
```

This command renders the desktop layout in the Stone theme:

```sh
cargo run --release -p vale-app -- --screenshot target/app/desk.png --size 1440x900 --theme stone
```

This command renders the iPad layout of the globe workspace to a PNG:

```sh
cargo run --release -p vale-app -- --layout pad --panel layers --screenshot target/app/pad.png --size 1194x834
```

This command renders the globe workspace of an iPhone 16 in portrait, with its safe area:

```sh
cargo run --release -p vale-app -- --layout pad --screenshot target/app/phone.png --size 393x852 --safe-area 59,0,34,0
```

This command builds the app and starts it on a connected iPad:

```sh
scripts/app-ipad.sh
```

A globe prototype also exists, in `vale-globe-proto`. It tests pen drawing on a globe and Apple Pencil input through egui, ahead of phase 1. A first test on an iPad showed smooth painting, pressure, and palm rejection. The app gets 120 pen samples per second and no hover events, as the winit source predicted. `crates/vale-globe-proto/README.md` has the test list. The first command opens the window on the desktop. The second command builds the app and starts it on a connected iPad:

```sh
cargo run --release -p vale-globe-proto
scripts/globe-proto-ipad.sh
```

The app prototype saves the world, the vector layers, and the raster layers to a GeoPackage project file. The file also holds the undo log and a small picture of the globe for the start screen. The file also holds the style of each layer, the snap targets of each layer, the collections of layers, the SVG symbols that the user adds, and the maps, the map styles, the pages, and the map frames of the atlas. The style of a raster layer holds its colors: the color stops with their lines, the band colors, the display, the opacity, and the blend mode. A raster layer is a layer in the one draw order, and the globe, the flat view, and the map frames blend the visible raster layers by their opacity and blend mode. An image layer keeps the colors and the transparency of a PNG, TIFF, or PSD file, and it is in the same draw order. The flag `--export-heightmap` exports the first height layer of a project file as a GeoTIFF, PNG, or RAW file. On iPad, the projects are in a local folder and in an iCloud Drive folder, and the Files app shows both. The prototype leaves out the overview of the pages. It also leaves out editing tools other than the line tool, the polygon tool, the Polygon brush, the point tool, the Select tool, reshape, split, Subtract, merge, and Vertex. `README.md` has the full list.

The current phase is phase 0, the iPad test loop and CI. When each PR arrives on the iPad through TestFlight, and CI builds all four platforms, the phase is done.

The phase table in `docs/DESIGN.md` gives the order of the work after that. When a phase is done, update this section.

## Current phase of Isotherm

Isotherm is in its phase 0, the specification and the skeleton. The work on Isotherm is paused, and CI does not run the jobs of Isotherm. To test Isotherm on a branch, start the workflow "Test Isotherm" from the Actions tab. The phase table in `docs/isotherm/DESIGN.md` gives the order of the work. The GitHub issues of Isotherm have the label `isotherm`. When a phase is done, update this section.

The app `isotherm-app` opens the world of the last run, at its last view. On the first start, it opens the start screen, which lists the world files with a picture of each globe. On the start screen, "New world…" makes a world from a heightmap image, a Vale project, or the sample world. The Worlds button of a world opens the start screen. On iOS, the worlds are in a local folder and in iCloud Drive. A world opens in one workspace: the section rail and its cards at the left, the globe and the month bar at the center, and the dock with the panels Legend, Layers, Point, and Run at the right. The run capsule at the top starts, pauses, and restarts the run. This command opens the window:

```sh
cargo run --release -p isotherm-app
```

This command renders the iPad layout with the Air card and the Run panel open:

```sh
cargo run --release -p isotherm-app -- --layout pad --section air --panel run --screenshot target/isotherm/pad.png --size 1194x834
```

This command renders the UI of an iPhone 16 in portrait to a PNG, with its safe area:

```sh
cargo run --release -p isotherm-app -- --layout pad --screenshot target/isotherm/phone.png --size 393x852 --safe-area 59,0,34,0
```

This command builds the app and starts it on a connected iPad or iPhone:

```sh
scripts/isotherm-ipad.sh
```

A run uses the energy balance of tier 1, and the air, the water cycle, and the clouds of tier 2. The grids from 64 have a free primitive-equation core with column physics. The grid 32 has the preview, a statistical-dynamical air model. The app runs it on the GPU at each grid where the GPU step is faster than the CPU step, and on the CPU elsewhere. A run stops when the climate is stable. This command runs the model for 10 years on the CPU with no window, saves the run to the world file, and prints the yearly means. Add `--engine gpu` to run it on the GPU:

```sh
cargo run --release -p isotherm-app -- --project world.gpkg --run-years 10
```

This command runs the Earth preset at the coarse grid of 32, with the preview air model. It prints the checks against observations and the Köppen score. The grids 64, 128, and 256 run the primitive-equation core, which is too slow for CI. Their checks run locally on the GPU before a PR that changes the model. `scripts/isotherm-data/` has the scripts that make the terrain of the preset and the reference values. The section "Testing a change of the model" of `docs/isotherm/DESIGN.md` gives the local runs at 64, 128, and 256 on the GPU, and the warm start:

```sh
cargo run --release -p isotherm-app -- --preset earth --grid 32 --run-years 30 --score-observations --score-koppen
```

This command runs the checks of the core on the GPU. Run it at 64, 128, and 256 before a PR that changes the model:

```sh
DISPLAY=:99 cargo run --release -p isotherm-app -- --preset earth --grid 128 --engine gpu --run-years 30 --score-observations --score-koppen
```

## Rules

- The project is one Rust workspace. Put each crate in `crates/`. Give each crate of Vale and each crate that both apps share a `vale-` prefix, and give each crate of Isotherm an `isotherm-` prefix. A `vale-` crate must not depend on an `isotherm-` crate, except that `isotherm-export` can use `vale-store`. A patched copy of a third-party crate keeps its name and goes in `vendor/`, with a README that lists the change.
- `vale-labeler` must not depend on any other Vale crate. It takes page-space geometry and returns placed text.
- The labeling engine is a clean-room design. Use published research and the public Esri documentation only. Do not read or decompile Esri code.
- You can use public information about other apps, for example a store page or a manual. Do not copy the code, the text, the names, or the art of another app.
- The climate model of Isotherm comes from published papers and textbooks. Add the equations and the sources of each part to `docs/isotherm/SCIENCE.md`. Do not copy or closely translate code under a license that does not allow `MIT OR Apache-2.0`, for example the GPL code of PlaSim, ExoPlaSim, and Isca. You can use code under a compatible license, such as MIT, BSD, or Apache-2.0, and you must keep its notice. Give each constant a cited source. A paper is the first choice. If the only source is the code of a model, name the model and its version, and mark the constant as tuned in that model.
- The license is `MIT OR Apache-2.0` for all crates.
- Do not name a binary `vale`, because a popular prose linter uses that command name.
- Before you add Vello, Parley, or Krilla as a dependency, make sure of its current release status.
- Wholesale procedural world generation is a permanent non-goal of both apps. Isotherm has no terrain editor, and Vale is the tool for terrain.
- All UI is iPad first. Design each screen, panel, and dialog for the iPad layout, with the theme and the widgets of `ui/pad` and with touch-size controls. A feature is not done until its iPad UI is done. The desktop UI follows the desktop mockups in `docs/mockups/desktop` and the section "Desktop layout" of `docs/DESIGN.md`. If no mockup shows a screen, use the patterns of the nearest desktop mockup. Until the app has the desktop layout, a plain desktop version is sufficient.
- A mockup in `docs/mockups` commits its HTML and its scripts. Do not commit the rendered screens or other pictures that a script or the app can make. The README of the mockup gives the commands that make them.
- If a change contradicts `docs/DESIGN.md` or `docs/isotherm/DESIGN.md`, update the document in the same change.
- The design documents describe the current choices, not fixed rules. If another method or design gives a better result, propose it with the evidence. Do not reject a change, and do not argue against the user, only because a design document says otherwise.
- Reference files for the demo are updated with `VALE_UPDATE_REFERENCE=1`.

## Work tracking

- GitHub issues track the work. Issue #1 is the epic for version 1 of Vale, and Isotherm has its own epic. Each phase is an issue, and its tasks are its sub-issues.
- Each issue has a list that starts with "This task is done when" or "This phase is done when". That list is the definition of done.

## Implementing changes

- Commit as you go, in small chunks that you can test. Do not make one large commit at the end of a feature.
- Keep the work inside the "done when" list of the issue. A small fix that you see on the way can go in the same PR.
- Write one test for each item of the "done when" list that a test can prove.
- Before you update a reference file, look at the new output. Review a changed reference file as you review code.

## The look of the terrain brushes

- The user judges the look of a terrain brush by eye. A measurement or a statistic does not decide the look. Do not tune a brush to a number.

- A brush is generic. It makes many features of one kind, and no two strokes are alike. A real place in a reference picture is one example of that kind, not a target. Do not fit a brush to one place: not its sizes, its spacing, its count of islands, its gaps, or its depths. The brush must look natural for the kind of feature, with the variety of nature.

- For each change to the look of a brush, make pictures from before and after the change, with a real example of the feature beside them. Make pictures of several seeds, so the user can judge the variety. The picture command `sea_look` of `vale-terrain` makes them for the sea floor modes.

- Show each picture with the Read tool as soon as you make it, before you describe it. The user sees the pictures that the Read tool shows.

- Show the whole feature as well as a near view. For example, show the full length of an island chain, not only its young end.

- A change to the look is done only when the user approves the pictures. Put the commands that make them in the PR.

- The tests of a brush prove only that it works: equal results for equal input, a GPU result that matches the CPU result, one undo step, and the contract of each setting. Do not add or keep a test that measures the look, for example a size, a spacing, a slope, a depth, or a comparison with a real place. When you change a brush, remove its tests of the look. Do not change the look to make a test pass.

## Context usage

A feature session keeps its context small on purpose.

- If a lookup spans crates, give it to a subagent. Read only the files that you are about to change.
- Before the first edit, find each design decision that the issue and `docs/DESIGN.md` leave open. Plan it one time, with a planning subagent.
- If a feature spans more than one crate, give each crate to one subagent. If another crate depends on a crate, commit that crate first. Independent crates can run in separate worktrees at the same time.
- The lead session commits, makes sure that each item of the "done when" list is true, and opens the PR. A subagent returns a diff or a plan. It does not own the definition of done.
- Do not start a subagent for one lookup or for an edit to one file.
- Run a command with long output in the background. Examples are `cargo build`, `cargo test`, `cargo clippy`, and `gh run watch`. Bring only the lines that fail into the context.
- Read a generated file or a data file only at the section that changes. Examples are a reference file and Natural Earth data. Before you open a changed reference file, look at `git diff --stat`.
- After you edit a file, do not read it again. If the change does not apply, Edit and Write fail with an error.
- Do not read an unrelated crate "to be safe".
- After the tests pass and a commit lands, compact the session. Do not wait for an automatic compaction in the middle of a task.

## Pull requests

- Before you start a task, pull the latest `main` (`git fetch origin main`), and start the branch from it. Before you push, rebase the branch on `origin/main`.
- Use one branch for each issue: `feat/<issue>-slug`, `fix/<issue>-slug`, or `chore/<issue>-slug`.
- Write `Closes #N` in the PR description. Before you ask for review, make sure that each item of the "done when" list is true.
- Do not wrap PR and issue bodies. Write one line for each paragraph and each list item, with blank lines between them. GitHub shows a single newline as a line break.
- Before you push, run these commands for each crate that the change touches, and make sure that all three succeed. Replace `<crate>` with the name of the crate. A crate that the change touches has a changed file. Do not run these commands for a crate that only uses a changed crate, for example `isotherm-app` after a change to `vale-shell`. The smoke job of CI tests that crate.

  ```sh
  cargo fmt --all --check
  cargo clippy -p <crate> --all-targets
  cargo test -p <crate>
  ```

- CI gives each app a level from the changed files. If the app changes, CI runs all the jobs of the app. If only a shared crate or a file of the workspace changes, CI runs a smoke job: it builds the app, runs the unit tests of the crates that use the changed crate directly, and builds the app for the iPad simulator. If only documents change, CI runs only the format check. `scripts/ci/levels.py` has the rules.

- If a crate has more than one test file, you can run only the test files that cover the change, for example `cargo test -p vale-app --test pad`. Do not run `cargo test --workspace` before a push. The full run is the work of CI.

- The tests have three tiers. The fast tier is the unit tests and the app tests with no harness. The UI tier is the tests with an egui harness and no GPU pixels. The GPU tier is the tests that read pixels from a GPU render. A GPU test has the attribute `#[ignore = "gpu"]`. CI runs the GPU tier of an app on each push to `main` that changes the app. To run it on a branch, start the workflow "Test" for Vale or "Test Isotherm" for Isotherm from the Actions tab. Before a push, run the fast tier and the UI tier with `cargo test -p <crate>`.

- Run only the GPU tests that cover the change, by name. This command runs the GPU tests of `globe.rs` that have `hillshade` in the name:

  ```sh
  DISPLAY=:99 cargo test -p vale-app --test globe -- --ignored hillshade
  ```

- The development machine has an NVIDIA GeForce GTX 1080. A headless Xorg server runs on display `:99`, and Vulkan finds the GPU only through that display. Set `DISPLAY=:99` for each command that uses the GPU: the GPU tests of Vale and Isotherm, the screenshots, and a model run with `--engine gpu`. Without it, wgpu uses the software renderer llvmpipe, which is slow. The warning `libEGL warning: failed to open /dev/dri/...` is normal. To make sure that a command uses the GPU, run `nvidia-smi` while the command runs, and find the process in its list. This command runs the Earth preset of Isotherm on the GPU:

  ```sh
  DISPLAY=:99 cargo run --release -p isotherm-app -- --preset earth --run-years 10 --engine gpu --grid 128
  ```

- Put a new test that reads GPU pixels in the GPU tier. If a test needs a GPU only for a picture that a person looks at, save the picture with `screenshot::save`. It renders only when the variable `VALE_SCREENSHOTS` is set. A test that only saves pictures or gives times has the prefix `manual_`, and CI skips it.

- If the PR has CI runs, watch them with `gh run watch`. After they pass, ask for review.
- When you implement an issue, open a PR at the end of the work, without waiting to be asked.
- Claude does not merge. A person reviews and merges each PR.
- Do not force-push `main`. While the PR of a feature branch is open, you can rewrite the history of that branch.
- Do not add Co-Authored-By trailers to commits.

## UI text

The documentation rules and the `simple-english` skill do not apply to text in the UI. UI text is short, clear, and professional, and it follows the conventions of macOS and iPadOS.

- A button or a menu item is a verb and a noun in sentence case, with no article, for example "Delete frame" and "Add page".
- A command that opens a dialog, a form, or a file picker ends with "…".
- A field label is a short noun.
- Do not add a hint that explains a control, a mode, or a choice. The label is the explanation. If the label is not clear, change the label.
- Text below a control is only an error, a warning before a change that you cannot undo, or a result. Each is one short sentence, and so is an empty state.
- One term names one thing in both layouts.

## Documentation rules

These rules apply to code comments and to all documentation: this file, `docs/`, and the README files.

Do these things:

- Keep the text short.
- Write statements of how things are.
- Before prose lands, apply the `simple-english` skill to it. This includes comments, `docs/`, the README files, and PR and issue bodies.

Do not do these things:

- If the reason for something is obvious, do not document it.
- Do not repeat what the code or another document already says.
- Do not document deletions.
- Do not document changes over time. The history is in git.
- Do not include links to code, PRs, issues, or error pages.
- Do not explain why you did not use an alternative.
