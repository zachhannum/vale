# Tools and the toolbox

## Toolbox

A tool takes its input from the pen or the pointer on the canvas, for example the line tool and Select. An operation takes layers, the selection, and a few parameters, and then it runs. The toolbox is a searchable list of the operations, open from every workspace. Polygonize is one operation in the list and not a button of its own.

Each operation either writes a new layer or edits its input in place. An operation that can do both has the choice Output, with "New layer" and "Edit in place". An edit in place is one undo step. If the input layer has a selection, an edit in place changes only the selected features.

Version 1 has seven operations.

| Operation | Input | Output |
| --- | --- | --- |
| Polygonize | A raster layer, its color stops | Polygons, one for each step |
| Contour lines | Heightmap, interval | Lines with an elevation attribute |
| Smooth | Lines or polygons | The same layer with smoother outlines |
| Simplify | Lines or polygons | The same layer with fewer points |
| Orient lines downhill | Lines, a height layer | The same layer, with each line from its higher end to its lower end |
| Dissolve | Polygons, an attribute | Polygons joined where the attribute is equal |
| Clip | A layer, a polygon or the extent of a map frame | The part of the layer inside the shape |

The Toolbox panel has a search field at the top, and below it a tile for each operation, in the groups Terrain, Lines, and Polygons. The search hides each tile whose name does not hold the text. The tile of an operation that the app does not have yet is faded. A tap on a tile opens the page of the operation, with its inputs, the choice Output, the Collection row of a new layer, the Run button, and the result of the last run. The section "Collections" of `layers.md` describes the Collection row.

A new output layer keeps a record of the operation, its inputs, and its parameters. When an input changes, the layer shows that it is out of date, and you run the operation again with one action.

All operations work on the sphere. They live in the core crates, so the command line can run them too.

## Polygonize

The polygonize operation traces the limits of the bands of a raster layer, and it writes one polygon layer. The Levels page sets the limits: the color stops of the layer, or each multiple of an interval from a base value, as the contour polygons of QGIS and GDAL do. A run has 256 bands at most. With an interval, each band has the color of the layer at the middle of the band, and on a height layer the limits include 0 m for the split. The pixel centers of all six faces are the points of one mesh. The mesh has a quad between four pixels of a face, a quad across each face edge, and a triangle at each cube corner. Marching squares on this mesh gives each limit as closed rings. Two cells put the crossing on the edge between them at the same point, so the rings have no gap at a face edge or a cube corner. A pixel at a limit is in the upper band, as in the preview.

The operation reads the layer at its full face size. It filters and traces one face at a time, so it holds the values of one face in memory. The run works on a worker thread. The page shows its progress, and Cancel stops it. The Smooth control sets the width of a Gaussian filter on the values before the trace, from 0 to 2 pixels. The Simplify control sets the largest distance of a removed vertex from the ring, from half a pixel to 16 pixels, and it shows that distance on the ground. Each limit simplifies on its own, so above half a pixel two limits that are closer than the distance can cross, and a band smaller than the distance can go.

Each band with an area is one feature. A feature of a height layer has the attributes `elev_min` and `elev_max`, and a feature of another raster layer has `value_min` and `value_max`. The style has a rule for each band, with the color of the band. On a height layer, the operation can split the output at 0 m into two layers, for example Topography and Bathymetry.

The polygons are an output layer of the toolbox. When the heightmap changes, the page of the operation and the panel of each output layer show that it is out of date. Run again in the panel runs the operation one more time. A new run replaces the output layers of the last run on the same input, as one undo step. A map can use the polygons, so topography stays vector in PDF and SVG. It can also use the stepped raster with the lines of its stops.

## Lines

A freehand line tool draws rivers, borders, and roads on the globe. The app smooths the stroke and stores it as a normal line feature. The tool draws in the active line layer, and each stroke is one undo step.

The path of the stroke is a curve through the pen samples, so a fast stroke has no corners. A Gaussian filter then takes away the shake of the hand. One Smoothing control sets the width of the filter, from 0 to 8 points on the screen. The default is 35 percent. A slow stroke gives a sample at each point, so its detail stays. The width is on the screen, so you zoom in to draw finer detail. The ends of the stroke stay where the pen was.

A stroke that starts within 12 points of the end of a line in the layer extends that line. The line keeps its UUID and its attributes, and the filter reads the end of the line, so the joint has no kink. Each other stroke makes a new feature.

