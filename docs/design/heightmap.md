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

The ground is divided into square rock cells, and each cell has its own stack of layers. A layer has a type of rock and a thickness in whole meters. The ground of a cell is the mean elevation of its pixels, rounded down, and it is 0 m for a cell below sea level. The thicknesses of a stack add up to the ground of its cell.

A type is a number, and the Raster record holds the hardness of each number, from 0 (soft) to 1 (hard). A number keeps its hardness, and a new hardness gets a new number. Thus a new way to make layers does not change a saved world. Type 0 is plain rock. It is not in the record, and it erodes at the rate of ground with no rock layers. A cell with only plain rock has an empty stack.

New layers come from painting. At the end of a stroke, the rock changes by the group of the brush mode:

- The modes of the Land group and the Sea floor group, except Coastline, Folds, and Tilt, bring new layers. If the ground rises, the rock goes up by a smooth lift, and the new layers come in at the bottom. Then the rock above the ground goes away. If the ground falls, rock goes from the top.
- Raise, Lower, Push, and Warp move the rock up and down. If the ground rises, plain rock comes in at the bottom. If it falls, rock goes from the bottom. Push and Warp do not move the rock to the side.
- The other modes change only the surface. If the ground falls, rock goes from the top, and the layers below stay at their elevations. If it rises, plain rock comes in on top.

- Folds bends the layers that are there, and they go up with the folds and with the uplift of the belt. Below them, its own layers come in at the bottom. In plain rock, it lays its own layers on the mean of the ground and bends them. If a cell has older layers, the stroke puts its own layers only in the parts of plain rock that are 160 m thick or more. They have the same elevations as in a cell of plain rock, so they continue around the older layers. They are weaker near the edge of the belt. Cracks cross the belt, and hard rock is weaker there, so rivers cut gaps through the ridges. The erosion of the stroke then takes rock from the top.
- Tilt sets the rock of its area. The older layers tilt from their old elevations and go up with the ground. The layers of the stroke fill the plain rock above, between, and below them. The erosion of the stroke then takes rock from the top.

Except for Folds and Tilt, the new layers of a stroke have hard and soft types in turn. They come from a random seed, and each stroke has a new one. A noise changes their thickness slowly over the globe. A held stroke is one stroke.

Three rules keep the layers smooth and clear after many strokes:

- The lift is a smooth form of the rise of the ground, and it is never below that rise. It starts from the largest rise in 20 km and spreads over 20 km more, so it can change the rock a short distance outside the stroke. Thus the ridges and the valleys of a stroke cut into the older layers and do not bend them.
- The first new layer is hard if most of the rock above it is soft, and soft if most of that rock is hard. If all the rock above is plain, the seed decides.
- After a stroke, a layer below 80 m of thickness merges with the layers next to it, in each cell that the stroke changes. Thus a small rise makes the layer at the bottom or at the top thicker, and it adds no layer. A stroke of Tilt keeps thin layers, because a tilted layer ends in a wedge at the ground.

The steps are whole meters between two rounded elevations, so many small strokes that lower the ground remove the same rock as one large stroke. Land that goes below 0 m loses its rock. If it comes back, it gets rock by the group of the brush mode.

The setting "Rock layers" has the values Off, Coarse, Medium, and Fine. The sides of their cells are 4, 2, and 1 pixels. It is in the form of a new layer and in the panel of a layer. It shows while the feature `rock-layers` is on, and for each layer that has rock layers. A new layer starts at Off. Each change is one undo step:

- Land that is there when the rock layers go on has plain rock. An import into a layer gives all its land plain rock, in the undo step of the import.
- For a new detail, each new cell takes the stack of the old cell at its center. If that cell has plain rock, it takes the first stack with layers inside it. The stack then changes at the top to fit the ground, and the layers below keep their elevations.
- Off removes the rock, after a warning.

The rock is in the same tiles as the heights. In memory, each tile is a compressed blob, and it is the same blob as in the project file. A stroke, Erode, and a change of the detail decompress only the tiles that they use. A tile with only plain rock has no blob. The table gives the memory of a face of 8,192 pixels, for painted land with a mean elevation of 480 m. Land that is three times as high needs about 60 percent more.

| Detail | Land on 30 percent of the world | Land everywhere |
| --- | --- | --- |
| Fine | 560 MB | 1.8 GB |
| Medium | 160 MB | 530 MB |
| Coarse | 50 MB | 150 MB |

