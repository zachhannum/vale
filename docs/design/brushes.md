# Terrain brushes

## Brush

The brush is a circle on the sphere with a radius in kilometers and a soft edge. It paints the active raster layer. Its basic modes are Raise, Lower, Smooth, Flatten, and Paint. The tool column, the mode groups, and the strip sliders of each mode are in `ipad.md`.

- Flatten moves the ground toward the value under the start of the stroke, or toward a value that you set or pick from the globe. Its Rate sets how far one stamp moves the ground.
- Paint paints the value of its Value slider, as a paint brush paints a color. It works on each raster layer. In one stroke, the change builds up to the opacity and not past it. The next stroke starts again from the new values. A hard brush with full flow and full opacity sets the exact value.

A pen sets the flow from pressure. A mouse uses a fixed flow. The brush size follows the zoom unless you lock it. The size lock holds the radius as an angle on the sphere.

Smooth moves the ground toward a Gaussian filter of the ground around it. The standard deviation of the filter is a fifth of the brush radius. The filter reads each texel under it, so ground detail with a regular distance leaves no pattern. The filter works on a coarse grid of means and reads it with a cubic B-spline, so a large brush stays fast.

Each mode has a largest radius, its cap. The cap is a distance on a world of the size of the Earth, and it comes from the size of the real feature of the mode. On a smaller world, the cap is an angle on the sphere: the angle that the mode can paint. The brush ring and the size controls stop at the cap. Trench has no cap, because its settings set its radius.

| Mode | Cap on the Earth | Largest angle |
| --- | --- | --- |
| Raise, Lower, Smooth, Flatten, Paint, Noise, Warp, Push, Ocean ridge, Land | 1,911 km | 0.3 rad |
| Erode, Compress | 1,000 km | 0.3 rad |
| Uplift, Terrace, Shape, Island, Tilt, Abyssal hills, Weather | 500 km | 0.3 rad |
| Carve, Ridge, Deposit, Coastline, Range, Folds, Mountains, Seamounts, Margin | 300 km | 0.3 rad |
| Basin | 400 km | 0.3 rad |
| Plateau | 750 km | 0.3 rad |
| Scarp | 150 km | 0.3 rad |
| Hotspot track | 400 km | 0.12 rad |
| Island chain | 200 km | 0.1875 rad |

The settings show values in the unit of the active raster layer. On a height layer, the strength is in meters. On another layer, the strength is the same share of the value range. The modes that need heights in meters are in the Terrain cell, and they work only on a height layer.

One stroke is one undo step, and the step holds only the tiles that the stroke changed. With a project file, the step is in the undo log of the file. With no project file, the steps are in memory, up to 256 MB, and the oldest steps go first.

Some modes do most of their work after the pen goes up. A card at the bottom of the canvas then shows its state: Drawing, Eroding, or Finishing. The same card shows "Loading layers…" while a world opens. While the card shows, a new pen stroke does nothing.

The brush stamps in a wgpu shader of `vale-terrain`. At the end of a stroke, the app reads the changed texels back into the heightmap of `vale-terrain`, which stays the document. The CPU stamp is the reference, and the tests compare the GPU result with it.

Each brush mode has its own shader. The brush shaders compile in the background after the shaders of the globe. If you paint with a brush that is not ready, the stroke does nothing, and that brush compiles next. After half a second, the card "Compiling brush shaders" shows at the bottom of the canvas until the brush is ready. You can turn and zoom the globe during the compile.

### Brush modes

The modes below share these rules.

- **Seed.** The world has a seed, a number in the project file. A new world has the seed 0. A mode with a Seed stepper sets the seed of the world, and a change of the seed is an edit of the world with an undo step. Two equal strokes on equal ground with the same seed give equal results.
- **Stamp brush.** Each stamp changes the ground under the brush, by the weight of the brush and the flow.
- **Line brush.** The pen draws a line. Each texel near the line gets a place on the line: the distance along it and the distance across it. The result is a function of that place and of the ground from before the stroke, so the spacing of the stamps does not change it. A line brush has no size lock, and its radius is an angle on the sphere. The result gets lower and narrower toward each end of the line.
- **Area brush.** The brush paints a band along the smoothed stroke, as the Polygon brush does. The Size slider is the radius of the band, and pen pressure makes it smaller. The area cell has Add and Subtract. The area can have several parts and holes.
- **Held stroke.** After the pen goes up, the result is held. It shows on the GPU, and the CPU heightmap does not have it yet. The buttons "Discard" and "Apply" show at the bottom of the canvas, with the state "Updating…" or "Ready". A change of the settings lays the result again. "Apply" or the Return key puts the result into the heightmap as one undo step. "Discard", the Escape key, or an undo puts back the ground from before the stroke, with no undo step. Another mode, another tool, another layer, or an import applies the held result first. A held result does not go into the project file until it is applied.
- **Worker erosion.** The modes that erode run the stream-power erosion of Erode on a worker thread, on a window of cells. Painting does not wait for the worker, and one undo step puts back the ground from before the stroke, with its erosion.
- **Rock setting.** A mode that lays its own rock layers can have the Rock setting, which chooses a set of layers. "Rock setting" below describes it. Folds, Uplift, and Range have it.
- **Not procedural generation.** Wholesale procedural world generation is a non-goal. Each mode changes the ground only near the stroke or inside the painted area. The stroke or the paint sets the place, and the seed sets the pattern there only.

#### Rock setting

A rock set is a list of layers from the top to the bottom. Each layer has a thickness from 100 m to 5,000 m and a hardness from 0 (soft) to 1 (hard). A set has 1 to 12 layers. The bottom layer has no thickness, because it goes down as far as the rock does.

The app has five ready sets. A ready set does not change.

- Ridges has many hard and soft layers, which become long parallel ridges and valleys. It is the default.
- Hard cap is one hard layer on soft rock.
- Hard core is soft rock on a hard base.
- Hard rock is hard at all depths.
- Soft rock is soft at all depths.

The Rock row shows the name of the chosen set, and it opens a page with all the sets. "New rock set" copies the chosen set to a set of the user, with a name that is free. The page of a set of the user has its name and its layers. The sliders set the thickness and the hardness of the chosen layer. The two lists have the gestures of each list, which `ipad.md` describes, and Duplicate. Only a set of the user takes Rename, Delete, a selection, and a move, and a ready set takes only Duplicate. In the plain layout, a menu has the same controls.

Uplift and Range show the row on a layer with rock layers, and their page has two more choices above the sets:

- Automatic lays layers that the brush makes for its own shape. The seed changes their thickness and their hardness. It is the default of the two modes.
- Keep rock lays no layers.

Uplift and Range share one choice, and Folds has its own. If one of these two choices is on, "New rock set" copies Ridges. A stroke lays a set with no change to its thickness or its hardness.

The sets of the user are in the project file. A change of a set is not an undo step. It affects only later strokes, because a stroke saves its layers as rock and not as a link to the set. If the open project does not have the chosen set, the brush uses the default of its mode.