In a free part of the stroke, the app removes each vertex that is less than 0.1 points from the simpler line. Where the line crosses the 180 degree meridian, it has two parts. One part ends at 180 and the next part starts at -180, at the same latitude. Two vertices of a part are at most 45 degrees of longitude apart, so a renderer in longitude and latitude draws each step the short way. Where a line goes over a pole, it has two vertices at the pole, with the longitude of each side. The globe draws each step as a great-circle arc.

## Terrain fit

The line tool has a terrain fit for roads. You draw a rough road between two places, and the app moves the line onto the path of least effort over the ground. You choose the ends and the route, and the app only refines your line. The fit runs when the pen lifts. The result is a normal line feature in the active line layer, with the smoothing of the line tool, and the stroke is one undo step. A later change to the terrain does not move a road.

The fit uses the first height layer of the project. With no height layer, the switch is disabled. The search is A* (a shortest-path search) on the texels of the cube map, in a corridor around the stroke. The corridor keeps the search fast, and it keeps the road near the route that you drew. Each texel has 16 neighbors: the 8 texels around it and the 8 texels at a knight move. A neighbor across a face edge is on the next face, so a road has no gap at a face edge or at 180 degrees.

The cost of a step is its length times a slope penalty, plus a penalty for the distance from the stroke. A step with a grade above 10 percent is not allowed. If no path below the limit exists in the corridor, the search runs again without the limit. A step from land into the sea or into a river has a fixed cost, so the road crosses water at a narrow place. A step along a line of the same layer costs half as much, so a new road joins the roads that exist. After the search, a pass replaces parts of the path with straight lines that cost almost the same, so the road does not zigzag.

The Balance slider sets the balance between the sketch and the terrain. Toward the terrain end, the corridor is wider and the distance from the stroke costs less. At the sketch end, the result is the same as the line tool with the fit off. The ends of the stroke use the snap service, so a road can start at a city or at the end of another road. A stroke that starts at the end of a line in the layer extends that line. The settings are not saved in the project.

## Polygons

A freehand polygon tool draws forests, deserts, lakes, and other areas on the globe. The tool draws in the active polygon layer. Each stroke makes one new feature, and each stroke is one undo step. The stroke has the smoothing of the line tool. It uses the snap service, so a part of the outline can trace a coast or a border.

The short arc of a great circle between the two ends of the stroke closes the ring. Each new edge gets a vertex at each degree of arc, so the flat map draws the same shape as the globe. Where the ring crosses itself, the polygon holds each area that the ring goes around. The area outside is the largest area between the parts of the ring, so the polygon has no holes. Two areas that touch at one point are two polygons of the feature.

Where the ring crosses the 180 degree meridian, the feature has a polygon on each side, with an edge along the meridian. A ring around a pole goes along the meridian to the pole and then along the pole. Each ring is closed and goes counterclockwise in longitude and latitude, and no two of its edges cross.

The tool has three modes: New, Add, and Subtract. New is the default, and in New each stroke makes a new feature. In Add and Subtract, the stroke closes into a ring as in New, and its area changes polygons that exist. The stroke snaps and traces as in New, so a part of the new outline can follow a coast.

- Add joins the area of the ring to one polygon of the layer: the first polygon that the stroke reaches. A stroke that starts inside a polygon, or within 12 points of its outline, reaches that polygon first. A stroke that overlaps no polygon changes nothing. Ground between the stroke and the polygon joins only where it is inside the ring.
- Subtract cuts the area of the ring out of each polygon of the layer that the ring overlaps. A cut through a polygon leaves one feature with two polygons, and a cut inside a polygon leaves a hole. A cut that covers a whole feature deletes the feature.

The outlines of the feature and the ring divide the sphere into areas, and the result is a set of these areas. Thus the result is valid on the sphere, also across the 180 degree meridian and around a pole. The stored vertices of the old outline do not move, and the feature keeps its UUID and its attributes. A hole is a ring of its polygon, and each ring goes counterclockwise in longitude and latitude. Each stroke is one undo step.

On the iPad, the mode cell is the first control cell of the polygon tool. It shows the icon and the name of the mode, with a small triangle in its corner, as the Sculpt cell does. A tap or a hold opens the list of the three modes next to the cell. A tap on a mode chooses it and closes the list, and a tap outside the list closes it. On the desktop, the mode cell is on the rail, and the panel of the tool has the three modes. Shift during a stroke chooses Add for that stroke, and Option chooses Subtract. The mode is not saved in the project.