The format has these limits:

- A height layer has at most 255 types of rock, and plain rock.
- The app writes at most 12 layers for each cell. If a stack gets more, the thinnest layer joins the layer next to it. The format can hold 255.
- A layer is at most 65,535 m thick.
- A cell has one stack from the top down. A stack can hold the same layers two times, as at a thrust fault, but it does not hold the shape of a fold that leans over itself.

If the heights and the rock of a layer do not fit in the memory of the device, the brush does not paint the layer, and the file keeps its data. A smaller copy of a layer has no rock.

### Rock overlay

The rock overlay colors the ground by the rock at the surface: the top layer of each rock cell. It shows the layer that the brush paints, on the globe and in the flat view, above the raster layers and the image layers. A map frame, an export, and the picture of a project do not show it.

The color of a type of rock comes from its hardness. Soft rock is light and warm, from yellow to orange. Hard rock is dark and cold, from cyan to blue and purple. The sea has no color. While the overlay shows, a row below its switch has the colors, from "Soft" to "Hard".

The switch "Rock overlay" is in the View popover, if the active layer has rock layers. It is off at the start of the app. While the overlay shows, the row "Overlay settings" opens a card beside the popover. The card has two settings:

- "Opacity" is from 10 % to 100 %, and starts at 72 %. At 100 %, the ground does not show through the rock.
- "Plain rock" gives plain rock a gray color. It is off at the start, so the ground shows there. The row of the colors then has "Plain".

The app keeps the two settings for all projects. An undo does not change them.

The overlay follows each change of the rock: the end of a stroke, an undo, and a redo. A held stroke changes the rock when the user applies it. While a stroke of Tilt is held, the overlay shows its rock.

The overlay draws from tiles, in the same atlas as the vector layers. Worker threads make the tiles from the compressed rock, and a change makes only the tiles over the changed rock again. A coarse tile has the mean color of its cells, and a tile finer than the cells has smooth edges between the layers. The atlas takes 96 MB on the GPU, and the page table of the overlay takes 2 MB. When the overlay is off, the app frees the page table, and it frees the atlas if no vector layer draws from tiles.

### Cross section

The Cross section tool shows the rock below the surface. Its cell is in the context strip, or in the rail of the desktop layout, while the rock overlay shows. If the overlay goes off, the tool is Pan. When the overlay comes back, the line shows again.

With no line, a drag draws the line, and two taps do the same. A drag on an end moves the end, and a drag on the line turns the whole line on the sphere, so its length stays. A drag beside the line moves the view, and two fingers always move the view. "Clear line", the Close button of the card, and Esc remove the line. The line is temporary: the project does not store it, and it has no undo step. It follows a great circle.

The card at the top of the canvas shows the ground and the layers below the line, from A to B. The layers have the colors of the overlay, and plain rock is gray. The heights are at the left. The title row has the length of the line and the legend: the colors from "Soft" to "Hard", and "Plain". In the iPad layout, the card is between the two cards of the top row. If the space there is too narrow, the card is below the top row and the scale bar. The line and the card stay while another tool is active, so the card follows each stroke, undo, and redo.

The picture has one column for each rock cell on the line, and not more than one for each pixel of the card. The section decompresses only the rock tiles below the line, and it keeps them until they change or the line leaves them. With no line, or with the overlay off, it keeps no tile and does no work.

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

The Rivers page has four session settings, which are not in the project file: River style, River width, River opacity, and Smallest lake.

River style is Lines or Flow. Lines draws each river as a line of its drainage tree. Flow draws the rivers that particles of water make, as the particles of Erode do. The lakes are the same in both styles. Printed maps and labels do not use the flow.

- Flow shows on the active layer, in a view that is near enough for the window of the small rivers. The other layers, the wide views, and the ground outside the window show the lines.
- The particles start at places that are fixed to the ground, and the window moves in whole cells. Thus the rivers keep their place when the view moves, and equal ground gives equal water. A river that comes in through the side of the window has the discharge of the whole map there.
- Each river is one thread, also on a wide flat valley floor, where the particles spread. The thread follows the crest of their discharge: a drainage tree runs on ground that is deeper where more water flows. A side stream of less than 8 cells does not show.
- The discharge of a river sets its color. A small stream is faint, and a large river has the full color of the lines. The width grows a little with the discharge. It is in pixels, so a near view does not make a river wide.
- River width is a setting of Lines only, so the page does not show it with Flow.
- The worker calculates the water after the lines, and a new view or a new stroke replaces an old request. The particles run on the GPU, with buffers of their own, so a brush does not wait for them. If the GPU cannot run them, the CPU gives the same water.
- A change of the picture fades in 0.2 seconds, also between the lines and the flow.