If the list of the types of rock in the layer has no room for the layers of the stroke, the stroke does not start, and a card shows the error. `heightmap.md` gives the limit.

#### Carve

Carve cuts a channel along each river under the brush. The channel width grows with the drainage area, and it does not depend on the cell size or the zoom. A large river with a low slope also gets a flat floodplain on both sides. The bed goes down along the flow, so the flow after the cut follows the channels.

- Strength sets the depth of the bed.
- Channel width is the width of a river that drains 1,000,000 km².
- Floodplain is the full width of the plain.

Channel width and Floodplain are tool settings of the app, as in `ipad.md`, and they are not in the project file. Carve does not lower land below sea level, and it does not change the sea floor.

#### Erode

Erode uses stream power. A worker repeats a step while you hold the brush, so the valleys branch up toward the ridges. A stroke works on the cells of the view, or on a window around the pen if the brush is small against the view.

- Branching sets a flow noise that bends the paths of the water. At 0 percent, the water follows the steepest slope. The noise does not change the ground.
- Deposition sets the part of the excess sediment that a cell keeps, as for Basin. At 0 percent, the default, Erode only lowers the ground.
- Wind and Rain shadow are settings of the world. See Rain below.

If the layer has rock layers, each step reads the hardness of the rock at the elevation of the ground. Soft rock erodes faster and hard rock erodes slower than ground with no rock layers. `heightmap.md` describes the rock and gives the change of the rock for each mode.

The flow continues below the coast, so a river mouth becomes an inlet and a slope of the sea floor gets canyons.

Each Erode step routes the water one time, as Routing below gives. The implicit stream-power step uses the receiver of each cell, with a slope exponent of 1. With Deposition above 0, the step has 8 smaller steps. Each one erodes and then deposits sediment over the transport capacity, as Basin does. A slope cell keeps half of its deposit and gives half to its receiver, and no deposit goes above the higher neighbor of its cell. Thus the deposit makes no knobs one cell wide. Sediment that leaves the brush is lost.

While you paint, most steps route the water only near the brush, with the rivers that come in from the last routing of the whole window. The worker routes the whole window again when the brush is 3 radii from its place at that routing, or when the window moves. A step that stands for a long time goes to the GPU in parts, at most one in each frame, so that the ground does not jump.

When the pen goes up, a fine pass cuts the small valleys: 2 steps on cells that are smaller than those of the stroke. The brush radius has at least 256 of these cells, if the texels are small enough. The strength at each place is half of the strength that the stroke gave it, up to a limit. A long stroke has several windows. A brush whose cells are already texels has no fine pass. The card at the bottom shows "Eroding" during the pass.

The setting Particles changes the method of Erode. Particles of water start at random places under the brush and in the window around it, and the rivers from outside also bring particles. A particle goes downhill, and it keeps a part of its direction. The particles share two maps: the discharge, and the mean direction of the water, which also pushes them (McDonald 2023). Thus a river swings to the outer bank of a bend, and the bend grows and moves.

A step cuts each bed with an implicit stream-power step. The particles give the discharge of the rivers that drain more than 1,000 square kilometers. The drainage tree of the ground gives the discharge of the smaller valleys, which are one cell wide. Each valley stops cutting at a lowest slope, which is smaller for a larger river. The heads of the valleys, down to 2 square kilometers, are the steepest, so the ridges stay sharp. It is also not more than the steepness of the valleys around it before the stroke, so gentle land erodes too. The steepness is the slope times the square root of the drained area. Its mean has the steepness as the weight, so the flat beds of the rivers do not count. Land that a stroke cut to the lowest slope keeps its steepness. Thus a long stroke, and many strokes over one place, leave hills with valleys and not a plain. The slopes at the sides of a valley hold its river, so a river in a deep valley bends less. Then it puts down the sediment that the water cannot carry. A lake keeps the sediment that comes in, up to its rim, and its river goes on at the outlet. The land takes the change only under the brush. If the layer has rock layers, the hardness of the rock changes the rate of the cut at each cell, but not the lowest slope of a valley.

A river gets wider where other rivers join it, because the width of its bed grows with the square root of its discharge (Leopold and Maddock 1953). At a river size of 100 percent, a river that drains 100,000 square kilometers has a bed 2.5 km wide. The flow of the particles is blurred (spread over nearby cells) at several widths, each two times the last. Each cell takes the width that agrees with the discharge that its blur gives. Thus the width comes only from the flow of the step, and it does not feed back from step to step. The sediment that a river puts down spreads over the same width.

- River size is a factor on the width of all the river beds. The rivers and the valleys get their distance from it.
- Bends sets the distance in which the water turns. At 0 percent, the water has no momentum.
- Branching sets the height of a noise that turns the water. The noise does not change the ground.

Each length of the model is in kilometers on the ground. The size of the cells comes from the world, and it is at most 1.6 km, or one texel if the texels are larger. If the window of a large brush needs more than 768 cells along one side, its cells are larger. Each step stands for 0.1 million years, and the strength sets the number of steps in a second. A slow worker makes the steps later. A step can start up to 1 second after the pen goes up, and the steps that are left then do not run. A river is at least 0.8 cells wide. Thus the large rivers keep their width and their spacing with each size of the brush, until 0.8 cells are wider than their beds. With cells of 1.6 km, the rivers that drain less than about 26,000 square kilometers all have the smallest width. A stroke with particles has no fine pass, no Deposition, and no rain shadow.

The water of a step runs on the GPU, in compute shaders: the particles, the blurs, the width of the rivers, and the two maps. The CPU does the parts that go through the cells in order: the flood that fills the pits, the drainage tree, the cut of the beds, and the sediment. Each step thus copies the ground to the GPU and the maps back.

- The CPU can also run the water, with the same bits. It does so if the device has no suitable GPU, while the shaders compile, while the app is in the background, and after a fault of the GPU. One small difference can send a particle into another valley, so an approximate result is not enough.
- Each particle adds its water and its direction to a cell as whole numbers of 64 bits, with 16 bits after the point. The shader makes each one from two numbers of 32 bits. The order of the particles thus has no effect.
- A shader compiler can fuse a product with a sum, or change the order of a sum. The shader hides each result from the compiler, so each operation rounds as on the CPU. It corrects each quotient and each square root with whole numbers. The logarithm and the power are series that the CPU and the GPU share.
- The work goes to the GPU in submits of about 0.5 ms, and the worker waits for each one before the next. A frame of the globe thus waits only a short time.

#### Routing