### Polygon brush

The Polygon brush paints polygon area with a round brush, for example the channel of a river. It is a tool of a polygon layer, next to the polygon tool. Each point within the brush radius of the smoothed stroke is in the area, and the two ends are round. A tap paints a round dot. The radius is the Size slider, in points on the screen, from 1 to 60. Apple Pencil pressure makes the radius smaller, down to 15 percent of the slider value. A mouse and a finger paint at the full radius.

The outline of the area is a ring around the stroke. A round join goes around the outer side of each turn, and the inner side goes through the center of the brush. The area is each part of the sphere that the ring goes around, so a stroke that crosses itself is one area, and a loop keeps its middle as a hole. The outline is simplified so that no vertex moves more than 0.25 points, and each edge gets a vertex at each degree of arc. The result is valid across the 180 degree meridian and around a pole.

The brush has the three modes of the polygon tool. Each switch to the brush chooses Add, and the polygon tool keeps its own mode. In Add, the area joins the first polygon that the edge of the brush reaches, and a stroke that reaches no polygon makes a new feature. Thus you paint an area and then paint more of it with no change of mode. Subtract on a land layer cuts a river channel that opens into the sea. The brush does not snap, and it does not reshape. Each stroke is one undo step. While the pen is down, the globe shows the band of the brush in the color of the layer, or in light gray in Subtract.

On the iPad, the brush has the mode cell, the Smoothing slider, and the Size slider. During a drag of the Size slider, a circle shows the brush. The Brush panel holds the Smoothing slider and the Size slider. On the desktop, the rail has "Polygon brush" for a polygon layer, and its panel has the Smoothing slider, the Size slider, and the three modes. A circle at the pointer shows the brush.

## Points

The point tool places cities, landmarks, and other named places in the active point layer. A tap of the pen or a click of the mouse places one point, and a finger turns the globe. The point snaps to the targets of the snap service. A point that snaps to a vertex gets the stored position of the vertex.

A new point, line, or polygon gets the default value of each field, and it becomes the selection. You enter its attributes in the Attributes panel, so you can name a town, a river, or a country when you draw it. No card and no window opens over the canvas.

When the Attributes panel is open, it shows the new feature. The toggle "Focus new features" is in the title row of the Attributes panel, and it is off at the first start. While it is off, the Attributes panel does not ask for a value. A new feature takes the focus away from the field that has it, so the keyboard goes away. While it is on, a new feature takes the focus in the field that you edited last in its layer, or in the first field. The next tap of the point tool, or the next stroke of the line tool or the polygon tool, places the next feature, so ten points take ten taps and ten names. The app keeps the toggle with the settings of the tools, and the project file does not hold it. Return goes to the next field, and on the last field it ends the edit. The feature and the values that you type before the next feature are one undo step. Undo, a change of the tool, a change of the layer, and a change of the selection end the edit first. When the Attributes panel is closed, nothing opens. A stroke that extends a line or reshapes a feature makes no new feature, so it does not change the selection or the Attributes panel.

The app does not know the height of the on-screen keyboard. On the iPad, it takes the top of the keyboard at 45 percent of the screen height in landscape, and at 62 percent in portrait. On a compact screen, the keyboard is 336 points high, with the bottom band. While a field has the focus, the keyboard is up. If a new point is under the inspector, or under the keyboard, the globe turns, so the point is in the free part of the canvas. When the keyboard comes up, the globe turns again if it must.

## Measure

The Measure tool measures a path on the world. It works on the globe, in the flat view, and in the map frames of the Atlas, and it does not change a layer. A tap of the pen, a click of the mouse, or a tap of one finger adds a point to the path, and a drag turns the globe or moves the page. A point snaps to the targets of the snap service when Snap is on. On the globe and in the flat view, the targets are the snap targets of the active layer. In a map frame, the targets are the vertices and the edges of the vector layers that the map shows, and the color stops are not targets.

Each segment is the short arc of a great circle, with a vertex at each degree of arc, as in the polygon tool. A label at the middle of each segment shows its length. In the iPad layout, the readout shows the length of an open path. The desktop layout has no readout, so it shows only the labels. A tap on the first point of a path with three or more points closes the path, and so does Return on the desktop. The readout then shows the perimeter and the area, on a sphere with the radius of the world. The area is the smaller of the two areas that the path divides the sphere into. A closed path that crosses itself shows its perimeter and no area. The lengths and the areas use the display units of the world. A tap after the path is closed starts a new path.

