# Handoff: the desktop UI of Vale

This file gives the state of the desktop UI design, so that a new session can continue the work. The next goal is an interactive prototype of the World workspace. The design is in the HTML mockups of this folder. `README.md` lists the files and the commands that make the pictures.

## The process so far

The owner asked for a new desktop UI, designed from the start, with the existing functions of the app. The owner rejected three earlier designs:

- A Mac-only design: too basic. The UI must work on macOS, Windows, and Linux.
- A dense dark design in the style of 2015 creative apps: no identity.
- Bold color palettes: too loud. The owner wants subtle color.

Three rounds of adversarial UX review then shaped the layout. Each round had one or two reviewers in subagents. The owner approved the result, with the changes below.

## The decisions

### Platform and look

- The app draws all of its UI. Only the window controls and the menu button change with the platform.
- There are two themes. Stone is the dark theme: warm gray stone, with a sage accent. Fog is the light theme: warm fog, with an ink accent. `kit.css` defines both, as `.t-stone` and `.t-fog`.
- The UI face is Instrument Sans. Map labels of realms and seas use Instrument Serif italic. Numbers use the tabular figures of Instrument Sans.
- The controls are neutral. The accent marks only the active tool, a selection, and a switch that is on. The tokens are `--sel` and `--sel-soft`.

### Material

- The canvas fills the window, under all of the UI.
- The docks are inset panels, 8 px from the window edges, with corners of 26 px, which match the round ends of the rail. The groups in a dock have corners of 18 px, and the rows of the layer list are capsules, so each surface follows the curve of its corner. The rail and the view control are 8 px from the docks and the window edge, as the docks are from each other. The owner chose this over corners of 16 px for all surfaces. They are of a dense frosted glass (the class `.slab`), so they read as calm surfaces of the same material as the glass controls.
- The radii are concentric. A surface inside another takes the outer radius less its inset: dock 26, group 18. Each control and each highlight is a capsule: tabs, rows of lists and tables, cells, fields, buttons, and menu items. A container has the same inset on each side, so that its end cells are concentric with it: the rail and the card of the mode list 11 px, the view control 6 px, and menus 6 px with a radius of 20. Only the paper and the thumbnails of pages keep small corners. `kit.css` gives the rule at the end of the file.
- Controls over the canvas are Liquid Glass (the class `.glass`): the tool rail, the view control, menus, and popovers. The app already has the shader of the glass (`crates/vale-shell/src/backdrop.wgsl`). The Fog theme needs a light band of tone in that shader, about 0.82 + 0.14v, in place of 0.16 + 0.19v.
- The title bar is clear. It holds the window controls, the left dock toggle, the world menu ("Aldmere ⌄"), the World and Atlas switch, and the right dock toggle.

### Layout

- The left dock holds the Layers panel. The Atlas workspace has the Pages panel there.
- The right dock holds the panel of the active tool at the top. Below it is one panel with the tabs Style, Layer, and Attributes, in that order. The lower panel folds while a brush is active, and it opens for a selection.
- The attribute table opens on demand, in a bottom dock between the side docks.
- The user can drag the tab of a panel to another dock edge, into the tabs of another panel, to a split, or over the canvas, where it floats. While the user drags, all targets show, and the target under the pointer is lit. The screen `world#dock` shows this.
- The tools are a glass rail at the left edge of the canvas. Undo and redo are at its foot, because pen users often have no keyboard. The user can snap the rail to another edge of the canvas, or use a strip across the top (`tools=strip` on `world#world`). The owner chose "Rail, configurable".
- Pinned sliders stand vertically on the rail, between the tools and undo, as in the iPad tool column.
- The rail works as the tool column of the iPad. The owner rejected a separate settings capsule. The brush cell shows the profile of the current mode, and a click on it opens the mode list at the right of the rail. Below the tools and a divider, the rail holds the controls of the active tool as cells: for Mountains, the area cell (Add or Subtract); for Select, Add, "Delete selection", "Merge…", and "Subtract"; for a map frame in the Atlas, Fit map. A cell shows its name on hover. The map and the scale of a map frame are at the top of the Frame panel.
- At the bottom right of the canvas, a glass control holds Globe or Flat, and zoom out and in.
- The brush mode list opens from the brush cell. It shows the recent modes first, a search field, and the groups Sculpt, Land, and Sea floor. Each mode has a profile glyph (`icons.js`, `G`).
- The start screen has an inset sidebar (Recent, On this Mac or On this computer, iCloud Drive on macOS only, Open file…) and a grid of world globes with their names.

### Terseness

The owner wants only the information that matters at the moment. These are removed or shown only on demand:

- The Export button. It is in the world menu and on ⌘E.
- The file size and the save state.
- Feature counts on layers, and the search field of the layer list.
- Always-on coordinates, the zoom percentage, and the scale bar on the globe.
- Repeated titles and subtitles.