Erode and Basin use one routing of the water, in two modes. In Erode, each cell sends all its water to one lower neighbor. The score of a neighbor is its drop times a fixed scatter of the cell and the neighbor. The scatter makes the small gullies of a smooth slope, and it lets the streams of an even slope join. In Basin, a cell with little water is a hillslope cell, and it sends its water to all its lower neighbors (Freeman 1991), with weights from the slope and the contour lengths of Quinn et al. (1991). A cell with the water of a channel sends all its water to one neighbor. The neighbor comes from the facet of the steepest descent (Tarboton 1997), with a seeded draw between the two cells of the facet. Thus each channel cell has one receiver, and the river lines, the fill levels of Deposit, and the inflow of a window use that tree.

Pits fill first, so all the water reaches an outlet. For Basin, the outlets are the drawn rivers and the edge of the area. For Erode on a window, they are the edge of the window. On the whole globe, the water drains to the lowest level. The routing works on the cube grid across the edges and the corners of the faces.

Branching adds a noise to the levels that the routing reads. The noise does not change the ground.

#### Rain

Erode, Uplift, Range, Folds, Basin, and Hotspot track use rain. A wind brings the rain from one side. The air loses its water where the ground rises, so the lee side of a range is dry.

The world has a Wind setting, the compass direction that the wind comes from, and a Rain shadow setting from 0 to 100 percent. A new world has a wind from the west and a rain shadow of 0 percent, which gives even rain. The two settings are in the project file, and a change of them is an edit of the world with an undo step. All strokes use the one wind of the world. In the iPad layout, the wind is a compass dial.

#### Weather

Weather limits the slope angle. Where the slope between two texels is steeper than the limit, ground moves from the higher texel to the lower one. The sum of the levels stays, and no ground moves across a face edge. The Angle stepper sets the limit.

#### Uplift

Uplift raises the land and erodes it in the same stroke. Each stamp raises the ground as Raise does, and a worker erodes the new ground with Erode steps. Then a Weather stamp limits the slopes. The erosion grows with the relief, so more strokes on the same range add less and less height.

The rate of the uplift changes from place to place, from a seeded noise with features of 0.7 brush radii. The places that rise faster become massifs, and the low places between them become passes and basins. The noise follows the place and the seed of the world. The worker has at least 64 cells in the brush radius, if the texels are small enough. Erode has the same number.

The outline comes from a second noise, with features of 1.1 brush radii and smaller. The noise moves each place sideways before the brush takes its distance from the center. It follows the place and the seed of the world, so all the stamps of a stroke agree on each spur and each bay. The spurs fade out at the brush circle, and no land rises outside it. The erosion works in the full circle.

- Uplift takes the place of Strength and sets the rate of the uplift.
- Irregularity bends the outline of the brush into spurs and bays. At 0 percent, the outline is the circle. The default is 50 percent. Above 50 percent, gaps also open in the ground, and at 100 percent they cut it into separate pieces. The brush ring shows the outline at the place of the pen, before and during the stroke. A second, fainter ring shows the full circle, where the erosion works.
- Erosion sets the rate of the erosion. At 0 percent, with an Irregularity of 0 percent, the result is that of Raise. Below 50 percent, the change of the uplift rate fades out.
- Angle, Branching, Wind, and Rain shadow work as for Weather and Erode. Uplift has no Deposition, because the deposit buries the new land.
- Particles erodes the new land with the particles of Erode. It is off by default. River size and Bends work as in Erode, and the modes share their values. Wind and Rain shadow have no effect with Particles, so the panel does not show them.

With Particles, the land rises by one stamp at a time, and the particles run 3 steps after each stamp. The water thus keeps its rivers while the land grows. The erosion covers the land from the newest stamp to 1.5 brush radii behind it. When the pen goes up, 16 more steps run, and then the Weather stamps. Erosion sets the time of a step, up to 0.2 million years.

The rise with Particles is not even, because an even dome has parallel rivers. A noise with a size of 45 km makes blocks that fall behind and lose a part of their rise. The largest part is 75 percent at full erosion, and it falls with the square root of Erosion. The blocks are not larger than 0.7 brush radii. Rivers cut the rising land 2 times as fast as with Erode.

The rock shapes the peaks and the valleys of an uplift with Particles. Hard rock stays steeper than soft rock: the lowest slope of a valley grows with the time that its rock takes to wear down, to the power of 0.7. Thus hard rock stays as peaks, and valleys open in soft rock. If the layer has no rock layers, the stroke uses hidden rock. A noise with a size of 25 km gives it a hardness from 0.15 to 0.65. The hidden rock acts only during the stroke, and the project does not save it.

- The lowest slope of a valley comes from the land that rises. Its steepness, which Erode above defines, is at least the rise of the land in the stroke divided by 70 km. For a valley that drains more than 25 square kilometers, this steepness falls with the power 0.2 of the drained area, so the large valleys are deeper. A higher uplift thus keeps steeper valleys and higher peaks, and a long stroke on flat ground does not wear down to a plain.
- In one step, a valley can grow by more than one cell. In Erode, it cannot, but the rivers of land that rises must keep up with the rise. Lakes and the sea still hold the rivers at their surface.
- The size of the cells comes from the world, as in Erode, until the window of 4.8 brush radii needs more than 768 cells.

On a layer with rock layers, the brush has the Rock setting. The stroke puts its layers on the mean of the ground, and the uplift bends them:

- With Automatic, a low uplift makes a dome with rings of hard ridges and soft valleys around an older core, as in the Black Hills. From 300 m to 1500 m of Uplift, the dome becomes high mountains, as in the Alps. Their layers are in tight folds, and the hardness changes less from one layer to the next.
- A rock set gets the same bends, and its hardness does not change with the height. If the lower layers are soft, the erosion opens the middle of the dome. A low uplift of soft rock can thus end as a basin.
- With Keep rock, on plain rock, the stroke gives the ground of a layer with no rock layers, and it adds no rock.

With each choice, older layers go up with the ground, and the erosion of the stroke cuts soft rock faster than hard rock. New layers go only into plain rock of 160 m or more, as for Folds. `heightmap.md` describes how the rock changes.

A slower worker makes other sets of stamps, so two equal strokes can differ in small ways. With Particles, only the stamps set the work of the worker, so equal strokes give equal ground. The globe shows the steps while you paint. At the end of the stroke, it takes the ground of the worker.

#### Warp

Warp moves the ground sideways and adds no height. It gives a coast bays and headlands, and it bends the line of a ridge. Each texel takes the height of the ground at an offset place, and a seeded 3D value noise on the sphere gives the offset. The offset goes to zero at the brush edge, so each new height is between the lowest and the highest height under the brush, and flat ground stays flat.

- Strength sets the largest offset of one pass, in kilometers.
- Scale sets the size of the features of the noise.
- Seed.

#### Ridge

Ridge is the inverse of Carve. It raises the land by an amount that grows with the distance from the nearest river, so the crest between two valleys becomes sharp. Strength sets the full amount. Ridge does not change the sea floor.

#### Deposit

Deposit fills pits and valley floors, as sediment does. Each texel below its fill level moves toward it. The fill level of a pit is its rim, and the fill level of a river is halfway from its bed to its lower bank. The stamp lowers no ground, and no ground goes above the rim or the bank. A second stroke fills a valley further. Deposit does not change the sea floor, and it has no Strength. With no rivers, Deposit changes nothing.