In the Atlas, the path shows in each map frame of the page, cut at the frame shape. A path can cross from one frame to another, because all the points are in longitude and latitude.

A measurement is temporary, and the project file and the undo log do not hold it. While Measure is the tool, undo and redo act on the path and not on the project. A new point, the close of the path, and "Clear path" are each one step. A new change empties the redo steps. A change of the tool, a change of the workspace, a change of the page, and "Clear path" clear the path. A change of the tool, the workspace, or the page also clears the undo steps of the path. A change of the view, of the layer, or of the radius does not clear it, and the values follow the radius and the units.

The math is in `vale-sphere`, and the area and length expressions use the same functions.

## Select

The Select tool selects features on the globe and in the flat view. The Select tool of the Atlas workspace also selects features, in an entered map frame, and the two tools have one selection. The active layer is the layer that is selected in the Layers panel. By default, the tool selects in the active vector layer only. A hidden layer has no selection. A tap of a finger, of the pen, or of the mouse selects one feature, and a tap on empty ground clears the selection. A drag of the pen or of the mouse selects the features in a box. A drag of one finger turns the globe, and two fingers pan and zoom, as in the other tools.

A finger that holds still on the canvas for 0.3 seconds acts as Shift until it moves or lifts. It does not turn the globe while it holds. With Shift, a tap adds a feature to the selection, or takes it out if it is selected, and a box adds its features. A tap with Shift on empty ground changes nothing. Two fingers that come down together are not a hold, so the tap of two fingers stays undo. On the desktop, a click with Shift adds or takes out, and a drag with Shift still turns the view. Add in the controls of the Select tool makes each tap and each box act as Shift, for one hand.

With two or more features selected, a tap on a selected feature makes it the key feature, and the selection stays. To select one of the selected features alone, you clear the selection first. The key has a wider gray outline, on white. A command that needs one feature to act on the others uses the key. A selection that loses the key has no key.

A tap hits a point or a line within its reach on the screen: 22 points for a finger, 12 points for the pen, and 8 points for the mouse. A finger thus has a target of 44 points. The nearest point or line wins. If no point or line is in reach, the polygon under the tap wins. A feature on the far side of the globe is not hit.

A box selects a feature if a vertex of the feature is in the box, if an edge crosses the box, or if the polygon holds the box. The selection shows as a gray ring around each point, a wide gray line on each line and each outline, and a handle in the accent color at each end of a line. A change of the tool keeps the selection, and the selection shows in each tool. Deselect in the tool column clears it in each tool, and so does Deselect on the rail on the desktop. In the flat view, the selection shows, and the vector layers show their fills and their strokes.

Selectable in the controls of the Select tool opens a list of the layers that the tool selects in. The list has "Active layer" with the name of the active layer, "Select all", "Deselect all", and a row with a check for each vector layer, top first. "Active layer" is the default, and a mark shows on it while it is on. A tap on a layer row checks the layer or clears its check, and the tool then selects in the checked layers. "Select all" checks each vector layer, "Deselect all" clears each check, and a tap on "Active layer" goes back to the active layer. The list stays open while you check layers, and a tap outside it closes it. The two workspaces have one list, and the project does not save it. On the desktop, Selectable is a cell on the rail, with the same rows.

With checked layers, a tap selects the nearest feature of the checked layers that show, and a box selects the features of all of them. If two features are at the same distance, the top layer wins. A selection can thus hold features of more than one layer. A selection in one layer makes that layer the active layer, and a selection in more than one layer keeps the active layer.

A pen drag or a mouse drag that starts on a point of the selection moves that point. The move is one undo step when the pen or the mouse comes up. The tool moves points only. Lines and polygons change in vertex editing.

