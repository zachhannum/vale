# Maps and the atlas

The atlas has three levels: maps, pages, and map frames. The atlas is the ordered list of the pages.

## Maps

A map shows the layers of the world in one projection. It has a name, a projection, a switch and a style for each layer, label classes, and label weights. A map has no scale and no page size. Its extent is the part of the world that its frames show. Each map has one projection center.

A new frame and its map are made together, and a delete of the frame deletes its map. One map can be in many frames, for example an inset or an island chain. A change to a map shows in each of its frames. A manual change to one label (pin, move, hide) belongs to one frame.

A map draws the vector, raster, and image layers of the world, but no rivers, which belong to the globe. A new layer is on in each map. The eye of a layer in the World workspace does not change a map switch.

### Map styles

A map style is a named set of layer switches, layer styles, label classes, and label weights that many maps share. It gives a series of maps one look when each map has its own projection. A map links to one map style or to none.

- A linked map draws each layer with the map style.
- A change in a frame of a linked map is a local change: a style, a switch, label classes, or weights that the map holds for one layer. It replaces the map style for that layer only. "Edited" marks the map, each changed layer, and each changed class.
- "Update map style" moves the local changes into the map style. "Reset to map style" removes them, for the map or for one layer.
- "Save as map style…" moves the settings of the map into a new map style and links the map to it.
- A link to a map style drops the own settings of the map. A change to None, or a delete of a map style, gives each linked map a copy of what it drew.

Each of these commands is one undo step. Map style names are unique.

## Workspaces

The app has two workspaces, World and Atlas. You draw and edit features only in the World workspace, and you select features and edit attributes in both. The selection is shared. The Atlas workspace shows one page. You edit a map in a frame, at the scale of the page, so the labels and the styles show as they export. The labels of a frame come from the whole frame, so a pan or a zoom of the page does not change them.

## Pages

A page has a page size (presets or a free value, with units), a paper color, a resolution, its map frames, and its furniture (the items around the maps). The resolution is in dots per inch, from 36 to 1,200, and a new page has 300. The PNG export and the raster images of the PDF export use it. The last page cannot be deleted.

A page template holds the page size, the margins, and the furniture positions. Many pages share one template.

The Pages panel holds the page settings, the template, and the layout grid. The overview of all pages opens, reorders, adds, and deletes pages.

### What the screen shows

The screen shows what the export holds: the line widths, symbol sizes, and text sizes of the printed page at the zoom of the view, and raster layers at the page resolution. The switch "Pixel preview" draws the frames and the furniture at the page resolution, so you see how small text and thin lines come out. The flag `--pixel-preview` turns it on at the start.

### Layout grid and snapping

The layout grid is a grid of lines on all pages, with a switch "Layout grid", a spacing, and a color. The project saves it, and an export leaves it out.

The switch "Snap to layout" (the Snap cell) turns snapping on and off, and the project does not save it. A move, a resize, or a vertex drag snaps to the page edges and center lines, the template margins, the other frames and items, and the grid lines. The snap distance is the snap distance of the World workspace. Shift, or a second finger held on iPad, locks a polygon edge to horizontal, vertical, or 45 degrees.

## Map frames

A map frame is an area on a page that shows one map. Its shape is a rectangle or a polygon, and a polygon can have notches and holes, for example a cut-out for an inset. The first vertex edit of a rectangle makes it a polygon. The frame holds:

- its shape on the page
- the center, the scale, and the rotation of the map in the shape
- the fill, a color behind the map. With the fill off, the paper shows through.
- the neatline, the world outline, the border, the reference grid, and the graticule
- the frame break
- the manual changes to its labels

Without a frame break, the map draws only inside the shape. The whole map fits in a new frame.

The Frame tab has three commands on the box of the projection outline: "Center map" centers it, "Fit map" scales and centers it to fit the frame, and "Fit frame" moves the frame edges to it.

### Neatline and world outline

The neatline is a line on the edge of the shape, and it follows each notch and hole. The world outline is the line along the edge of the projection, for example the circle around an orthographic map. Each has a switch, a color, and a width. Both belong to the frame, so two frames of one map can differ.

### Border and reference grid

The border is a band around the frame, at a set distance outside the bounding box of the shape. It has a switch, a width in millimeters, a style, colors, a stroke, and a distance for all sides or for each side ("Distance by side"). A negative distance puts that side inside the bounding box.

- A part of the shape that crosses the band covers it, and the band stops at a gap around the shape. Thus a polygon frame can reach past the band, as a peninsula reaches past the margin of a printed atlas.
- The space between the shape and the band is not filled, so another frame can show there.
- A solid band has one color. A graduated band changes between two colors at each line of the graticule interval, also while the graticule is off.

The reference grid labels the band with columns for the meridian intervals and rows for the parallel intervals. "Columns" chooses letters or numbers for the columns. Columns count from the west, and rows from the north. The grid needs the band: the grid turns the border on, and the border off turns the grid off.

### Graticule

The graticule has an interval, a color, a width, and edge labels. "Auto interval" makes the interval follow the scale. The edge labels have the format "DMS" or "Decimal", and for meridians and for parallels a switch, text settings, placement settings, and a switch for each edge.

### Frame break

A frame break lets part of the map draw past the edge of the frame, as many atlases show. A new frame has none. A frame break has:

