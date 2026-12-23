# Handoff: PR #1096 for issue #1084 (band edges with no stairs)

Delete this file before the work goes to the PR branch. It must not merge.

## Keep the context small

The last session used far too much context, and the user was unhappy about it. Use subagents where possible.

- Give each item under "Work left" that needs code reading, a build loop, or a benchmark to a subagent. Ask for a short result: what changed, pass or fail, and a table of at most 10 lines.
- Do not read `field.wgsl`, `globe.wgsl`, `band_edge.rs`, `gpu.rs`, or a test log in the lead session. A subagent reads them.
- Send the output of tests and benchmarks to a file. Bring back only the lines that fail and the final numbers.
- The lead session commits, talks to the user, and updates the PR. Compact after each commit.
- Two subagents must not run GPU benchmarks at the same time, because they change the times of each other.

## State

- PR https://github.com/zachhannum/vale/pull/1096 is open from `fix/1084-band-edge-stairs`, at commit 07a95c0d. All local checks passed at that commit. In CI, only "Start the app in an emulator" failed, because Gradle could not download Kotlin. A rerun of the failed job was started. At the last look, no check failed.
- This branch, `wip/1084-stroke-speed`, is the PR branch plus one unfinished commit. Do not merge it. Take the commit into the PR branch after it works.
- The user filed no new requests except these. Issue #1095 is the separate "Interpolation" switch. Do not work on it here.

## What the user asked last

"I am a little bit worried about live performance of the raster when in band mode, because I personally use the brushes a lot when in that mode for drawing."

## What the measurements show

GPU time of the layer pass on the GTX 1080 at 2388x1668 pixels, on a hard case: a rough coast and rough land, with the default 11 stops. The clock of the GPU changes between runs, so differences below about 20% mean nothing. Compare only runs that alternate in one process.

| Case | Edges off (about main) | Edges on (the PR) |
| --- | --- | --- |
| Flat view, zoom 48, no hillshade | 2.8 ms | 9.8 ms |
| Flat view, zoom 48, hillshade | 6.9 ms | 13.0 ms |
| Globe stroke, zoom 48, no hillshade | 0.09 ms | 0.36 ms |
| Globe stroke, zoom 150, hillshade | 1.7 ms | 3.4 ms |

- On smooth ground the times are about equal. Where a heightmap pixel is smaller than one point, the edge code is off.
- On the globe, a stroke redraws only a rectangle. In the flat view of the PR, a stroke redraws the whole view. This is the main problem.
- Texture reads are not the slow part. `textureGather` gave no clear gain, and it is not in the code. The loop over the stops is about half of the extra time.

## What the unfinished commit has

1. The hillshade uses the plain field that the color pass already read (`plain_field`, `plain_ready`). With the hillshade on at zoom 48, the flat view went from 13.0 to 10.9 ms with the edges on, and from 6.9 to 3.8 ms with the edges off. No picture test ran on this yet.
2. Places far from an edge skip the spread math (`FAR` in `band_edge.rs`, `EDGE_FAR` in `field.wgsl`). The gain is small, about 10%, and not certain. The band edge and Polygonize unit tests and the 7 terrain GPU `shader` tests passed after it.
3. The flat view redraws only the pixels of a change (`crates/vale-globe/src/flat_change.rs`, `flat_damage_rect` in `gpu.rs`, `Cell` in `flat.rs`). It compiles. NO test ran on it yet.
4. A GPU test of item 3 in `tests/globe/stop_lines.rs`: `a_stroke_in_the_flat_view_draws_its_rectangle_and_keeps_a_picture_equal_to_a_full_draw`. It never ran.
5. A manual test, `manual_gpu_times_of_a_stroke_in_bands` in `tests/brush_times.rs`, prints the GPU time of each pass during a stroke. It uses zooms 1, 4, and 16. Zooms 16, 48, and 150 are the useful ones, so change them.

`/tmp/claude-1000/-home-zhannum-git-vale--claude-worktrees-bridge-cse-01RsmJvm1C6Yh8yFSgzbtfHc/fd22f6db-e881-51ac-bfe8-be11678d8cfc/scratchpad/bench_hack.patch` has the temporary switches that turn the edges off (`TMP_NO_EDGES`) and make the rough ground (`TMP_ROUGH`). Never commit it. The folder can go away at a reboot.

## Work left

1. Subagent: run the new flat view test and `a_stroke_across`, and correct the code until no pixel differs from a full draw. Add unit tests to `flat_change.rs` as for `damage_rect`.
2. Subagent: measure strokes in the flat view and on the globe again, also with band lines on. With lines on, the height passes of `edges.rs` possibly redraw the whole view for each frame of a stroke. If that is true, tell the user before a larger change.
3. Subagent: run the checks. For `vale-terrain`, `vale-globe`, and `vale-app`: `cargo fmt --all --check`, `cargo clippy -p <crate> --all-targets`, and `cargo test -p <crate>`. Then the GPU tests for the globe (`stop_line display hillshade masks layers band_edge render`), flat, frame_raster, atlas, export, and extent, with `DISPLAY=:99` and `--skip manual_`. The full run takes about 45 minutes. `/tmp/claude-1000/-home-zhannum-git-vale--claude-worktrees-bridge-cse-01RsmJvm1C6Yh8yFSgzbtfHc/fd22f6db-e881-51ac-bfe8-be11678d8cfc/scratchpad/checks.sh` runs it all.
4. Lead: split the commit into small commits, put them on `fix/1084-band-edge-stairs`, and push. Update the frame times in the PR body, and watch CI.
5. Lead: remake the after pictures (the command is in the PR body), and show them with the Read tool if they changed. The user has not approved the pictures yet.
6. Tell the user what is still open: the approval of the pictures, and the frame time on an iPad with strokes in the Bands display, in the flat view and on the globe.
7. Delete the branch `wip/1084-stroke-speed` only if the user agrees.

Read `CLAUDE.md` first. Claude does not merge. Do not use a bare `git stash`.