A selection opens nothing over the map. The Attributes panel shows the attributes of the selection. It follows the selection in each tool, so it always matches the highlight on the canvas. With one feature, the Attributes panel has a field for each attribute, in a column. A value that is not of the field type has the warning color, and a change of a field is one undo step when the field loses the focus. With more than one feature of one layer, the Attributes panel shows the count above the fields. A field whose value is the same in each feature shows that value. A field whose values differ is empty and shows "Mixed", and it changes nothing until you edit it. An edit of a field gives the value to each selected feature in one undo step. With features of more than one layer, it shows the name of each layer and the count of its features. With no selection, it shows "Select a feature to see its attributes." After you edit a field, the next feature that you select in the layer gets the focus in the same field, so you can tap one river after another and type each name. An empty selection, a change of the layer, and a change of the tool end this. The Attributes panel also has "Show in table", which opens the attribute table of the layer at the first selected row.

If other features of the layer have values in a field, the field has a button at its right end. The button lists the values, each one time and in order, with a mark at the current value. A tap on a value puts it in the field in one undo step, so a town size or a road type keeps one spelling. A field with more than 50 different values has no button. On the iPad, the button opens a menu below the field, or above it if the screen has no room below. The menu shows five rows and scrolls, and a tap outside it closes it. On the desktop, the button opens a menu.

On the iPad, the Attributes panel is a pane of the dock. "Delete selection" in the controls of the Select tool deletes all selected features in one undo step, in each layer. It is off with no selection. On the desktop, the Edit menu has "Delete selection", "Merge…", and "Subtract". The Attributes panel is the Attributes tab of the right dock. Delete and Backspace delete the selection, and Esc clears it.

The Atlas workspace has the same Attributes panel. On the iPad, the Attributes tile of the Panels menu opens it as a pane of the dock, beside the panes of the selection. On the desktop, it is the Attributes tab of the right dock, which shows while features are selected. An edit changes the world, so each map shows it.

## Attribute table

The attribute table shows the features of a vector layer as rows, with a column for each field. On the iPad, the row Features on the page of the layer opens it. In the Atlas workspace, the row Features on the page of a vector layer in the Layers tab of a frame opens it. On the desktop, "Open attribute table" in the context menu of the layer opens it, and so does "Open attribute table" in the Layers tab of a frame. The dock follows a change of the active vector layer. The project does not save the table.

Above the rows are the filter field, with the count of the rows at its right end, and the control "All | Selected". The filter is an expression, and the table shows the rows for which it is true. A filter with an error shows no rows, and the text of the error. With Selected, the table shows only the selected rows that the filter shows. All is the default. A tap on the header of a column sorts by its field, up and then down, and a third tap ends the sort. Text sorts with no regard to case, and an empty value is last in both directions. The table builds its rows again only when the features, the sort, the filter, or the shown selection change. It draws only the rows that show, so a layer of 50,000 features scrolls, sorts, and filters with no delay.

The selection of the table is the selection of the Select tool. A tap on a row selects its feature, and the globe, the flat view, and the map frames show it. With Selected, the table shows the selected rows of its own layer. A change of the selection on the globe scrolls the table to the first selected row of its layer. On the desktop, a click with Command adds a row or removes it, and a click with Shift adds the rows between it and the last selected row. A new feature of the line tool, the polygon tool, or the point tool is the selection.

A tap on a cell of a selected row edits the cell, with the same field and the same check of the value as the card of the selection. If more than one row is selected, the edit sets the field of each selected row. Return or a change of the focus ends the edit, and Esc drops it. The edit is one undo step, and a value that is not a value of the type of the field changes nothing.

On the iPad, the table is the page Attribute table of the layer in the Layers panel, or in the Layers tab of a frame in the Atlas workspace, and Back goes to the page of the layer. In the Atlas workspace, "Show in table" opens the Layers tab of the selected frame, or of the top frame of the page whose map shows the layer. The page fills the pane, and only the rows scroll. While the page shows, the dock is at least 480 points wide if the screen has room. The Attributes pane can show in the dock at the same time. While a cell has the keyboard, the rows scroll as far as they must to keep the cell above the keyboard, and the dock does not move. On a compact screen, the page is in the sheet. The rows scroll in both directions, and the header moves sideways with them, so a drag shows the fields that do not fit. Each row and each header is 44 points high. On the desktop, the table is in a dock below the canvas.

## Reshape

Reshape redraws a part of the outline of a line or a polygon with a stroke of the line tool or the polygon tool. The Reshape switch of the tool turns it on. With Reshape on, a stroke that starts within 12 points of the outline of a feature in the active layer reshapes that feature. The nearest outline wins. A stroke that starts at the end of a line still extends the line, and any other stroke draws a new feature. Reshape needs no selection. Reshape works in the New mode of the polygon tool only.

