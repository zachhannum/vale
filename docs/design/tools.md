# Tools and the toolbox

## Toolbox

A tool takes its input from the pen or the pointer on the canvas. An operation takes layers, the selection, and parameters, and then it runs. The toolbox is a searchable list of the operations, open from every workspace.

An operation writes a new layer or edits its input in place. An operation that can do both has the choice Output, with "New layer" and "Edit in place". An edit in place is one undo step, and it changes only the selected features if the layer has a selection.

| Operation | Input | Output |
| --- | --- | --- |
| Polygonize | A raster layer, its color stops | Polygons, one for each step |
| Contour lines | Heightmap, interval | Lines with an elevation attribute |
| Smooth | Lines or polygons | The same layer with smoother outlines |
| Simplify | Lines or polygons | The same layer with fewer points |
| Orient lines downhill | Lines, a height layer | The same layer, with each line from its higher end to its lower end |
| Dissolve | Polygons, an attribute | Polygons joined where the attribute is equal |
| Clip | A layer, a polygon or the extent of a map frame | The part of the layer inside the shape |

The Toolbox panel groups the operations as Terrain, Lines, and Polygons. The page of an operation has its inputs, Output, the Collection row (see `layers.md`), Run, and the last result.

A new output layer records the operation, its inputs, and its parameters. When an input changes, the layer shows that it is out of date, and one action runs it again. All operations work on the sphere and live in the core crates, so the command line can run them too.

## Polygonize

Polygonize is optional. A map can draw the heightmap directly as bands with the lines of its color stops. Polygonize is for a map that needs the bands as vector polygons, for example to keep topography vector in PDF and SVG.

The operation traces the limits of the bands of a raster layer into one polygon layer. The Levels page sets the limits: the color stops, or each multiple of an interval from a base value. A run has at most 256 bands. Marching squares over all six cube faces gives closed rings with no gap at a face edge. A pixel at a limit is in the upper band.

- Smooth: a Gaussian filter before the trace, from 0 to 2 pixels.
- Simplify: the largest distance of a removed vertex, from half a pixel to 16 pixels. Each limit simplifies on its own, so close limits can cross.

Each band with an area is one feature, with `elev_min` and `elev_max` on a height layer, or `value_min` and `value_max`. The style has a rule for each band, in its color. On a height layer, the output can split at 0 m into two layers, for example Topography and Bathymetry. A new run replaces the output of the last run on the same input, as one undo step.

## Lines

The line tool draws rivers, borders, and roads in the active line layer. The app smooths the stroke and stores a normal line feature. The Smoothing setting is a filter width in screen points, so you zoom in for finer detail. Each stroke is one undo step.

A stroke that starts within 12 points of the end of a line in the layer extends that line, which keeps its UUID and attributes. Each other stroke makes a new feature.

Storage rules:

- A line that crosses the 180 degree meridian has two parts, one that ends at 180 and one that starts at -180.
- Two vertices of a part are at most 45 degrees of longitude apart.
- A line over a pole has two vertices at the pole, one with the longitude of each side.

## Terrain fit

The terrain fit of the line tool is for roads. When the pen lifts, the app moves the rough stroke onto the path of least effort over the first height layer. You choose the ends and the route, and the app only refines the line.

The search is A* in a corridor around the stroke. The cost grows with length, slope, and distance from the stroke. A grade above 10 percent is allowed only if no other path exists. Water crossings are short, and roads join the roads of the layer. The Balance slider goes from the sketch to the terrain. At the sketch end, the result is the plain line tool. The ends snap. The project does not save the settings.

## Polygons

The polygon tool draws areas in the active polygon layer. The stroke has the smoothing of the line tool, and it snaps and traces. The short great-circle arc between the ends closes the ring. Where the ring crosses itself, the polygon holds each area that the ring goes around. Each stroke is one undo step.

Storage rules:

- Each new edge has a vertex at each degree of arc, so the flat map draws the same shape as the globe.
- A ring that crosses the 180 degree meridian gives a polygon on each side, with an edge along the meridian.
- Each ring is closed, goes counterclockwise in longitude and latitude, and has no crossing edges. A hole is a ring of its polygon.

Modes:

- New, the default: each stroke makes a new feature.
- Add: the ring joins the first polygon that the stroke reaches. A stroke that starts inside a polygon or within 12 points of it reaches that polygon first. A stroke that overlaps no polygon changes nothing.
- Subtract: the ring is cut out of each polygon of the layer that it overlaps. A cut can split a feature, leave a hole, or delete the feature.

Add and Subtract keep the stored vertices of the old outline, the UUID, and the attributes.

### Polygon brush

The Polygon brush paints polygon area with a round brush, for example a river channel. A loop keeps its middle as a hole.

Settings: the three modes of the polygon tool, Smoothing, and Size (the radius, 1 to 60 screen points). Pencil pressure makes the radius smaller.

The brush starts in Add each time, and the polygon tool keeps its own mode. In Add, a stroke that reaches no polygon makes a new feature. The brush does not snap or reshape. Each stroke is one undo step.

## Points

The point tool places named places in the active point layer. A point snaps, and a point that snaps to a vertex gets its stored position.

A new feature gets the default value of each field and becomes the selection, so you enter its attributes in the Attributes panel. With the toggle "Focus new features" on (off by default), a new feature takes the focus in the field that you edited last in its layer, so ten points take ten taps and ten names. The feature and its typed values are one undo step.

## Measure

The Measure tool measures a path of great-circle arcs on the globe, in the flat view, and in the map frames of the Atlas. It changes no layer. A tap on the first point of a path with three or more points closes it. A closed path shows its perimeter and the smaller of its two areas, on a sphere with the radius of the world, in the display units of the world. A path that crosses itself shows no area.

A measurement is temporary. While Measure is the tool, undo and redo act on the path. The math is in `vale-sphere`, with the same functions as the area and length expressions.

## Select

The Select tool selects features on the globe, in the flat view, and in an entered map frame of the Atlas, with one selection for all. By default, it selects in the active vector layer, which is the layer selected in the Layers panel. A hidden layer has no selection.

- A tap selects one feature, and a pen or mouse drag selects a box.
- Shift adds or removes. On touch, a held finger or Add in the controls acts as Shift.
- A tap on a selected feature of a multiple selection makes it the key feature, which Subtract uses.

A tap hits the nearest point or line in reach, or else the polygon under it. A change of the tool keeps the selection.

Selectable sets the layers that the tool selects in: "Active layer" (the default), or checked vector layers, so a selection can span layers. A selection in one layer makes it active.

A drag on a selected point moves it, as one undo step. Select moves points only.

The Attributes panel shows the attributes of the selection. With several features of one layer, a field shows the shared value or "Mixed", and an edit sets each feature in one undo step. After you edit a field, the next feature that you select in the layer gets the focus in that field. A button on a field lists the values that other features have, up to 50, so a value keeps one spelling.

"Delete selection" deletes the selected features in one undo step. On the desktop, the Edit menu has "Delete selection", "Merge…", and "Subtract".

## Attribute table

The attribute table shows the features of a vector layer as rows, with a column for each field. The row Features on the page of a layer opens it. On the desktop, "Open attribute table" opens it in a dock below the canvas. The project does not save the table.

- The filter field holds an expression. "All | Selected" limits the rows to the selection.
- A column header sorts up, down, then not at all. Empty values are last.
- The table draws only the visible rows, so 50,000 features have no delay.

The selection of the table is the selection of the Select tool. An edit of a cell of a selected row sets the field of each selected row, with the checks of the Attributes panel, in one undo step.

## Reshape

Reshape redraws a part of an outline with a stroke of the line tool or the polygon tool. With the Reshape switch on, a stroke that starts within 12 points of the outline of a feature in the active layer reshapes the nearest feature. Reshape needs no selection, and it works only in the New mode of the polygon tool.

- On a polygon, the stroke ends within 12 points of the same ring, and the larger of the two possible shapes stays. A stroke that ends away from the ring changes nothing.
- On a line, a stroke that ends on the line replaces the part between its ends. Otherwise it replaces the rest of the line toward the nearer end.

With "Shared borders" on (the default), a reshape of a polygon also reshapes each polygon of the layer that has the full replaced part on its outline, so the border has no gap. A lake and its island change together.

The stroke does not snap to the feature that it reshapes. Each reshape is one undo step, and the feature keeps its attributes.

## Split

Split cuts lines and polygons of the active layer along a stroke, for each feature that the stroke crosses from side to side. A selection does not limit it.

