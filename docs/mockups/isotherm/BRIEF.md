# Isotherm UI brief

This brief is the design intent for the mockups in this folder. It is the input of the builder and of the reviewers. The mockups show the target of version 1. The README gives the phase of each part.

## Problem with the current UI

- Six workspaces in one switch (Worlds, Terrain, Planet, Simulate, Explore, Export) show the pipeline of the code, not the task of the user. Three of them are steps that the user does once.
- The run lives in its own workspace, so the user cannot see the run while they change the planet or look at a result.
- The user does not know how many years to run, or when the result is ready.
- A change to the planet deletes the run with no warning, and the globe goes blank. Undo does not bring it back.
- The globe does not say what it shows, in which month, or in which unit.
- Nothing tells a worldbuilder what a setting means, or how the result differs from before.

## Users and the core loop

The user is a worldbuilder, a writer, or a game designer, not a climate scientist. They have a heightmap, often from Vale. They want a plausible climate, and they want to know why it is so.

The core loop: change one planet setting, see how the climate changes, keep it or undo it. The second loop: look at a place, read its climate, compare places and months. The end of the work is an export.

## Structure

There is one workspace. The canvas is always the globe or the flat map.

- Left edge: the section rail, the inputs. It is in the place of the tool column of Vale and has its size (56 points wide), but its cells are the sections of the planet: Terrain, Star, Orbit, Rotation, Atmosphere, Moons. A tap on a cell opens the card of its section at the right of the rail. A second tap, or a tap on another cell, closes or swaps the card. The card stays open while the user looks at the globe. Below a divider, the rail has the Presets cell.
- Right edge: the dock of Vale, the outputs. Its panels are Layers, Point, and Run. The Panels menu has these three tiles.
- Top row: the world menu card at the left, the run capsule at the center, and the actions card at the right.
- Canvas overlays: the layer card at the top left of the canvas, the month bar at the bottom center, and the scale bar at the bottom left.
- Start screen: Worlds, as in Vale.
- Export: a command of the world menu that opens the export form, as in Vale.

Inputs at the left, the result in the middle, the details of the result at the right. The user changes a setting and sees the globe change without a switch.

## Shared with Vale

These parts are the same as in Vale, from `vale-shell`, with the theme of `ui/pad/theme.rs`:

- The world menu card and the actions card of the top row, with undo, redo, the Dock button, and the Panels button.
- The dock with panes, tabs, folds, and the width handle, and the Panels menu with tiles.
- The tool column frame and its cells, with a tooltip on a long press. The section rail uses them.
- Glass cards, menus, popovers, forms, toasts, the bottom sheet of the compact layout, segmented controls, steppers, sliders, switches, rows that push a page with a back row.
- The start screen pattern and the export form pattern.

## Top row

- World menu card: the Worlds button (folder icon) and the world name with a chevron. The world menu holds "Export…", "Rename…", "Duplicate", and "World file info".
- Run capsule, at the center. See "Run".
- Actions card: Globe and Flat as a segmented control, undo, redo, the Dock button, and the Panels button.

## Run

### Capsule

A capsule at the center of the top row. It has a play or pause button, a status text, and a ring of progress around the button. A tap on the text shows the Run panel in the dock.

| State | Capsule |
| --- | --- |
| No run | Accent button "Run climate" with a play icon. |
| Preview | Ring, "Preview · year 6", "About 20 s". A coarse run after a change. The globe updates at the end of each year. |
| Settling | Pause button, ring, "Year 14", "About 30 s". The time left comes from the rate of change of the global mean. |
| Stable | Check mark, "Stable · 32 years". The run stops by itself when the yearly global mean temperature changes by less than 0.05 K for 3 years. |
| Paused | Play button, "Paused · year 14". |
| Paused in background | On iOS: "Paused · resumes when you return". The world card says "Run paused · year 14". |
| Out of date | Amber dot, "Settings changed", "Run again" button. Only when "Update while editing" is off, or when the result is finer than Coarse. |
| Runaway | Warn color, "Runaway greenhouse · year 9". The run stops. The Run panel explains it. This is a valid result, not an error. |
| Failed | Warn color, "Run failed", "Restart". For a run that diverges. The Run panel gives the year and a hint. |

### Rules of the run

