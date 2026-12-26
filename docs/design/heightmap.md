# Heightmap and raster layers

## Heightmap

A heightmap is a raster layer of values with meters as its unit. Other raster layers, for example precipitation, have the same store, brush, and preview. A new world has no raster layer, and it opens with the Layers panel open. In a world with no layer, the Layers panel shows only the button "Add height layer…", which opens the new raster layer form with the Height preset. A layer of classes, such as a number for each biome, is not in version 1.

Each raster layer with the unit `m` is a height layer. The world does not mark one as its height. Sea level, the rivers, and the brush modes that move ground work on a height layer only. An operation that needs a height takes a layer as its input.

A raster layer is a layer in the one draw order, with the opacity and the blend mode of the section "Draw order" of `layers.md`. A map frame draws each raster layer that its map shows, in the projection of the frame. An opaque raster layer hides the layers below it, and an image layer never does.

### Storage

A raster layer is a 16-bit greyscale cube map with equal-angle spacing, so a pixel covers close to the same ground everywhere and a round brush stays round. Each face splits into tiles of 256 pixels. The project stores only the tiles that you painted, and an unpainted tile takes no memory.

The Raster record stores the face size, the pixels along the edge of a face. The choices are 1,024, 2,048, 4,096, and 8,192. The default is 8,192 for a height layer, so a regional map uses the same layer as the world map, and 2,048 for others. The form offers only the sizes that the device holds. A change of the face size later resamples the painted tiles in one undo step.

Only the active layer in the globe workspace holds all its tiles at full size. Other layers show a smaller copy, and load full tiles only for the visible part of the world. If the device cannot hold a layer, the app does not show it and names it, and the file keeps its data.

A world opens in the editor before its raster layers have their tiles. A thread reads the tiles from the file, and each layer fills in on the globe while the thread reads it. The faces in the middle of the last view come first. A card at the bottom of the canvas shows "Loading layers…" with the part that is loaded. Until a layer is loaded, the brush, the elevation range, Polygonize, and the values of the layer wait. Its rivers start when its last tile is in. Undo and redo wait for each layer. A save writes no tile of a layer that loads.

### Rock

A height layer can have rock layers under all its land, from the ground down to 0 m, and Erode cuts soft rock faster than hard rock. The sea has no rock. With the rock layers off, all the ground erodes at one rate.

A height layer has one rock list, from the top down. Each layer of the list has a thickness in meters and a hardness from 0 (soft) to 1 (hard). The app makes the list from a random seed, with hard and soft layers in turn. The list is deeper than the highest land, and its last layer has no bottom. A noise with a seed and a strength changes the thickness of the layers slowly over the globe. The Raster record holds the layers, the seed, and the strength, so a new way to make a list does not change a saved world. The formula of the noise is a part of the file format.

The ground is divided into square rock cells. Each cell holds 4 bytes:

- The number of its list. 0 is an untouched cell, which has all the layers of the current list.
- How much of the list is gone from the top, in whole meters.
- The part of a crack, which makes the rock softer. No brush makes cracks.

The top of the list at a cell is the mean elevation of its ground plus the amount that is gone. The mean is rounded down, and it is 0 m for a cell below sea level. Between the centers of the cells, the top is linear. A pixel that is lower than the ground around it is thus deeper in the list, so a cell of 4 pixels still shows the layers on the side of a small valley.

At the end of a stroke, the rock changes by the brush mode:

- Erode, Weather, Smooth, Flatten, Paint, Terrace, Shape, Carve, Ridge, Deposit, Noise, and Coastline change only the surface. The layers stay at their elevations, and the amount that is gone changes with the ground. If the ground rises above the top of the list, all the layers rise with it.
- The other modes move the layers up and down with the ground, and the amount that is gone stays.

The steps are whole meters between two rounded elevations, so many small strokes remove the same rock as one large stroke. Land that goes below 0 m and comes back keeps the amount that is gone.

The setting "Rock layers" has the values Off, Coarse, Medium, and Fine. The sides of their cells are 4, 2, and 1 pixels. It is in the form of a new layer and in the panel of a layer. It shows while the feature `rock-layers` is on, and for each layer that has rock layers. A new layer starts at Off. Each change is one undo step:

- On land that is there, the layers follow a smoothed copy of the ground. The rock between the smoothed copy and the ground is gone, less 50 m, so a plain stays untouched. An import into a layer makes its rock in the same way, in the undo step of the import.
- A new detail keeps the elevations of the layers.
- Off removes the rock, after a warning.

The rock is in blocks of 64 pixels on a side, and a block with only untouched cells takes no memory. The table gives the memory of a face of 8,192 pixels with rock gone in all its cells.

| Detail | One block | The whole world |
| --- | --- | --- |
| Fine | 16 KB | 1.6 GB |
| Medium | 4 KB | 403 MB |
| Coarse | 1 KB | 101 MB |

