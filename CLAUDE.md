# Vale

Vale is an app for drawing fictional worlds and making maps of them, for desktop, iPad, and iPhone. You draw the world on a globe. The design is in `docs/DESIGN.md` and in the topic files of `docs/design/`.

Before you plan or write code, read `docs/DESIGN.md`. It gives the goals and an index of the topic files. Then read only the topic files of the task.

## Commands

`docs/USER-GUIDE.md` describes what the app does, and `docs/DEVELOPMENT.md` lists its flags. On the desktop, the app opens in the desktop layout. The flag `--layout` chooses `desktop`, `plain`, or `pad`, `--theme` chooses `stone` or `fog`, and `--platform` chooses `mac`, `win`, or `linux`. This command opens the window:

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

This command builds the app and starts it on a connected Android tablet:

```sh
scripts/app-android.sh
```

This command runs the labeler demo, which labels Natural Earth data and writes a PNG:

```sh
cargo run --release -p vale-labeler-demo -- --preset world --out target/demo/world.png
```

## Rules

- The project is one Rust workspace. Put each crate in `crates/`. Give each crate a `vale-` prefix. A patched copy of a third-party crate keeps its name and goes in `vendor/`, with a README that lists the change.
- `vale-labeler` must not depend on any other Vale crate. It takes page-space geometry and returns placed text.
- The labeling engine is a clean-room design. Use published research and the public Esri documentation only. Do not read or decompile Esri code.
- You can use public information about other apps, for example a store page or a manual. Do not copy the code, the text, the names, or the art of another app.
- The license is `MIT OR Apache-2.0` for all crates.
- Do not name a binary `vale`, because a popular prose linter uses that command name.
- Wholesale procedural world generation is a permanent non-goal.
- All UI is iPad first. Design each screen, panel, and dialog for the iPad layout, with the theme and the widgets of `ui/pad` and with touch-size controls. A feature is not done until its iPad UI is done. The desktop UI follows the desktop mockups in `docs/mockups/desktop` and `docs/design/desktop.md`. If no mockup shows a screen, use the patterns of the nearest desktop mockup.
- A mockup in `docs/mockups` commits its HTML and its scripts. Do not commit the rendered screens or other pictures that a script or the app can make. The README of the mockup gives the commands that make them.
- If a change contradicts the design, update the design file of its topic in the same change.
- The design documents describe the current choices, not fixed rules. If another method or design gives a better result, propose it with the evidence. Do not reject a change, and do not argue against the user, only because a design document says otherwise.
- Reference files for the demo are updated with `VALE_UPDATE_REFERENCE=1`.

## Work tracking

- GitHub issues track the work.
- The issue "Vale roadmap" has the topics as its sub-issues, and each topic has its issues as sub-issues, in the order of the work. Topics have the label `topic`, and they do not close. Do not make epics.
- Put each new issue under one topic, at its place in the order. If the beta needs the issue, add the milestone "Beta".
- The GitHub project "Vale roadmap" of the organization `vale-atlas` shows the issues on a board. Add each new issue to it, and set its Topic and its Status. Each status has one meaning:
  - Now: someone works on the issue. Set it when you start.
  - Next: the short list that comes directly after Now, with 12 issues at most. Only the user adds an issue to it.
  - Backlog: the issue is planned, but it is not on the short list yet.
  - Later: the issue is not planned soon.
  - Done: the issue is closed. This status closes the issue, so do not set it by hand.
- An issue that the beta needs is in Now, Next, or Backlog, and not in Later.
- If the work of an issue is only for some devices, add the label of the device: `windows`, `macos`, `linux`, `desktop` (all three), `ios` (iPad and iPhone), `android`, or `mobile` (iOS and Android). An issue for all devices has none of them.
- If the issue is a fault in the app, add the label `bug`.
- If a user of the app gets nothing from the issue, add the label `internal`. Examples are tests, CI, scripts, measurements, and plans.
- Do not use the label `beta`. The milestone "Beta" is the only mark of the beta.
- The public roadmap at https://vale.typeworks.dev shows each issue of the project, with its title, its text, and its labels. It leaves out the issues with the label `internal`. Do not put private information in an issue.
- Each issue has a list that starts with "This task is done when". That list is the definition of done.