- Update while editing (on by default): when the user lifts the finger from a control, after 0.4 s with no change, a coarse preview starts. It starts from the state of the last run, so the globe moves toward the new climate year by year. A slider drag does not start a run on each tick.
- "Run again" and a run at a finer quality start from a fixed initial state, so a result does not depend on the history of edits. The Run panel says which kind made the result: "Preview from last state" or "Full run".
- A coarse preview never replaces a finer stable result. The finer result goes to Out of date, and the capsule says "Coarse preview".
- Times: a model year takes about 1.4 s on the coarse grid on a desktop, and a slab ocean settles in 20 to 50 years. A first full run takes about 30 to 70 s on a desktop and a few minutes on an older iPhone. A preview from the last state settles faster. The capsule always shows the time left, and the globe updates each year, so the user sees the direction of a change early.
- Results cache: the world file keeps the last 6 stable results, by a hash of the settings and the quality. Undo, redo, or a preset that gives settings with a cached result restores that result at once, as Stable.
- Previous result: when a new run starts, the last stable result becomes the previous result. The month bar has a Compare button. Press and hold shows the previous result on the globe. The Layers panel has the layer "Change since previous" for temperature and precipitation, with a diverging ramp.

### Run panel

- The status line of the capsule, larger, with the kind of run.
- Quality: Coarse, Medium, Fine, Finest, each with the time of a year on this device. A grid that does not fit is off and says "Needs more memory".
- "Update while editing" switch, "Stop when stable" switch.
- Convergence chart: the global mean temperature of each year, with the band of stability.
- Energy balance: absorbed sunlight and outgoing heat in W/m², and "In balance", "Warming", "Cooling", or "Runaway greenhouse", with one sentence that explains it.
- "Run again" and the run size in MB.

## Section rail and section cards

Each card is 320 points wide, glass, with the section icon and name in its header, and a close button. Each control shows the Earth value as a small tick or a hint, so a worldbuilder has a reference. Each section has a one-sentence hint at the top of its card, in plain words.

- Terrain: a histogram slider for the sea level (a horizontal histogram of the area at each height, with the handle at the sea level), the sea level in meters, and the share of land ("31 % land"). Below: the source file, "Replace heightmap…", and the heights of black and of white. One drag is one undo step.
- Star: type chips (M, K, G, F, A), a disk in the color of the light, the temperature, the luminosity. "Add second star".
- Orbit: the orbit figure, a top view of the star, the habitable zone as a green band, and the orbit of the planet, drawn from the values. Below: distance in AU, eccentricity, the month of the closest approach. A drag of the planet in the figure changes the distance.
- Rotation: the tilt figure, a small sphere with the axis and the sunlight, drawn from the values. Below: tilt, day length, and the lock choice: Free, Tidally locked, 3:2 resonance.
- Atmosphere: surface pressure, CO2, CH4, each a slider with a tick at the Earth value, and water: Dry, Earth-like, Humid. A line gives the greenhouse warming in K.
- Moons: a list of moons with mass and distance, and "Add moon".
- Presets: a card of preset tiles, each with a small globe picture and one line: Earth-like, Arid, Ocean world, Cold, Hot house, Tidally locked. A preset changes the star, the orbit, the rotation, and the atmosphere. It never changes the terrain or the sea level. A preset is one undo step, and a toast says "Applied Arid" with Undo.

Above the cells, the rail has no title. A cell shows a dot in the accent color when its section differs from the Earth preset.

The summary: the top of the Presets card, and the Planet summary row of the Run panel, give the facts that follow from the settings, as differences from Earth: "Year 412 days", "Sunlight +18 %", "Longer seasons", "In the habitable zone".

## Canvas

- Layer card, at the top left of the canvas: the name of the base layer and the month ("Temperature · July"), a horizontal ramp with ticks and the unit, and a mark at the value under the probe. A tap on the name opens the layer picker as a popover. For a class layer, the card shows the five largest classes as swatches with their share of land, and "All classes" opens the full list in the Layers panel. A tap on a class highlights its area on the globe.
- Month bar, at the bottom center: a glass capsule, about 520 points wide, with a play button for a year animation, a scrubber with 12 months and Year, and the Compare button at the right. The scrubber is one control, and the whole bar is its touch area.
- Probe: a tap on the globe places the probe, a pin. A drag moves it. The Point panel shows it. "Pin for compare" in the Point panel keeps it, and the next tap places a new probe. Up to 4 pins. A pin is a colored marker on the globe, in the color of its line in the climograph.
- Scale bar: at the bottom left.
- On the desktop, the status bar shows the value under the pointer.
- No run: the globe shows the terrain, dimmed, and a glass card at the center says "No climate yet." and "Set up the planet at the left, then run." with the "Run climate" button.
- Out of date: the old result stays, dimmed, with diagonal stripes on the ramp of the layer card.