- On a polygon, the stroke ends within 12 points of the same ring. The ring then has two possible shapes, one with each part of the old ring between the ends of the stroke. The shape with the larger area stays. A stroke that crosses itself or the outline gives the simple rings of the area, as in the polygon tool. A hole stays in the polygon that holds it. A stroke that ends away from the ring changes nothing.
- On a line, a stroke that ends on the line takes the place of the part between its ends. A stroke that ends away from the line takes the place of the rest of the line, toward the end of the line that is nearer to the end of the stroke.

The switch "Shared borders" of the polygon tool is on by default. While it is on, a reshape of a polygon also reshapes each polygon of the same layer that has the full replaced part of the outline on its own outline. That polygon then has the same new vertices, so the border has no gap and no overlap. A hole and the polygon in the hole, such as a lake and its island, change together in the same way. A polygon that has only some of the replaced part does not change. All the changes are one undo step.

The stroke snaps and traces like the other strokes of the tool, but it does not snap to or trace the feature that it reshapes. While the stroke draws, the outline of the feature shows in gray, and the stroke of the polygon tool does not close. The stored vertices of the old outline outside the reshaped part do not change. The parts of a polygon on the two sides of the 180 degree meridian are one outline for the reshape. Each reshape is one undo step, and the feature keeps its attributes.

On the iPad, the controls of the line tool and of the polygon tool have the Reshape button after the Snap button. The Brush panel has the Reshape switch, and for the polygon tool also the switch "Shared borders". On the desktop, the rail has the Reshape cell, and the panel of the tool has the Reshape switch, and for the polygon tool also the switch "Shared borders". "Shared borders" works while Reshape is on. The app keeps both switches with the settings of the tools, and the project does not save them.

## Split

Split cuts lines and polygons along a stroke. One country becomes two, or a road becomes two roads. Split is a tool of the Vector cell for line layers and polygon layers. The stroke splits each feature of the active layer that it crosses from side to side. A selection does not limit the split. The stroke draws as a thin white sketch line, not in the style of the layer.

- A polygon becomes one feature for each area between its outline and the stroke. The parts share the vertices of the cut, so they have no gap and no overlap.
- A line becomes one feature between each two places where the stroke crosses it. A stroke that touches a line and turns back does not cut it.

A stroke that ends inside a polygon, or that does not reach a line, changes nothing. The stroke goes on for 12 points past each end, so an end near an outline crosses it. A cut that leaves a part smaller than 1 square point, or a line shorter than 3 points, joins that part to the part next to it. A part of a feature that the stroke does not cut, for example an island or a hole, goes to the part that holds it, or else to the largest part.

Each part is a new feature with a new UUID and the attributes of the old feature. The parts take the place of the old feature in the draw order. The parts become the selection, so the cut shows at once. A stroke that splits nothing leaves the selection as it is. The cut is on the sphere, so a split is correct across the 180 degree meridian and near a pole. The stroke snaps and traces as the other strokes do, so a split can follow a river or a ridge. Each split is one undo step.

On the iPad, the controls of Split have the Smoothing slider and the Snap button. On the desktop, the rail has Split next to the tool that draws.

## Subtract

Subtract cuts one polygon out of others. For example, a new province cuts its area out of its neighbors, so the borders meet with no overlap. The mode Subtract of the polygon tool cuts the area of a stroke, and this command cuts the area of a polygon.

Subtract is a command of the Select tool. The key feature of the selection cuts, and it does not change. The cut changes each other selected polygon that the key overlaps, in any layer. The polygons can be in one layer. A polygon that is not selected does not change. The new outlines use the vertices of the key, so the two share the border. A polygon that the cut covers goes away, and it leaves the selection. The cut is on the sphere, so it is correct across the 180 degree meridian and around a pole. Each cut is one undo step.

"Subtract" is off unless the key is a polygon and another polygon is selected.

## Merge

Merge joins the selected features of one layer into one feature. Two provinces become one kingdom, or two parts of a river become one river.

- Polygons become one polygon. Polygons that touch or overlap lose the border between them, and polygons that do not touch become parts of one feature.
- Two lines that share an end become one line. A line turns around if it must. Lines that do not share an end become parts of one feature.
- Points become one feature with each point.