#### Ocean ridge

Ocean ridge lays a mid-ocean ridge along the stroke. It is a line brush and a held stroke. The line is the axis of the ridge. The depth follows the age of the floor, from the Crest elevation at the axis to the old level at the brush radius.

Transform faults and small offsets divide the axis into segments, and the boundaries leave fracture zones on the flanks. A slow ridge has an axial valley and a fast ridge has an axial high. Abyssal hills of fault blocks form at the axis. The ridge raises the ground. Only the fracture zones, the deeps at the segment ends, and the axial valley go below the old ground.

- Crest is the elevation of the axis.
- Spreading is the full spreading rate in mm/yr. A line below the settings shows the age of the floor at the brush radius.
- Magma moves the magma supply from its normal value for the rate.
- Hills scales the height of the abyssal hills.
- Segment is the mean distance between transform faults.
- Offset is the largest offset at a transform fault.
- Scale multiplies the size of the faults. Fit to map sets a least scale, so the fault scarps are a few texels wide on any map.
- Length makes the hills shorter or longer along the axis.
- Bend adds a slow warp that bends the hills.
- Seed.

A stroke that starts near the line of a held ridge is a drawn fracture zone. Where it crosses the line, it makes a transform fault, and the stroke is its trace. The drawn fracture zones set the spreading direction of all traces. A ridge has at most 16 of them. While a ridge has drawn fracture zones, an undo removes the last one. A stroke that starts farther from the line applies the held ridge first.

The ground farther from the line than 1.5 brush radii does not change.

#### Range

Range makes a mountain belt from one stroke. It is a line brush, and the belt shows while you paint. A belt has a high core along its axis, lower foothills at its sides, and many long ridges side by side. The brush radius is the largest half-width of the belt.

Seeded noise makes the belt uneven. The width, the height, and the place of the core change along the stroke, so high massifs and low saddles follow each other. The ridges bend, join, and end at different places, and each piece of a ridge has its own width and height. Small knobs give the side valleys their first places.

While you paint, the worker of Uplift erodes the belt, so the rivers run along the belt and leave it through saddles. The erosion stays one brush radius behind the raised ground, so no river cuts along its open end.

- Height takes the place of Strength and sets the height of the highest crests.
- Spacing is the mean distance between two bands of ridges. The lowest spacing is three pixels of the layer, so each ridge is a few pixels wide. The highest spacing is 300 km.
- Uniformity goes from a varied belt to an even one. At 0 percent, the default, the noise has its full effect. At 100 percent, the ridges are straight and alike, and the width and the height do not change along the stroke.
- Erosion, Wind, and Rain shadow work as for Uplift.
- Particles works as for Uplift. It is a separate switch. The belt gets its full height in parts of a quarter of a brush radius, and the particles run 3 steps after each part. They stay 1.5 brush radii behind the raised ground. The window has 4.6 brush radii. The blocks of the uneven rise have a size of 55 km, and at full erosion a block loses at most 70 percent of its rise. Rivers thus cut through the low places of the ridges. They cut 2.5 times as fast as with Erode. For the lowest slope, the rise is divided by 75 km, and the large valleys are not made deeper. The erosion has the same strength on new rock layers and on plain rock.
- Rock works as for Uplift. Automatic makes a core of old hard rock along the belt, as in the Front Range of the Rocky Mountains. At its sides, younger layers go up toward the core, and each foothill ridge has a hard edge. A rock set gets the same bends, but the lift of its core is 60 percent of the depth of its lowest layer. Thus the upper layers show as bands along the ridges, and the lowest layer shows where the erosion is deep. If the stroke lays layers, the erosion is six times as strong and has cells of half the width, so branched valleys cut through the ridges.
- Seed.

#### Folds

Folds makes a belt of folded mountains from one stroke. It is a line brush. The folds show up to the pen while you paint, and the erosion follows about one radius behind them. With Taper, it follows by the length of an end. The brush radius sets the size of the folds, and the belt has a half-width of 1.2 radii. A small brush makes fewer folds, because a fold is at least 8 pixels wide.

The brush bends the rock layers that are there, and the ground bends with them. Where the rock is plain, the stroke first lays the layers of its rock set. It also lays them in plain rock of 160 m or more above, between, or below older layers, and it keeps the older layers. Each fold is a long arch in the ground. A separate uplift raises the whole belt. Then Erode steps wear the folds down. Hard layers erode slowly and stay as long ridges, and soft layers become valleys between them. A worker thread does the work, and the card shows "Eroding" after the pen goes up until the stroke is done.

- Rock chooses the rock set of the stroke.
- Uplift takes the place of Strength and sets the rise at the high side of the belt.
- Fold height sets the height of a full fold in the ground. If Uplift and Fold height are both 0 m, only the rock changes.
- Intensity goes from a few wide, gentle folds to many tight, steep folds.
- Length goes from short folds to long folds.
- Skew turns the folds away from the line of the stroke. The sign sets the side. At 0 percent, the folds follow the line.
- Asymmetry makes one side of the belt higher than the other. Above 0 percent, the high side is on the right of the stroke, and below 0 percent, it is on the left. At 0 percent, the high ground is in the middle. The default is 60 percent.
- The Taper row shows On or Off, and it opens a page with the switch, the length, and the graph of the taper.
- Taper makes the two ends of the belt long, narrow, and low. While it is off, the ends are round. Taper is off by default.
- Taper length sets the length of each end, from 1 to 4 brush radii. If the stroke is shorter than the two ends, each end gets half of its length.
- The taper graph has a curve for the width of the belt and a curve for its height, from the tip to the full belt. A drag moves a point, a tap on the curve adds a point, and a drag off the graph removes a point. A curve has up to 7 points that move. A button below the graph resets the curve that the graph edits. Each row of folds ends at its own place near the curves, so the outline of an end is uneven. The erosion gets weaker with the height.
- Erosion sets the strength of the erosion. At 0 percent, the folds stay whole. This setting is separate from the Erosion of Uplift.
- Wind and Rain shadow work as for Erode.
- Seed.

If the layer has rock layers, the stroke saves the bent rock. `heightmap.md` describes how it changes the rock. If the rock layers are off, the stroke makes the same ground from the rock set, and it saves no rock.

#### Push

Push moves the ground under the brush in the direction of the stroke, as the smudge tool of a paint program moves color. Each texel takes the height of the ground behind it, at the move of the pen times the weight of the brush. Push adds no height, flat ground stays flat, and the edge of the brush shows no step. Push has no Strength.

#### Noise

Noise adds fractal noise under the brush, so painted ground gets detail. The noise is the value noise of Warp, and it raises some ground and lowers other ground.