This command makes an issue under the topic "Rock layers". Leave out the flags that the issue does not need. `gh issue list --label topic` gives the numbers of the topics.

```sh
gh issue create --title "<title>" --body-file <file> --parent 338 --milestone Beta --label bug --label android
```

This command adds the issue to the project, and sets its Status and its Topic. Without a topic, it changes only the Status. The token of `gh` needs the scope `project`.

```sh
scripts/roadmap.sh <issue> Backlog "Rock layers"
```

## Implementing changes

- Before you start the work on an issue, set its Status to Now: `scripts/roadmap.sh <issue> Now`. A plan or a question about an issue does not change its Status.
- While the PR is open, the Status stays Now. The merge closes the issue, and the project then sets Done.
- If you stop the work and no PR is open, set the Status that the issue had before.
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
- Before the first edit, find each design decision that the issue and the design leave open. Plan it one time, with a planning subagent.
- If a feature spans more than one crate, give each crate to one subagent. If another crate depends on a crate, commit that crate first. Independent crates can run in separate worktrees at the same time.
- The lead session commits, makes sure that each item of the "done when" list is true, and opens the PR. A subagent returns a diff or a plan. It does not own the definition of done.
- Do not start a subagent for one lookup or for an edit to one file.
- Run a command with long output in the background. Examples are `cargo build`, `cargo test`, `cargo clippy`, and `gh run watch`. Bring only the lines that fail into the context.
- Read a generated file or a data file only at the section that changes. Examples are a reference file and Natural Earth data. Before you open a changed reference file, look at `git diff --stat`.
- After you edit a file, do not read it again. If the change does not apply, Edit and Write fail with an error.
- Do not read an unrelated crate "to be safe".
- After the tests pass and a commit lands, compact the session. Do not wait for an automatic compaction in the middle of a task.

## Schema changes

The project file is in format 2. `FORMAT_VERSION` and the migration steps are in `crates/vale-store/src/gpkg.rs`, and `docs/design/data-model.md` describes the format.

- One function, `create_schema`, makes the schema of a new file. A change to the schema changes `create_schema`.
- Each change to the schema on `main` adds one migration step and increments `FORMAT_VERSION`. A PR adds one step for its final schema, and no step for its intermediate states.
- Do not change a migration step after it is on `main`.
- A PR that increments the format adds the fixture project of the new format. Make it with `VALE_WRITE_FIXTURE=1 cargo test -p vale-store --test fixtures -- --ignored manual_write_fixture`. During the work on a branch, remove the fixture of the new format and make it again after each change to the schema.
- Do not change or remove a fixture of a format that is on `main`. CI fails such a PR.

## Pull requests

- Before you start a task, pull the latest `main` (`git fetch origin main`), and start the branch from it. Before you push, rebase the branch on `origin/main`.
- Use one branch for each issue: `feat/<issue>-slug`, `fix/<issue>-slug`, or `chore/<issue>-slug`.
- If a PR fixes a bug, start its title with "Fixes" and name the bug that the user sees, for example "Fixes the worlds menu going off the screen on short screens".
- Write `Closes #N` in the PR description. Before you ask for review, make sure that each item of the "done when" list is true.
- Do not wrap PR and issue bodies. Write one line for each paragraph and each list item, with blank lines between them. GitHub shows a single newline as a line break.
- Before you push, run these commands for each crate that the change touches, and make sure that all three succeed. Replace `<crate>` with the name of the crate. A crate that the change touches has a changed file. Do not run these commands for a crate that only uses a changed crate, for example `vale-app` after a change to `vale-shell`. CI tests that crate.

  ```sh
  cargo fmt --all --check
  cargo clippy -p <crate> --all-targets
  cargo test -p <crate>
  ```