The format has these limits:

- A height layer has at most 255 lists.
- A list has at most 255 layers, and the layers above the last one have a total thickness of at most 60,000 m.
- The amount that is gone is at most 65,535 m.
- A cell has one stack of layers. It cannot hold a fault that puts the same layers on top of each other, or a fold that leans over itself.

If the heights and the rock of a layer do not fit in the memory of the device, the brush does not paint the layer, and the file keeps its data. A smaller copy of a layer has no rock.

### New raster layer

The form has the presets "Height", "Precipitation", "Temperature", "Pressure", and "Custom", and it opens on "Height". A preset fills the name, the unit, the value range, and the face size. Only a height layer changes what the app does. A height layer has the unit `m`: the preset "Height", or another preset with the unit `m`. A new layer that is not a height layer starts at the lowest value of its range. If the form rejects a value, an error is below the field. After you add the layer, the app selects it, and the brush is the tool.

The source is "Empty" or "Image file", a PNG or TIFF. For an image, you set the layer values of its darkest and brightest levels, and the levels between map linearly.

### Panel

The panel of a raster layer has the name, the unit or the row "Elevation range", the ground size of a pixel, and the opacity. Its Style section has the display, the blend mode, the bar of the color stops, and the switch "Band lines". Its Effects section has the rows Smoothing, Hillshade, and Rivers, and each opens a page. Only a height layer has Hillshade and Rivers. Its File section has import and export.

The panel of an image layer has the name, the size in pixels, the opacity, and the blend mode.

The readout shows the value of the active raster layer, or else of the top visible raster layer with its name.

### Rivers and lakes

The globe and the flat view draw the rivers and the lakes of each visible height layer as a preview, not as features. A map frame draws no lakes. The Rivers switch of a layer shows them. It is off in a new layer, and the project keeps the switch.

`vale-terrain` fills the pits of a coarse copy of the heightmap and routes the flow downhill. A cell with enough land upstream is a river, and a filled pit is a lake. In a range with no sea, the rivers end at level 0. A range with no land has no rivers. A worker thread computes them again after each stroke and each undo. The Deposit mode reads the same fill levels. A close view of the active layer shows more small rivers.

The Rivers page has three session settings, which are not in the project file: River width, River opacity, and Smallest lake.

## Elevation range

Each height layer maps its 16-bit levels onto its own range, from its lowest elevation at level 0 to its highest at level 65,535. The default is -6,000 m to 6,000 m. Each end is at most 30,000 m from 0 m, and the highest elevation is at least 1 m above the lowest. Each end is 0 m or at least 1 m from 0 m. Land is ground above 0 m, and sea is ground at 0 m or below. The level nearest 0 m is sea, and the coast is halfway between it and the next level. A range from 0 m, for example 0 m to 3,000 m, has a flat sea at level 0. A range above 0 m, for example 200 m to 3,000 m, has no sea, and a range that ends at 0 m, for example -6,000 m to 0 m, has no land. The Raster record holds the range as its value range, and each terrain function uses it.

The preset "Height" has the fields Lowest and Highest. A new height layer starts at -2,500 m, or at the nearest end of its range if -2,500 m is outside it.

The row "Elevation range" opens a page with Lowest, Highest, and two modes:

- Keep elevations, the default. Each pixel keeps its elevation, or gets the nearest end of the new range. The stops outside the new range go.
- Stretch terrain. The depths and the heights scale to the new ends, and the coast stays at 0 m. In both modes, a place on a range with sea and land stays on its side of the coast. If one of the two ranges has no sea or no land, the levels keep their place between the ends. The stops move with the terrain, so each place keeps its color. The amount of rock that is gone scales with the land. With "Keep elevations", it stays.

"Apply range" applies the change in one undo step, with the tiles and the stops. If the tiles or the rock tiles that change are larger than the undo limit, the change has no undo step, and the page warns first. After a change, the rivers start again, and a running erosion or basin job stops.

## Stepped preview

A shader shows a raster layer as stepped tints, live while you paint. Polygonize reads the same stops, so its polygons match the preview. A map uses the stepped raster and its lines as the topography.

### Color stops and bands

A color stop is a value. A band goes from one stop to the next, owns the stop at its lower edge, and has a color and an optional name. A layer has at most 32 bands. On a height layer, sea level is a fixed stop at 0 m, and the band below it owns it. The flat sea of a range from 0 m is in no band. It has a fixed shallow sea color and no line, and Polygonize makes no feature for it. The stops and the display belong to the layer. The displays are:

- Bands fills each band with its color.
- Gradient blends between the middles of the bands. Sea level is a hard edge.
- Grey is the plain greyscale.

A new stop splits a band, and both parts keep its color and name. A removed stop joins two bands, and the result keeps the color and the name of the lower band.

### Band lines