- Raise and Lower take the place of Strength. They set the largest rise and the largest drop of one pass.
- Scale sets the size of the largest features. Warp uses the same setting.
- Ridged folds each octave, which gives sharp crests and raises the ground. Invert shows while Ridged is on, and it gives sharp valleys.
- Relief makes the noise grow with the height above sea level, so plains stay calm. It shows on a height layer only.
- Grain makes the features long in the direction of the stroke, as in a fold belt. A stroke that bends bends the grain.
- Seed.

#### Basin

Basin makes a watershed from a painted area and its rivers, and it adds relief to the ground that is there and erodes it. It is an area brush, and the area cell also has River. A River stroke is a drawn river, and its first point is its source. A drawn river joins an earlier one that it comes near, or it has its outlet where it leaves the area.

A network of streams grows over the area, as in Mountains. A random flood (a growth of the wet cells from a few start cells) goes out from the drawn rivers and the outlets. The old ground guides the flood, so the streams run down it. The divides form where two floods meet. The start surface rises from the outlets up the network, with the slope of stream power, and then the erosion cuts it. Thus the mouths and the large valleys are low, and the divides are high.

A drawn river is optional. A part of the area with no drawn river has no fixed river. Its outlets are the places at the side where the largest streams of the network leave it, so it can have several rivers.

The water leaves the area only at an outlet: the ends of the drawn rivers, the coast, and the low places of the side. A worker makes the basin after each stroke with stream-power erosion and creep. Ground below sea level is outside the basin. The change fades out near the edge of the area, and the ground outside the area does not change. The basin is a held stroke, and while it is held, an undo takes back the last stroke and a redo paints it again.

Each step of the erosion carries the sediment down the rivers. Where the load of a cell is more than its transport capacity, the cell keeps a part of the excess (Musgrave, Kolb, and Mace 1989; Mei, Decaudin, and Hu 2007). A slope keeps its part in place, but not above the slope that drains to it. A stream spreads its part flat over its valley floor, up to the fill level of the Deposit mode. A river does the same, so its bed rises, but not above the river upstream. Thus the valley floors and the plains below high ground fill.

- Height takes the place of Strength and sets the rise of low ground. Near a coast, the rise is smaller, so the coast has a lowland.
- Density sets the distance between tributaries. Less rain gives fewer tributaries.
- River cut sets how deep the drawn rivers cut, toward a concave profile. With no drawn river, it has no effect.
- Uplift. With it off, the basin only cuts valleys into the old ground.
- Erosion sets the gullies of the finer levels, and it is the setting of Uplift.
- Age goes from young land with sharp crests to old land with round slopes and flat valley floors.
- Lakes adds lakes behind dams on the streams. A dam stands only in a valley, and it is not above the two sides of the valley.
- Deposition sets the part of the excess sediment that a cell keeps. At 0 percent, the basin only erodes.
- Branching works as for Erode. At 0 percent, the basin is the same as with no noise.
- Particles erodes with the particles of Erode in place of stream power. It is off by default. River size and Bends work as in Erode, and the modes share their values.
- Seed.

With Particles, the start surface wears down for the time that Age gives, from 1 to 9 million years. The particles start on the streams of the network. A trench along each drawn river holds the water on its line. The trench turns the water, and it does not change the ground. Each drawn river gets the lowest ground beside its line, and its bed falls from its source to its end. The change does not fade out at the coast, so a river falls all the way to the sea. Erosion, Deposition, Branching, Wind, and Rain shadow have no effect with Particles, so the panel does not show them.

An area with Particles has at most 768 cells along each side. The particles take a cell smaller than 1.2 km as a cell of 1.2 km, so a small area has as many valleys as a large one. Then the texels take the change of the cells with finer noise. The water runs on the GPU, as in Erode.

Basin has no Hardness, Flow, or Channel width setting. Equal ground, an equal area, and equal settings give the same basin.

#### Terrace

Terrace pulls the ground toward flat step levels, as in mesa country or on a stepped coast. Sea level is a step level, and so is each multiple of the Step setting above and below it. After many stamps, the ground between two step levels is flat, with a steep side between them. A texel does not cross sea level. Step takes the place of Strength.

#### Shape

Shape sets the age of the land. Old land has convex slopes and round crests, and young land has concave slopes and sharp crests. Each stamp moves a texel toward a curve between the lowest and the highest level near it. The Shape setting goes from Old through Straight to Young, and it takes the place of Strength. The crests and the valley floors keep their heights, the rivers keep their paths, and a texel does not cross sea level. A second stroke adds to the change.

#### Seamounts

Seamounts grows volcanoes on the sea floor. The volcanoes are the points of a seeded field on the sphere, with many small cones and few large volcanoes. Small seamounts are cones, and large ones are shields. A large volcano bends the plate into a moat.

A stroke grows each volcano with its center under the brush toward its full height, in real time while the pen is down. The growth follows the time that the brush is over a volcano, and the Flow. At full Flow, a volcano at the brush center gets 95% of its height in 1 second. No work is left when the pen lifts. A step of the stroke takes all the pen places since the last step, and the places share the time of the step. A second stroke over the same place grows the same volcanoes and adds no new ones. The change reaches 1 brush radius past the brush at most.

The stroke keeps the sum of the moats on a grid. A cell of the grid is 1 texel at a small radius. At a large radius, a cell is at most an eighth of the brush radius and a quarter of the flexural length (the scale of the bend). A Catmull-Rom curve (a smooth curve through the nodes) gives the moat between the nodes. A worker thread makes the plans of the steps, and each plan lists the volcanoes that reach each bin of 16 by 16 texels.

- Density is the number of seamounts for each 10,000 km².
- Height takes the place of Strength. It is the full size of the volcanoes: the characteristic height of their size distribution.
- Age is the age of the floor in millions of years.
- Seed.

The sea modes get the fabric of the floor, the direction of its hills, from the heightmap. They keep no other data. The user sets the age of the floor with an Age setting, because the depth of a fictional floor does not tell its age.

#### Abyssal hills

Abyssal hills paints the hills of an Ocean ridge flank on any sea floor, with no ridge. It is a line brush, and the faults run along the stroke and bend with it. The hills go above and below their local mean, so the floor keeps its depth. A second stroke over the same place adds a second field of hills.

While the pen is down, the hills follow it in steps. A step starts when the GPU finished the step before it, and it takes all the points of the line since then. Thus a slow GPU makes fewer steps, and the plans do not queue. The count of the steps does not change the result.

- Rate is the full spreading rate. It sets the height, the width, the spacing, and the length of the hills.
- Hills scales their height.
- Scale, Length, Bend, and Fit to map work as for Ocean ridge, with settings of their own.
- Seed.

#### Margin

Margin makes a passive margin: the edge of a continent, with a shallow shelf, a steeper slope, and a gentle rise to the deep floor. You paint a rough shelf first, for example with Paint or Flatten, and Margin gives it a real cross-section. The profile is a function of the distance from the shelf edge, the line where the painted ground crosses the edge depth, so a bay or a spur of the painted shelf stays where you painted it. After the last stamp, a worker cuts submarine canyons into the slope.