Each polygon part shares the vertices of the cut. A stroke that ends inside a polygon changes nothing. A very small part joins its neighbor. An uncut island or hole goes to the part that holds it, or else to the largest part. Each part is a new feature with a new UUID and the old attributes, in the old place in the draw order, and the parts become the selection. The stroke snaps and traces. Each split is one undo step.

## Subtract

Subtract is a command of the Select tool. The key feature cuts its area out of each other selected polygon that it overlaps, in any layer, and the key does not change. The new outlines use the vertices of the key. A polygon that the cut covers goes away. Each cut is one undo step. "Subtract" is off unless the key is a polygon and another polygon is selected.

## Merge

Merge joins the selected features of one layer into one feature.

- Polygons that touch or overlap lose the border between them. Others become parts of one feature.
- Two lines that share an end become one line. Others become parts of one feature.
- Points become one multipoint feature.

Merge asks which feature keeps its attributes, unless all have the same attributes. The merged feature keeps the UUID and draw-order place of that feature. Each merge is one undo step.

## Vertex

Vertex edits one line or polygon of the active layer by its vertices, shown as handles. A chooses it on the desktop.

- A drag of a handle moves its vertex. A drag of a selected handle moves all selected vertices by the same rotation on the sphere. Only the dragged vertex snaps.
- A tap on an edge adds a vertex. A box selects vertices.
- "Delete vertex" deletes the selected vertices. A line keeps two, and a ring keeps three.
- "Smooth vertices" smooths the part between the selected vertices.

A vertex is known by its stored position. A trace copies the vertices of its target, so a shared border has shared positions. With "Move shared vertices" on (the default), an edit changes each feature of the layer with a vertex at the same position. A move that makes a ring cross itself makes simple rings. Each edit is one undo step.

## Attribute schema

The panel of a vector layer lists its fields. A field has a name, a type, and a default value. "Add field…" adds one, and "Delete field" removes one.

- A name is not blank and not `fid`, `geom`, or `uuid`.
- No two fields of a layer share a name, with no regard to case.
- The default value must be of the type.

A new field is null in each feature, and new features get the default. A change of the type converts each value, and a value that does not convert is null. A new point layer has a `name` text field, which is its label text. A rename of a field changes each expression that uses it: rule filters and properties, the label text, the priority field, and the label classes of the maps and map styles. Each change of the schema is one undo step.

## Snapping and tracing

The vector tools share one snap service. A snap moves a position to the nearest target within the snap distance. A trace makes a stroke follow a target. The targets are the vertices and edges of vector features, and the color stops of raster layers shown in the Bands display. A vertex wins over an edge or a color stop.

Each layer has its own snap targets: the layers that its edits snap to, and for each the types Vertices and Edges, or Color stops for a raster layer. A new layer targets only itself. An image layer has no targets, and a hidden layer is never a target. The project file holds the targets, and a change is not an undo step.

The snap distance is 4 to 32 screen points, and the default is 12. Tracing rules:

- Near an edge, the stroke locks on and follows the target forward. Far enough away, it is free again.
- The traced part copies each stored vertex of the target, so two features share the border exactly. The app does not smooth it.
- A stroke from the end of a line in the same layer extends the line and does not trace it.
- A color stop target is the line where the smoothed field crosses the stop value, at the current zoom. Its trace has no stored vertices to copy.

The Snap cell of a tool turns snapping on or off, and a hold opens the Snap panel: the Snapping switch, the snap distance, and the toggles Vertices, Edges, Points, or Color stops of each visible layer. In the Atlas, Measure snaps to the layers of the map. On the desktop, the menu is "Snap options".

The service has a position snap, which gives the point, the feature, and the stored vertex, and a tracer, which gives the free and traced parts of a stroke.

## Editing scope

Version 1 draws the shape of the world and leaves color artwork to tools such as Photoshop. Its editing tools:

- Heightmap painting on the globe.
- The toolbox, with polygonize and six other operations.
- Freehand lines and polygons on the globe.
- Point placement, with attributes in the Attributes panel.
- An attribute table with sort, filter, and bulk edit.
- Line and polygon editing: Vertex, Reshape, Add and Subtract strokes, Split, the Polygon brush, Subtract, and Merge, with snapping and smoothing.
- Label editing on the map: pin, move, select a candidate, exclude.

A full vector drawing tool set comes after version 1.