An eye shows only on a hidden layer (crossed) and on the active layer.

### Sliders

The owner rejected thin sliders, filled bars, plain value rows that you drag, and a gradient strip for the limits. The owner then chose the slider that the app already has for the iPad (`crates/vale-shell/src/pad/number.rs`): a capsule track filled up to the value, and a round knob inside the track, 4 px from its edges. The fill ends just past the knob, the value is in its own field, and a pin puts the slider on the rail. The desktop uses this slider at a track height of 22 px. The fill takes the theme accent. `app.js` draws it with `aps()`, and draws the pinned form on the rail with `vsl()`.

### Maps in the mockups

- The sample world, Aldmere, is invented. `gen/terrain.py`, `gen/vectors.py`, and `gen/atlas.py` make its pictures.
- Seat symbols come from the realm data, so the map and the table agree.
- Realm names show only while the Realms layer is on.
- A selection on the map is an outline in the theme accent, with a halo.

## The screens

| Screen | Content |
| --- | --- |
| `world.html#world` | The World workspace with the Mountains brush on the Height layer |
| `world.html#modes` | The list of the brush modes |
| `world.html#dock` | A drag of the Layers panel to a split in the right dock |
| `world.html#select` | The flat view with a realm selected, its attributes, and the attribute table |
| `atlas.html#page` | A page of the atlas with the map frame selected |
| `start.html#recent` | The start screen with the menu of a world |

Add `?theme=stone` or `?theme=fog`, and `&os=win` or `&os=linux`, to the URL.

## The prototype

The owner asked for a prototype in a browser that the owner can click through. `proto.html` is that prototype. The section "Prototype" of `README.md` tells how to open it and lists its controls. It draws the parts of the static screens from one state, with the same `kit.css`, `app.js`, and `icons.js`. `atlas.js` and `atlas.css` hold the Atlas page, so that the static screen and the prototype draw the same page. These parts work:

- The tools of the rail. The pinned sliders and the panel of the tool change with the tool. The prototype still has the settings capsule, the old corners, and the old place of the rail and the view control. It must follow the static screens.
- The sliders in the dock and on the rail, typed values, and the pins.
- The mode list, with the recent modes and the search.
- The layers: the active layer, and hide and show. The Rivers, Borders, Cities, and Realms layers change the globe.
- The theme, the view (Globe or Flat), and the workspace (World or Atlas).
- The rail at each edge of the canvas. At the top or the bottom edge, the pinned sliders lie flat.
- The docking of the panels: to another dock, to the tabs of a panel, to a split, or over the canvas.
- A live globe in WebGL, which turns and zooms. The brush draws only its ring.

The prototype adds these parts, which no static screen shows. The owner did not review them yet:

- The panels of the tools other than the brush and Select, and the Style and Layer panels. They use the rows and the sliders of the brush panel.
- The capsule of the Polygon tool (Polygon or Polygon brush) and of the Measure tool (Distance or Area).
- The world menu, with the theme in it.
- A chevron that folds or opens a panel. It shows on a folded panel, and on an open panel while the pointer is over its header.
- "Show table" in the Attributes panel, and a close button on the table.

These are the limits of the prototype:

- Only Iskari Steppe has an outline when it is selected, because only its outline is drawn. A click in the table selects any realm.
- The Select tool selects only in the flat view.
- The Atlas workspace changes only its page and its tool. Its panels do not dock.

## Open items

- Rewrite the section "Desktop layout" of `docs/DESIGN.md` and `docs/mockups/README.md` to describe this design. Do it when the owner accepts the prototype.
- Run one more review round on the screens with the app's slider and the rail.
- The panel of the active layer (Style) is not mocked up in the new system.
- The owner reviews the prototype.
- No pull request is open. The branch is `chore/desktop-ui-mockups`.

## How the design work runs

These points describe how the owner works on the design.

- Render each changed screen with `./render.sh`, in Stone and in Fog. Look at each picture with the Read tool before you show it, and fix what is broken first.
- Before you show a larger change, run an adversarial review with one or two reviewers in subagents. Give them the pictures, `/tmp/mk/brief.md` (or a new brief with the same content: the features, the frequency of each task, and the principles above), and one lens each: the layout by how often each thing is used, the information and terseness, or the consistency between screens. Apply the findings, then show the owner.
- When the owner must choose between directions, make a sheet with the options side by side, as `palettes.html` and `values.html` do, and ask.
- Do not show information that the user does not need at the moment. Do not add features.
- To serve the gallery, run `python3 serve.py PORT` in this folder. Port 8765 can be in use by the gallery of Isotherm.

Two sessions can work on this branch at the same time: one on the prototype and one on the design. Before you push, run `git pull --rebase`.