Each stop other than the ends of the range can have a line, with a weight in points and a color. The color is "Custom", or "From fill" with an amount of Darken on the band above. Lines draw in the Bands display only, with the same weight at each zoom. On a height layer, the line at sea level is the coast, and the other lines are contours, with no vector step. The switch "Band lines" hides all lines of a layer.

### Color stops page

The bar of the Style section opens this page. It has a histogram of the area at each value, a row for each band from the top down, and the rows "Reset colors", "Color ramps", and "Save as ramp…". The sea stop shows "Sea level" and does not move.

A tap on a row selects the band and opens its card, and a swipe adds a band to the selection. A drag moves a stop between its neighbors. The card has the name, the value, the Fill group, and the Line group. With more than one band selected, a change applies to each, and "Remove stops" shows. With one band selected, its row can add a stop in the middle of the band.

"Reset colors" puts back the default stops and clears the names. "Save as ramp…" makes a ramp from the bands, with their names as labels.

In a map frame, the switch "In frame" and "All" limits the histogram and the list to what the frame draws. "Fit stops to frame" stretches the stops to the values in the frame. The ends and sea level do not move, and land and sea fit on their own sides.

### Color ramps

The app has one library of color ramps for all worlds and all parts of the app. A ramp has 2 to 32 colors, from low to high. A color can have a label, which becomes the name of the band that it colors. A qualitative ramp has colors for classes with no order, and its colors do not blend.

The built-in ramps are Viridis, Greens, Blues, Reds, Spectral, Earth, Hypsometric, Relief, Alpine, Desert, Volcanic, Bathymetry, Topography, Bold, Pastel, and "Köppen climate". Hypsometric, Relief, Alpine, Desert, and Volcanic are land ramps, Bathymetry is a sea ramp, and Topography has both. Bold, Pastel, and "Köppen climate" are qualitative. "Köppen climate" labels its 30 colors with the class codes. A built-in ramp does not change.

The custom ramps are a text file in the folder of the app state, with the colors, the labels, the switch "Qualitative", and the sea level of each ramp. The ramps page has "New ramp…" and "Import ramp…", which reads the color blocks of a legend image. A custom ramp has Rename, Delete, and "Edit ramp…", and each ramp has Duplicate.

The ramp editor has the name, the switches "Qualitative" and "Sea level", "Reverse colors", and a row for each color and label. The sea level of a ramp that is not qualitative is a line between two of its colors.

### Apply a ramp to bands

On a layer with a sea level, a ramp changes one part of the layer:

- A ramp with its own sea level changes all bands, with its sea colors below sea level.
- A land ramp, with no colors that are mostly blue, changes the bands above sea level.
- A sea ramp, with only colors that are mostly blue, changes the bands below sea level.
- Any other ramp changes all bands.

Thus a land ramp and a sea ramp together color one layer. The card of a ramp can change the part, and it has the choice Stops:

- Keep. "Fit" colors the existing bands by their places along the ramp. With equal counts, the button is "Apply", and each band takes one color.
- New. "Make" makes the number of bands of the stepper "Bands". The sea and the land share the bands in the ratio of their colors. The choice "Spacing" is Even, or Area, which gives each band about the same area of the histogram. Area has the slider "Balance" toward Even, and "Round to" a series of round values or a multiple of "Interval".

A qualitative ramp repeats its colors in order and does not split at sea level. In a map frame, "Bands in frame" limits "Fit" and "Make" to the values in the frame.

### Smoothing

The display can smooth each raster layer by the scale, so the detail follows the zoom. The smoothing is off for a new raster layer, so the layer shows its full detail. The minimum feature size is 0 to 8 points, with a default of 2, and 0 shows the full detail. The fills, the lines, the hillshade, and the snap target of a stop come from the same smoothed field, so they agree. The GPU reads a pyramid of the field, so the detail changes with no jump while you zoom.

A height layer has two sizes, "Land" and "Sea floor", and a blend depth, with a default of 200 m. The coast comes from the land field, so the sea floor size does not move the coast. Below sea level, the field blends to the sea floor field at the blend depth, and each place stays on its side of sea level.

The smoothing does not change the stored values, and the readout and the brush use the full detail. A switch turns it off on the globe and in the flat view, but a map frame and an export always smooth. The project keeps the switch, the sizes, and the blend depth. A raster style of version 2 has no smoothing, and it reads with the smoothing on and the default sizes.

### Hillshade

A height layer can show a hillshade, which shades the slopes with a light from one direction relative to the local north. It blends with the colors in the soft-light mode, under the rivers and the band lines. At a far zoom, the slopes get steeper, so the relief shows. The Hillshade page has a switch, Opacity, the switch Highlights, the direction of the light on a compass dial, Light height, Relief, and the shade color. Without highlights, only the slopes away from the light change. The project keeps each setting.