## Elevation range

Each height layer maps its 16-bit levels onto its own range, from its lowest elevation at level 0 to its highest at level 65,535. The default is -6,000 m to 6,000 m. Each end is at most 30,000 m from 0 m, and the highest elevation is at least 1 m above the lowest. Each end is 0 m or at least 1 m from 0 m. Land is ground above 0 m, and sea is ground at 0 m or below. The level nearest 0 m is sea, and the coast is halfway between it and the next level. A range from 0 m, for example 0 m to 3,000 m, has a flat sea at level 0. A range above 0 m, for example 200 m to 3,000 m, has no sea, and a range that ends at 0 m, for example -6,000 m to 0 m, has no land. The Raster record holds the range as its value range, and each terrain function uses it.

The preset "Height" has the fields Lowest and Highest. A new height layer starts at -2,500 m, or at the nearest end of its range if -2,500 m is outside it.

The row "Elevation range" opens a page with Lowest, Highest, and two modes:

- Keep elevations, the default. Each pixel keeps its elevation, or gets the nearest end of the new range. The stops outside the new range go.
- Stretch terrain. The depths and the heights scale to the new ends, and the coast stays at 0 m. In both modes, a place on a range with sea and land stays on its side of the coast. If one of the two ranges has no sea or no land, the levels keep their place between the ends. The stops move with the terrain, so each place keeps its color. The thicknesses of the rock layers scale with the land. With "Keep elevations", the stacks change only at the top to fit the ground.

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

### Band edges

The edge of a band is where the smooth field of the display crosses the stop. The field is a cubic spline of the texels, so on an even slope the edge is smooth. Next to flat ground at a stop, and at a cliff, a spline edge follows the outline of the texels and shows stairs.

There, the display takes the edge from the sides of the texels. A texel is above the stop or below it, and the edge is where the mean side of the 8 by 8 texels around a place is 0. A straight edge at a small angle to the grid then has no clear stairs, and flat ground at the stop does not move the edge. An island or a channel 1 to 3 texels wide has more weight, so it stays visible, and a channel stays connected.

The two edges blend by the shape of the ground around the place:

- An even slope keeps the edge of the spline.
- Rough ground with heights on both sides of the stop that differ much also keeps it, so natural contours keep their detail.
- Within 2 texels of a cube corner, where three faces meet, the edge is the edge of the spline.
- Where a texel is smaller than one point, the edge is the edge of the spline. The change is full from 2 points.

The change moves the field near the stop, not only the color. Thus the fills, the lines, the hillshade, and the snap target of a stop have the same edge, on the globe, in the flat view, in a map frame, and in an export. The Gradient display has this edge only at sea level, and the Grey display has none. The stored heights do not change.

Where some stops cross at one cliff, their edges go a small distance apart, in the order of the stops. Polygonize uses the same edges at full detail. At the smallest value of Simplify, it also keeps near outlines apart, so the polygons have no gap and no overlap. A larger value gives fewer points, and near outlines can cross.

The globe and the flat view read these edges from a cache on the GPU, so a pan does not calculate them again. The cache has tiles of 64 by 64 cells at each level of detail that the view reads. A cell is the ground between 4 texels. For each stop that crosses a cell, the cache has the position of the edge at 16 places. The lines, the hillshade, and the raster masks of the view read the same cache as the fills. A map frame, an export, and Polygonize calculate the edges from the texels.

- All layers share one cache. It takes at most 128 MB on iOS and Android and 168 MB on other systems, and a small view takes less. New tiles replace the tiles that no view read for the longest time. When no layer shows band edges, the app frees the memory.
- A frame makes up to 32 missing tiles before it draws, from the middle of the view outward. The app draws more frames until all tiles are ready.
- A tile that is not ready shows the edge of the spline.
- After a change of the stops, or a change of the heights in a large area, the view calculates the edges from the texels until its tiles are ready. It also does this if the cache cannot hold the view. Until the shader for this is compiled, the view shows the edge of the spline there.
- A brush stroke makes only the changed blocks of 8 by 8 cells again, in the same frame.
- If a block has too many crossings, each of its cells keeps the stops nearest to its mean height.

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