- Shelf depth is the depth of the shelf break.
- Erosion sets the rate of the canyons. At 0, the stroke has no canyons.
- Branching bends the flow of the canyons.
- Seed.

The land does not change, and the sea does not rise above -0.5 m. A second stroke reads the shelf edge from the first stroke, so more strokes do not move the edge.

#### Hotspot track

Hotspot track lays a chain of volcanoes along the stroke, as a plate leaves over a mantle plume. The stroke is the path of the plate, and the end of the stroke is the active hotspot. It is a line brush, and the chain shows after the pen goes up. They get older along the chain, sink, erode, and drown. A drowned island becomes a bank and later a guyot.

The volcanoes stand on one ridge, on a swell at the young end, and their weight bends the plate into a moat. The worker erodes the parts above the sea, more on the side that faces the wind.

- Plate speed sets the age along the line. A line below it shows the age for each 1,000 km.
- Age progression. With it off, the Age setting gives one age to the whole chain.
- Spacing multiplies the distances between volcanoes and the gaps between groups.
- Height takes the place of Strength. It is the summit of the tallest volcano at the hotspot, in meters above sea level.
- Reefs grows reefs on the sinking volcanoes, so they become atolls.
- Erosion and Branching work as for Erode.
- Seed.

The brush radius is the half-width of the chain. The ground farther from the line than 3.75 brush radii does not change. A change of the settings applies to the next stroke. The place of the hotspot goes into the seed, so each chain differs.

#### Plateau

Plateau raises the body of an oceanic plateau: a wide area of thick crust that stands 2 to 3 km above the floor around it. It makes the body only. Scarps and troughs come from their own modes.

The plateau grows in real time. While the pen is down, a worker makes one step at a time, and each step takes all the pen places since the last step. The plateau fills in and spreads with the time under the brush and with Flow, also while the pen holds still. At half Flow, the first ground rises after 0.08 seconds. The growth does not depend on the speed of the worker. After the pen goes up, one last step runs.

More strokes make the plateau larger. Seeded faults make the outline uneven. A texel takes the profile only where the profile is higher than the ground, so no texel goes down, a stroke that comes again raises nothing, and a stroke next to a plateau joins it with no seam. The top stays below sea level, and ground above sea level does not change.

- Height takes the place of Strength. It is the height of the top above the floor when the plateau forms.
- Age is the age of the plateau. The top sinks with age.
- Seed.

#### Trench

Trench makes an ocean trench, where one plate bends down under another. It is a line brush and a held stroke. While you draw and while the trench is held, the line has triangles on the side of the overriding plate. "Flip side" moves the overriding plate to the other side.

The incoming plate bends as an elastic plate, with an outer rise and normal faults. Its seamounts go down with it and dent the inner wall. An accretionary margin has a prism of thrust ridges, and an eroding margin has a steeper wall with slide scars.

- Depth is the depth of the axis below the floor. Pen pressure scales it along the line.
- Margin is Accretionary or Eroding.
- Age is the age of the incoming plate. It sets the width of the bend.
- Bend sets how much the axis bends.
- Arc adds a volcanic arc of stratovolcanoes behind the trench, on one raised high of the overriding plate. Dip sets the angle of the sinking plate, which sets the distance to the arc. The volcanoes above the sea erode at the Erosion setting.
- Back-arc adds a spreading basin behind the arc. It needs Arc. Gap is the distance from the arc to the basin.
- Far side is Remnant arc or Continent. It shows while Arc and Back-arc are on. The ridge of a remnant arc stays below the sea. On a shallow floor, a few of its volcanoes can be islands.
- Seed.

The land does not change, and the sea does not rise above -0.5 m. The axis does not go below the lowest elevation of the layer, so a deep trench needs a range that reaches deep enough. The ground farther from the line than 1.5 brush radii does not change.

Trench has no Size setting. The brush radius is 510 km, or 0.08 rad on a world smaller than the Earth. With Arc, it grows to the far end of the arc, or of the basin and its far side, up to 0.3 rad. Dip, Gap, and Far side set that distance. The trench gets its full depth 150 km from each end of the line, or 1.2 brush radii if that is nearer.

#### Scarp

Scarp drops the ground along a fault under the stroke. It is a line brush. The trace follows the stroke, and the ground on the right side of the stroke goes down. The ground goes down to the high ground less the drop, or to the low ground if that is lower. A second pass in the same stroke does not drop the ground again.

- Drop takes the place of Strength. It is the least height of the scarp.
- Width is the width of the scarp across the fault.
- Steps splits the width into parallel faults with benches between them.
- Slide scars adds amphitheaters on the face, with debris aprons below them.
- Seed.

The change reaches 2 brush radii from the line at most.

#### Island chain

Island chain lays a chain of islands along the stroke. The islands are the high parts of a drowned mountain ridge, not volcanoes. It is a line brush. While the pen draws, only the line shows, and a worker makes the parts of the chain that the pen left behind. When the pen goes up, a second worker makes the other parts and shows the chain, and the erosion of the last islands follows. Until the chain goes into the heightmap, the progress capsule has a Cancel button. Cancel, or a tap with two fingers, puts back the ground with no undo step. The mode has no shader.

The chain is made of seeded blocks along the line, each the body of one island or shoal, with sea gaps between them. The islands have massifs and lowland, on a ridge under the sea. Rivers erode the land and end at the open sea, and then waves wear the coast by the hardness of its rock. The erosion runs on a grid of cells with at most 128 cells across the ridge and 576 cells along a side of the grid. The fine grid has the smallest cells that give at most 2048 cells along a side. If the cells of the erosion are larger, a fine pass follows on the fine grid: 2 erode steps cut the small valleys, with the rate of the full erosion.

The blocks come from the seed and the start of the line, in stretches of 4 to 8 half-widths of the pedestal under the chain. In each stretch, the largest blocks are land and the largest one is a summit. The end of the line only cuts the chain off, so the blocks that the pen left behind stay. A line that ends before its first summit makes one of its largest block. Where the flow is lower than before, the islands are smaller.

The result depends only on the line, the settings, and the ground, and not on the time of the work. Each part of the work has a key that holds all its inputs. After the pen goes up, a part with an equal key stays, and the worker makes the others again. A part is a tile of 64 texels, or the erosion of a group of islands with no wide strait between them.

- Land is the part of the length of the blocks that rises above the sea. At high values the islands overlap into long islands.
- Height is the height of the highest peak above sea level. The first summit has this height, and the summits after it have at least 70 percent of it.
- Erosion sets the rate of the rivers.
- Seed.

The brush radius is the half-width of the widest islands. The erosion changes only the ground that the chain raised. The ground farther from the line than 2.4 brush radii does not change, and the brush shows a second, fainter ring at that distance.

#### Land