- an area: the land of the height layer, all features of a polygon layer, or chosen features of a polygon layer. If the map masks the layer, the area is the part that the mask keeps.
- "Distance" in millimeters. Outside the shape, the map draws only inside the area and within the distance.
- "Gap" in millimeters, a band of paper around the area across the neatline and the border.
- "Whole features": a part of the area that does not touch the frame also draws when it is fully within the distance, for example an island.
- "Whole parts": a piece of the area outside the frame draws whole when it is fully within the distance, and else it does not draw.
- "Graticule": the graticule also draws in the frame break.

All layers draw in the frame break. The fill and the reference grid stay inside the shape. The area draws over the neatline and the border. "Select features…" chooses the features on the globe.

## Frame panels

A frame has four panels: Frame, Projection, Layers, and Labels. They show the selected frame. On iPad, the Frame panel is part of Properties, which shows the selected frame or item. On the desktop, the four panels are tabs.

- **Frame** holds the map name, the map style, the shape, the position, the frame break, and the lines and grids.
- **Projection** edits the projection of the map, lists the custom projections, and shows the distortion in the frame.
- **Layers** shows the collections of the map (see "Collections" in `layers.md`). It edits the style of a layer in the map, with the Style section of the World workspace, and the globe style stays. "Copy globe style" copies the globe style into the map.
- **Labels** edits the label classes and the weights of the map.

### Label classes

The Labels tab lists the classes of the map in priority order, and the top class places its labels first. A map can have more than one class for a layer, and each class whose filter matches a feature labels it. A layer with no class in the map uses the label settings of the layer. A layer whose classes are all deleted has no labels in the map. `labeling.md` gives what each setting does in the labeler.

The Weights page gives each vector layer weights from Free to Forbidden for the labels of other features: "Symbol", "Line", or "Fill" and "Outline". The weights of a layer are part of its style in the map.

The page of a class has the segments Text (font, size, case, color, halo, and text), Placement (choices by feature type), and Conflicts (buffer, masks, duplicates, fallbacks, and abbreviations). A polygon label is "Best fit", "Curved", "Along parallel", or "Horizontal". In a new class, "Join connected lines" is on, "Remove duplicates" and "Mask layers" are off, and all fallbacks except "Truncation" are on. "Truncation" always stays below the last other fallback that changes the text.

## Furniture

A page can have any number of text boxes, legends, scale bars, north arrows, and color keys. Each item links to one frame of its page. A new item links to the largest frame. When a frame is deleted, its items link to the largest frame that stays. Each text part of an item has the text settings of a label class.

### Text box

The text of a text box is a template with text and chips, as the label text of a layer is. A chip is a value of the page or of the linked frame: the scale, the map name, the page name, the page number, the page count, or the date.

- The scale is a fraction or a relative scale, for example "1 cm = 250 km", in the display units of the world.
- A frame value with no frame shows a dashed box on the screen and nothing in an export.

### Scale bar

A scale bar has one of six styles: alternating, double alternating, hollow, single division, stepped line, or line. It shows one or two units with the same zero, one on each side of the line. It sets its divisions, the division value, the fills, the marks, the numbers, and the unit label.

### Color key

A color key shows the color bands of one raster layer that its frame shows. A new key shows the height layer of the frame, or else the top raster layer. If the frame does not show the layer, the key draws nothing.

- "Extent" is "In frame" or "All". In frame, the key shows only the bands of the values in the frame. An export waits for those values.
- The layout "Strip" is a row of boxes with values at the lines between them. On a height layer, it can split at sea level into a sea row and a land row. It can show a second unit with a name, a factor, and an offset.
- The layout "List" is a column of boxes, each with its band name or else its range.

## Tools

The Atlas workspace has the tools below and the Measure tool. Pan is the default tool. On the desktop, the Label tool is the only furniture tool.

- **Pan** selects with a tap and pans the page. It changes nothing on the page.
- **Frame** draws, moves, and resizes frames. **Furniture tools** put items on the page.
- **Select** selects, moves, and resizes frames and items. A double tap enters a frame, and then the tool selects features in that frame.
- **Vertex** edits the vertices of a frame shape. The outer ring keeps 3 vertices.
- **Move** is the only tool that pans and zooms the map in the selected frame. The rotation of the Frame tab, or Alt with a drag, rotates the map.

Cut, Copy, and Paste move a frame or an item to another page. A pasted frame gets a new map, a copy with the same map style and collections. A pasted item keeps its frame if the frame is on the page, and else it links to the largest frame. Each edit, Cut, and Paste is one undo step.

## Export

| Format | Use | Notes |
| --- | --- | --- |
| PDF | Print and books | One file with the selected pages. Text stays selectable, and fonts are subset and embedded. |
| SVG | More work in Illustrator or Inkscape | One file per page, with layers kept as groups. |
| PNG or TIFF | Web and virtual tabletop tools | One file per page at the resolution of the page, rendered in tiles. |

The Export form sets the pages (All, This page, or a range such as "1–4, 7"), the format, the name, and "Transparent paper" for a PNG. The name starts as the name of the world. Several PNG pages give the files `<name>-<page number>.png`.

In a PDF, the frame lines and label masks are vector, and a brush line is a raster image. Export uses RGB color.

On iPad and iPhone, each export form has two buttons. "Export…" opens the Files app, which moves the files to the folder that the user picks. The share icon opens the share sheet, with AirDrop, "Save to Files", and the other apps. The system does not tell when another app finishes the read of a shared file. Thus a shared export stays in the temporary folder for at least one hour, or until the next start of the app.

An export on iPad and iPhone continues for a short time in the background, for as long as iOS allows. The GPU does not draw there, so a page or an image that needs the GPU waits until the app comes back.

The atlas has no place-name index.