Merge asks which feature keeps its attributes. If all the selected features have the same attributes, Merge does not ask, and the largest feature stays. The list names each feature by the label text of the layer, or else as "Feature" and a number. The largest feature is first. The order of a box selection does not show, so the app does not take the first feature. The merged feature keeps the UUID and the place in the draw order of that feature, and it becomes the selection. The merge is on the sphere, so it is correct across the 180 degree meridian and around a pole. Each merge is one undo step.

On the iPad, the list opens at the right of the card, and a touch outside the list closes it. On the desktop, the list is in a window. "Merge…" is off unless two or more features of one layer are selected.

## Vertex

Vertex edits one line or polygon by its vertices. Vertex is a tool of the Vector cell for line layers and polygon layers, and A chooses it on the desktop. A tap on a line or a polygon of the active layer selects it, and its vertices show as handles. A handle is small on the screen, and it takes a touch of 44 points with each pointer. Of two handles in reach, the nearer one wins.

- A drag of a handle moves its vertex. A pen, a finger, and the mouse drag a handle. A finger that starts away from a handle moves the view.
- A drag of a selected handle moves all the selected vertices. Each of them turns on the sphere by the same rotation as the dragged vertex, so the shape keeps its form. Only the dragged vertex snaps. A drag of a handle that is not selected moves that vertex alone.
- A tap on a handle selects its vertex. A tap on an edge adds a vertex there and selects it. A tap on empty ground clears the selected vertices, and a second tap clears the selection.
- A drag of the pen or the mouse that starts away from a handle selects the vertices in a box.
- "Delete vertex" deletes the selected vertices, and so do Delete and Backspace on the desktop. A line keeps two vertices, and a ring keeps three.
- "Smooth vertices" smooths the part of the line or the ring between the selected vertices, with the smoothing of the line tool. On a ring, the part leaves out the longest run of vertices that are not selected. The vertices outside the part do not move.

A moved vertex snaps to the snap targets of its layer. A vertex that snaps to a vertex takes its stored position. A vertex is known by its stored position. A trace copies the vertices of its target, so two polygons that share a border have their vertices at the same positions. With "Move shared vertices" on, a move, an add, or a delete changes each feature of the layer that has a vertex at the same position, so the border has no gap and no overlap. The moving vertex and its edges are then not snap targets. The switch is on by default, and the project does not save it. A move that makes a ring cross itself makes simple rings, as Reshape does.

The edit is on the sphere, so it is correct across the 180 degree meridian and near a pole. Each move, add, delete, and smooth is one undo step.

On the iPad, the controls of Vertex are Snap, "Move shared vertices", "Delete vertex", "Smooth vertices", and the Brush button. The Brush panel has the Smoothing slider and the snap settings. On the desktop, the rail and the panel of the tool have the same controls.

## Attribute schema

The panel of a vector layer lists the fields of the layer, each with its type. "Add field…" opens a page with the name, the type, and the default value of a new field. The name has the keyboard focus, so the on-screen keyboard opens. "Add", or Return in the name, adds the field. A tap on a field opens its page. A swipe to the left on a field shows Rename and Delete. While fields are selected, the header has "Delete fields". A selection of fields clears the selection of rules, and a selection of rules clears the selection of fields. There you change the name, the type, and the default value, and "Delete field" removes the field.

A field name is not blank, and it is not `fid`, `geom`, or `uuid`. No two fields of a layer have the same name, and the check ignores the difference between capital and small letters. A name that breaks these rules has the warning color, and "Add" is off. A default value that is not a value of the type also has the warning color, and "Add" is off.

A new field is null in each feature, and each new feature gets the default value. A change of the type converts each value and the default value. A value that does not convert is null. A new point layer has a `name` text field, and its label text is `name`. A rename of a field changes each expression of the layer that uses the field: the filters and the properties of the rules, the label text, the priority field, and the label classes of the maps and the map styles. Each change of the schema is one undo step, and the project saves at once.

## Snapping and tracing

The vector tools share one snap service. A snap moves a position to the nearest target within the snap distance. A trace makes a freehand stroke follow a target. The targets are the vertices and the edges of the features of vector layers, and the color stops of raster layers that the globe shows in the Bands display. A vertex wins over an edge or a color stop. Of an edge and a color stop, the nearer one wins. Later targets are the ridges and valleys.