Land draws the outline of a continent. Add makes the sea under the brush into land, and Subtract makes the land under it into sea. With a Roughness of 0, the new shore is the edge of the paint. The coast changes while the pen paints, with only the brush circle over it, and each stroke is one undo step. A pen that holds still changes nothing more. The pressure of the pen sets the width of the paint.

The brush first finds the side of each texel, land or sea, from the paint and the noise. Then a worker measures the distances to the new shore on a grid of cells around the pen. The height of the plain, the shelf, and the slopes follows these distances. The GPU applies the result of each step to the ground from before the stroke, so the speed of the pen has no effect on the result. A step changes only the blocks of cells whose distances changed, or that the edge of the paint crossed. The cost of a step thus follows the length of the new shore, and not the size of the brush. If the pen is fast, one step takes a long piece of the stroke.

Add does not change land, except in a blend next to the new land. Subtract also takes away the shallow sea under the brush, so land that the user removes leaves no bank:

- New land is a low plain. It rises slowly from the shore and has wide, low swells. Next to it, the low strip at the old shore rises to the plain, so no line shows where the two meet.
- New sea is a shallow shelf, and its floor goes down away from the shore.
- Next to new land, the old sea floor rises to a shelf, and a steep slope goes down from the edge of the shelf to the old floor. The width of the shelf follows the radius of the brush, up to a limit, and it changes along the coast.
- Next to new sea, high land comes down to the shore.
- Under a Subtract stroke, the sea near the land that is left stays a shelf. The shallow water at the old shore goes down to the same shelf, also a short distance outside the paint. Farther out, a slope goes down to the deep floor. The depth of the deep floor comes from the deep sea around the paint, or it is about 4,000 m if there is none. A gulf that one stroke cuts stays shallow if it is less than about 200 km wide. Subtract never raises the sea floor.

The noise of Roughness moves the shore, so it gets bays, capes, and inlets. Their size follows the radius of the brush. Some stretches of the coast are rougher than others. A rough coast can have small islands and lagoons.

- Roughness sets how far the noise moves the shore, from 0 to 100 percent. Its default is 0.
- Shelf noise makes the edge and the floor of the shelf uneven, from 0 to 100 percent. Its default is 40 percent. It does not move the shore. The size of its features follows the width of the shelf.
- Seed.

The rock layers keep their elevations. Plain rock comes in on top of them under new land, and rock goes from the top under new sea.

The mode needs a height layer. It has no Hardness, no Flow, and no Strength.

#### Mountains

Mountains builds a range in a painted area from a network of rivers, while you paint. It is an area brush and a held stroke. A worker builds the mountains from the newest area, on a copy of the ground from before the first stroke, and it lays only the parts where the network changed. While the area is held, an undo takes back the last stroke and a redo paints it again. The held result shows "Peak" and the highest elevation that the strokes changed.

The network is a tree of rivers on a lattice fixed to the first place that you paint. The beds rise upstream with the slope of stream power in balance with uplift, and the ridges form where the slopes of two valleys meet. A net of faults gives the massifs their shapes. A fault is a line of crushed rock. The faults come in three sizes. Each one grows from its middle with bends and branches, and it ends where it meets a stronger one. Most of them lie about along the range, and the others cross it. The rivers follow the faults and cut deep there, and a fault raises the ground on one side. The floor of a valley gets wider with the flow of its river, so the valleys are narrow in the middle of the range and wide at its edge.

The main divide is a line along the range that no large river crosses. It is where the ways in from the two edges of the area take the same time. A way in is short along a fault, so the line winds. The range is higher near it. Near a low basin, the faults and the divide fade out.

Inside the area, the mountains replace the ground, and at the foot they blend into it. The relief stands on the roughed-out ground from before, so a front that you roughed out stays.

The rock is that of a range like the Alps. Sheets of rock lie along the edge of the area and go down steeply toward its middle, and long folds bend them. Most of a sheet is hard, so the ridges are hard, and branching valleys cut them. Between the hard parts are thin soft layers, which end in places, and the long valleys follow them. The layers are steep, so the rock on a ridge is the rock that the network read there. Soft rock is at the foot. A hard core is below the sheets, and it comes to the surface in long massifs. The layers from before the stroke stay above the new ones, and they go up by a half of the relief in the middle of the range. The worker makes the rock with each build, so the rock overlay shows it while the area is held. The rock goes into the height layer when the user applies the area.

The rock changes the mountains in three ways. Hard rock slows the flood that grows the network, so valleys follow the soft layers. The beds and the hillsides are steeper in hard rock. Near the foot, the flood ignores the rock, so the rivers leave the range by the shortest way. Rock influence is the strength of the first effect, from 0 to 100%, and its default is 30%. A high value gives many parallel valleys, as Folds does. The mountains follow this rock also on a layer with no rock layers, but that layer does not keep the rock.

When you paint more, the rivers far from the change keep their place and height. Thus the result depends on the order of the strokes, and equal strokes in the same order give equal results.

- Relief takes the place of Strength. It is the relief of the peaks over the roughed-out ground, with a soft cap.
- Valleys sets the width and the depth of the large valleys.
- Variance sets how much the sizes of the rivers differ.
- Plateau puts inner basins in the middle of the area, so it becomes a high plateau with a steep rim.
- Basins breaks the area into separate ranges with low basins between them.
- Divide sets how much of the main divide is closed. At 0, rivers cross the range in many places. At 100%, only the tips of the range have gaps. The default is 50%.
- Particles erodes the range with the particles of Erode. It is off by default. River size and Bends work as in Erode, and the modes share their values.
- Seed.

The mode has no Hardness. The peaks stay below the top of the elevation range of the layer.

With Particles, the erosion works as in Basin. The start is the ground of the network at two times its height. The particles start on the rivers of the network, and they wear the ground down in all the valleys. Each valley stops cutting at about the slope that it has with Particles off, so the particles remove only the extra height. Then the peaks of each part of the range get the height that the network gave them. The massifs and the large valleys thus stay, and the water shapes the crests and the side valleys.

- The water ends at the foot, at the outlets of the inner basins, and on the floors of the low basins. The rivers of the plain thus do not cut the range, and a plateau stays high.
- Hard rock stops the cut at a steeper slope.
- More paint can change the whole range, because the water of all its parts is connected.

A cell of the particles is as large as a texel. If the area needs more than 768 cells along one side, its cells are larger. While you paint, the worker makes a draft with at most 256 cells along one side. After you lift the pen, it makes the full result. The water runs on the GPU, as in Erode.

#### Island

Island paints the rough shape of an island. It is an area brush and a held stroke. While you paint, a worker lays the island with no erosion. "Apply" starts the erosion of rivers and waves, as for Island chain. While the island erodes, the progress capsule has a Cancel button, which stops the erosion and holds the island again. After the erosion, the island goes into the heightmap as one undo step.

A part painted as one piece stays one piece. The relief is that of an island of Island chain, on a pedestal under the sea.