## Dock panels

- Layers: the base layers as a list with a single choice, in groups: Climate (Temperature, Precipitation, Snow, Aridity, Climate class, Change since previous), Atmosphere (Pressure, Wind, Cloud, Humidity), Oceans (Sea surface temperature, Currents), Surface (Terrain, Ice and snow, Rivers), Life (Vegetation, Habitability), Satellite (True color). Each row has a small ramp preview. The app hides a layer that the model of the build cannot make. Overlays as switches below a divider: Contours, Wind, Currents, Rivers, Coastline, Graticule. A long press on a base layer opens its options: the ramp, the range, the contour interval.
- Point: the place of the probe (latitude, longitude, height, the land or sea), the climate class with its name ("Cfb · Temperate oceanic"), and a climograph: monthly temperature as a line and monthly precipitation as bars, with the current month marked. Pins show as more lines. Below: "Why this climate", a short list of the drivers that the app can compute: latitude band, height above sea level, distance to the sea, the prevailing wind from the sea or the land, sea ice nearby. A swipe on a pin row deletes it. "Pin for compare".
- Run: see "Run panel".

## Worlds start screen

- A grid of world cards. Each card has a globe picture of the climate class layer, or of the temperature, or of the terrain with no run. It shows the name, the date, and the status: "Stable · 32 years", "No run", "Settings changed", "Run paused · year 14".
- "New world…" opens the new world form: three sources as large tiles: "Heightmap image…", "Vale project…", and "Sample world". After a file: the heights of black and of white, with a preview of the globe and the histogram slider of the sea level. An 8-bit image shows the warning "8-bit image: the heights may show steps." A file with no heights, or a Vale project with no height layer, shows an error in the form. A Vale project with more than one height layer shows a list to pick one. Then the preset tiles. "Create" opens the world with the Terrain card open.

## Export form

From the world menu, "Export…". A form, as in Vale, with:

- A status line at the top: "Stable result · Medium · 32 years". If the result is out of date or not stable, the line is in the warn color with "Run again first".
- What: the layers as chips with a check (Climate class, Temperature, Precipitation, Rivers, Coastline, …). A layer that the run did not make is off.
- Format: segmented: Vale project, GeoJSON, GeoPackage, GeoTIFF, PNG. A second row: Poster, Animation. Each format shows only its options.
- Months: Year, one month, or all 12.
- Vector options: minimum area, smoothing, tolerance, and contour interval.
- A preview of the first chosen layer at the right, in a flat projection.
- "Export…" opens the file picker.

## Layouts

- iPad, 1194 by 834 points: the layout above. The canvas between the rail and the dock is 798 points wide with the dock open. With a section card open, the layer card moves to the right of the card.
- iPhone in portrait, 393 by 852 points with the safe area 59, 0, 34, 0: the sheet layout. The top row holds the Worlds button, a compact run button with the ring and the year, undo, and the Panels button. The sheet holds the tabs Planet, Layers, Point, and Run. The Planet tab lists the sections as rows, and a row pushes its section page. The layer card is a slim card under the top row with the name and the ramp. The month bar sits on top of the sheet. The Compare button is in the month bar.
- Desktop, 1440 by 900: a title bar with the window buttons, the world name, and the run capsule at the center; Globe and Flat, undo, redo, and the dock button at the right. The section rail and its card at the left. The dock is a column at the right. The status bar holds the value under the pointer, the place, and the scale. The month bar is at the bottom center of the canvas.

## Style

- The colors of `ui/pad/theme.rs`: canvas #0F1113, ground #40464F, text #E7E9EC, mute #D8DCE2, warn #FAD898, accent #45C4A8. Cards are glass: a dark translucent fill with a blur, corner radius 28. Rows have a highlight with radius 20, inset 8. Tiles have radius 16.
- Font: Ubuntu Light for text, Ubuntu Medium for headings, as in the app.
- Touch targets are 44 points at least.
- The data colors are the only strong colors on the screen. The chrome is neutral, and the accent marks only a choice, the run, and the primary action.
- Ramps: temperature is diverging, from blue to red, with white near 0 °C. Precipitation is sequential, from tan to deep blue. Köppen uses the standard colors of the classes.