- If these commands passed and you then rebase the branch on the latest `main`, do not run them again. Push the branch, and let CI do the checks of the rebased code.

- CI gives the app a level from the changed files. If a crate changes, CI runs all the jobs of the app. If only a file of the workspace changes, for example `Cargo.lock`, CI runs a smoke job: it builds the app, and it builds the app for the iPad simulator. If only documents change, CI runs only the format check. `scripts/ci/levels.py` has the rules.

- If a crate has more than one test file, you can run only the test files that cover the change, for example `cargo test -p vale-app --test pad`. Do not run `cargo test --workspace` before a push. The full run is the work of CI.

- The tests have three tiers. The fast tier is the unit tests and the app tests with no harness. The UI tier is the tests with an egui harness and no GPU pixels. The GPU tier is the tests that read pixels from a GPU render. A GPU test has the attribute `#[ignore = "gpu"]`. CI runs the GPU tier on each push to `main` that changes the app. To run it on a branch, start the workflow "Test" from the Actions tab. Before a push, run the fast tier and the UI tier with `cargo test -p <crate>`.

- Run only the GPU tests that cover the change, by name. This command runs the GPU tests of `globe.rs` that have `hillshade` in the name:

  ```sh
  DISPLAY=:99 cargo test -p vale-app --test globe -- --ignored hillshade
  ```

- The development machine has an NVIDIA GeForce GTX 1080. A headless Xorg server runs on display `:99`, and Vulkan finds the GPU only through that display. Set `DISPLAY=:99` for each command that uses the GPU: the GPU tests and the screenshots. Without it, wgpu uses the software renderer llvmpipe, which is slow. The warning `libEGL warning: failed to open /dev/dri/...` is normal. To make sure that a command uses the GPU, run `nvidia-smi` while the command runs, and find the process in its list.

- Put a new test that reads GPU pixels in the GPU tier. If a test needs a GPU only for a picture that a person looks at, save the picture with `screenshot::save`. It renders only when the variable `VALE_SCREENSHOTS` is set. A test that only saves pictures or gives times has the prefix `manual_`, and CI skips it.

- If the PR has CI runs, watch them with `gh run watch`. After they pass, ask for review.
- When you implement an issue, open a PR at the end of the work, without waiting to be asked.
- Claude does not merge. A person reviews and merges each PR.
- Do not force-push `main`. While the PR of a feature branch is open, you can rewrite the history of that branch.
- Do not add Co-Authored-By trailers to commits.

## Releases

- To make a beta release, start the workflow "Release" from the Actions tab on `main`, and select major, minor, or patch. The workflow increments the workspace version, commits to `main`, and pushes the tag `vX.Y.Z`. The push of the tag makes the TestFlight build for the external group and the GitHub Release. `docs/DEVELOPMENT.md` gives the details.
- Do not change the workspace version in a PR. The workflow "Release" changes it.
- Do not push a tag `vX.Y.Z` by hand, and do not move the tag `dailies`. CI moves it.

## UI text

The documentation rules and the `simple-english` skill do not apply to text in the UI. UI text is short, clear, and professional, and it follows the conventions of macOS and iPadOS.

- A button or a menu item is a verb and a noun in sentence case, with no article, for example "Delete frame" and "Add page".
- A command that opens a dialog, a form, or a file picker ends with "…".
- A field label is a short noun.
- Do not add a hint that explains a control, a mode, or a choice. The label is the explanation. If the label is not clear, change the label.
- Text below a control is only an error, a warning before a change that you cannot undo, or a result. Each is one short sentence, and so is an empty state.
- One term names one thing in both layouts.
- Do not use a dot (·) or a similar character as a delimiter. Use space, a second line, a muted color, or the punctuation of a phrase.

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
- Do not track plans, releases, or the state of the work in `docs/`. The documents describe the current design, and the roadmap on GitHub tracks the work.
- Do not include links to code, PRs, issues, or error pages.
- Do not explain why you did not use an alternative.