Each layer has its own snap targets. These are the layers that a stroke, a point, or a moved vertex in that layer snaps to. For each target layer, the layer keeps the types of target. A vector layer has the types Vertices and Edges, and a raster layer has the type Color stops. A new layer has only itself as a target, with all its types on. An image layer has no targets. A hidden layer is never a target. With no active layer, or with an image layer active, nothing is a target. The project file holds the snap targets of each layer. A change of a target is not an undo step. When a layer is deleted, the other layers keep their other targets.

The snap distance is in points on the screen, from 4 to 32, and the default is 12. It is the same at each zoom. The start and the end of a stroke snap to a target.

When the pen comes within the snap distance of an edge, the stroke locks on and follows the line or the ring of the target. The trace only moves forward along the target, and it can go on past a cut at the 180 degree meridian. When the pen moves more than two times the snap distance away, the stroke is free again. A trace that is shorter than 8 points becomes free stroke again, so a stroke that crosses a line does not follow it.

The traced part goes from the first to the last pen sample within a quarter of the snap distance of the target. It has a copy of each stored vertex of the target, so the two features share the border exactly. The app does not smooth the traced part. Before and after the traced part, the stroke blends from the pen to the target, so it meets the target at the angle of the pen. Each free part has its own smoothing, and its ends stay on the target.

A stroke that starts at the end of a line in the same layer extends that line, and it does not trace that line. A stroke from the end of a line extends it also with Reshape on. The target shows a highlight in the accent color while a stroke snaps or traces. Before a stroke, a pen that hovers or a mouse shows the point where the stroke will start: the end of the line that it extends, or the snapped position.

The target of a color stop is the line where the field of the layer crosses the value of the stop. Each stop between the two ends of the range is a target, with a line or without one, because it is the edge of a step. The target comes from the same smoothed field at the current zoom as the steps and the lines. The app reads the field only near the pen.

A position snaps to the nearest point where the field crosses a stop. A trace walks along the line in steps of half a point, and each step goes back onto the line. The field has no seam, so the trace has no gap at a face edge or at a cube corner. The trace of a color stop has no stored vertices, and the app removes each vertex that is less than 0.1 points from the simpler line.

The line tool, the polygon tool, the point tool, Split, Vertex, and Measure have a Snap cell on the brush card. A tap on the cell turns snapping on and off. A hold of 0.4 seconds opens the Snap panel, and the end of the hold does not change snapping. The Snap panel has the Snapping switch and the snap distance. Below them, the panel has one row for each visible layer that the globe draws, as in the layer list: the icon of the kind, the name, and at the right end toggles for the targets of the active layer. The row of the active layer is first. The other rows follow in the draw order of the globe, from the bottom. A toggle has the accent color while it is on. A line layer and a polygon layer have the toggles Vertices and Edges. A point layer has the toggle Points, which sets the type Vertices. A raster layer has the toggle Color stops. While the raster layer does not show bands, its name and its toggle are dim, and the toggle does not change. A long name ends with an ellipsis. An image layer has no row. With no active layer or with an image layer active, the panel shows the hint "Select a layer to choose snap targets." In the Atlas workspace, the panel has only the Snapping switch, the snap distance, and the hint "In a map frame, Measure snaps to the layers of the map." On the desktop, the menu "Snap options" has the distance and the same rows, each with the name and the targets as check boxes on one line. In the Atlas workspace, it has only the distance.

The service has two parts. A position snap gives the snapped point, the feature, and the stored vertex. A tracer takes the pen samples of a stroke and gives free parts and traced parts. Point placement, vertex editing, and the polygon tool use the same two parts.

## Editing scope

Version 1 draws the shape of the world in the app and leaves color artwork to external tools.

The app has seven editing tools in version 1.

- Heightmap painting on the globe.
- The toolbox, with polygonize and six other operations.
- Freehand lines and polygons on the globe.
- Point placement, with the attributes in the Attributes panel, for cities, landmarks, and other named places.
- An attribute table with sort, filter, and bulk edit.
- Line and polygon editing by vertex and by reshape with a stroke, with snapping and a smooth operation. A stroke also adds an area to a polygon or subtracts an area from polygons, and a stroke splits lines and polygons. The Polygon brush paints polygon area with a round brush. Subtract cuts the key polygon of the selection out of the other selected polygons. Merge joins the selected features of a layer into one feature.
- Label editing on the map: pin, move, select a candidate, exclude.

Photoshop, Illustrator, and similar tools keep color artwork and textures.

A full vector drawing tool set comes after version 1.