- Height takes the place of Strength. It is the height of the highest peak above sea level.
- Fidelity sets how closely the coast follows the paint. At 0 percent, large bays and capes move the coast far from the paint, in a band near it.
- Erosion and Branching work as for Erode.
- Seed.

The mode has no Hardness and no Flow.

#### Coastline

Coastline makes a smooth painted coast rough. Fractal noise moves the shore by a distance on the ground, so the coast gets bays, capes, and small islands. Some parts of the coast stay calm, and other parts are broken. The mode measures the distance of each place to the shore from the start of the stroke, so the slope of the ground has no effect on the move, and a second pass adds no more change. The land behind the coast does not rise, and the deep sea floor does not drop. New land does not grow in front of a river mouth. At the end of the stroke, a hole of sea in the land becomes low land. A lake from before the stroke stays, and so does a large bay that new land cuts off.

- Land and Sea set the largest distance that the shore moves toward the sea and toward the land, in the display units of the world. At 0, the shore does not move, so the brush only gives the coast its profile.
- Scale sets the size of the largest features. It follows the brush size, and it is not smaller than Land and Sea. A new value locks it, and Lock scale off lets it follow the brush size again.
- Detail sets the weight of each octave.
- Grain works as for Noise.
- Inlets is None, Rias, or Fjords. The inlets follow the rivers of the terrain from the start of the stroke, and they cut below sea level at the river mouth. A larger river gets a wider and longer inlet. Noise at the mouth of a river also sets the length, and a tributary gets no longer inlet than its river. Thus each inlet is open from its head to the sea. If a river ends in a small pit beside the shore, the inlet goes on to the open sea. Noise and the relief shape the walls: the water goes farther into low ground and side valleys, and high ground stands out into the inlet. Thus ground that Erode shaped with Particles gives wider inlets with more branches. A ria is a funnel that is wide at the sea and shallow at its head, and a fjord keeps its width and its depth. A coast with fjords also has islands: narrow straits cut the outer land into pieces, and low, rocky islands rise in the sea near the shore. Most stretches of the coast have islands, in groups of different sizes, and a few have none. An island does not close an inlet. Width, Depth, and Reach show while the inlets are on, and a choice of Rias or Fjords sets them to its defaults.
- The Profile row shows On or Off, and it opens a page with the settings of the profile. Profile is off by default.
- Seed.

The mode needs a height layer, and it has no Strength.

The profile is the height of the ground against the distance to the new shore. A stamp moves the ground toward the profile by the weight of the brush. The profile does not change land into sea or sea into land. Noise changes the distances a little, so the contours are not parallel to the shore. Toward the end of the width, the profile fades into the ground from before the stroke, and it cuts no trench there.

- Sides selects the land, the sea, or both. The other side keeps its ground.
- Beach, Cliffs, and Shelf are presets. Each one sets the curves and the sizes of the two sides.
- The profile graph is a section of the coast, with the sea at the left and the land at the right. Its points work as in the taper graph. The end of each side does not move. If only one side is on, it fills the graph.
- Land width and Sea width set the distance from the shore to the end of each side, from 1 km to 200 km.
- Land height and Sea depth set the elevation at each end. With the Shelf preset, Sea depth is the depth of the deep floor, and the points of the graph set the edge of the shelf.

#### Compress

Compress lowers the ground of a painted area and keeps the shape of its relief. It is an area brush and a held stroke. The peak goes to the Target, and ground at or below the base does not change. If the Target is below sea level, the base is the lowest ground of the area. If not, the base is the lowest ground of the area or sea level, whichever is higher. Thus a Target on land keeps the sea floor and the coast. The mode only lowers the ground. If the peak is at or below the Target, the mode changes nothing.

- Target is the new height of the peak, from -7,000 m to 7,000 m.
- Curve. At 0, each height above the base scales by one factor. At 100 percent, low ground keeps almost all its height and high ground drops most.
- Feather is the width of a blend inside the edge of the area.

#### Tilt

Tilt lays tilted layers of rock under a painted area, raises the ground, and erodes it. The result is a cuesta landscape, a plain with ridges that have one steep side. The erosion makes the ridges: it lowers the soft layers faster than the hard ones. The gentle side of a ridge follows the hard layer down. It is an area brush and a held stroke.

Where the rock is plain, the stroke lays its own hard and soft layers, with random thicknesses and hardnesses from the seed. Where the rock has layers, the stroke tilts them, and its own layers fill the plain rock around them. The layers bend, and each one has its own bends, so the ridges are curved and are not parallel. Small bends make the steep sides ragged. Each hard layer has its own thickness, and it gets thinner and ends in places. The ridges thus have different widths, and rivers cut through them.

Before the erosion, the ground is one broad rise. It is highest on the side where the layers come up, and it goes down in the direction of the tilt. It is a little higher where the layers bend up. A noise makes hollows in the rise, and they give the rivers their paths. The depth of the hollows follows the Height.

The sizes of the bends and the thicknesses of the layers do not follow the brush radius. The layers keep their places while the area grows. While you paint, the worker makes the erosion with fewer steps. After the pen goes up, it builds the area with all the steps.

- Height takes the place of Strength. It is the rise of the highest side before the erosion. The rise fades out at the edge of the area and near the coast.
- Angle is the angle between the layers and the horizontal. A small angle gives wide ridges that are far apart.
- Direction is the compass direction in which the layers go down.
- Erosion sets the strength of the erosion. It can cut valleys a short distance past the edge of the area.
- Particles adds rivers that bend and get wider. It is off by default. River size and Bends work as in Erode, and the two modes share their values.
- Seed.

With Particles, the normal erosion runs first with 60 percent of its strength, and it cuts the first streams. The particles of Erode run last, for up to 8 million years at an Erosion of 100 percent. In this mode, the lowest slope of a valley is 0.2 times the slope that Erode uses, because the slopes of a plain are small. The particles do not make the ground higher than it was before the erosion. The water of the particles runs on the GPU, as in Erode.

If Height is 0 m and Erosion is 0 percent, only the rock changes, and the rock overlay turns on. A later Erode stroke then cuts the ridges out. If the rock layers are off, the stroke makes the same kind of ground, and it saves no rock.

The mode has no Hardness and no Flow. The sea floor does not rise.

#### Floor and Ceiling

The Brush panel has a Floor setting and a Ceiling setting. Each has a switch and an elevation, and both switches are off at the start. The two limits apply to all the modes. The brush changes only the ground from the floor to the ceiling, and that ground does not go below the floor or above the ceiling. Ground outside the limits does not change. Thus an Uplift stroke with a ceiling gives a plateau. If the floor is above the ceiling, no ground moves.

The brush circle shows the ground that a limit locks. Locked ground is ground below the floor while the floor is on, or ground above the ceiling while the ceiling is on. A part of the circle over locked ground is amber, and the rest of the circle is white. The trace event `stroke.begin` has the floor and the ceiling of the stroke.
