# Import

An import copies the file into the project, and the project stores the extents with the copy. The project then opens complete on each device.

An imported file is a layer. You add it from the Layers panel. The panel of the layer has three ways to set extents.

- Full globe. This is the default: longitude -180 to 180 and latitude -90 to 90.
- Four numbers: the west, east, south, and north edges.
- Two control points. You click two known places and type their coordinates.

If a full-globe file is not twice as wide as it is tall, the panel shows a warning. A wrong aspect ratio is the most common import error.

An imported vector layer goes above the layers of its kind, with polygons below lines and lines below points.

## Heightmaps

An import of a heightmap copies an equirectangular 16-bit PNG or TIFF into the cube map of a height layer. The import is one card with two steps, and each way in uses it:

- "Heightmap…" in the menu of the new layers, a file that you drop on the window, and "Choose image…" in the form of a new raster layer with the kind Height start at step 1.
- "Import heightmap…" in the panel of a height layer starts at step 2, and the fit replaces the heightmap of that layer.

Step 1 is the form of a new raster layer, with the image of the file and the name of the file. It has the face size, the collection, and the Lowest and the Highest elevation of the layer. A height layer from an image has no rows for the darkest and the brightest level, because the fit sets them. Below the row of the image, a 2:1 preview shows the whole image in the colors of the default height ramp, with the first guess and the range of the form. The line below it gives the elevations of the darkest and the brightest pixel. The preview and the line change when Lowest or Highest change. During the read of the image, the space of the preview is empty. The row "Adjust heightmap…" is below the preview. It makes the layer, starts the read of the image, and shows step 2 at once. "Add" makes the layer and reads the image with no step 2. When the read ends, the layer gets the levels of the first guess, as if you tapped "Done". While another fit is open, "Add" and "Adjust heightmap…" are off, and the form shows "Finish the open fit first."

Step 2 is the panel "Fit heightmap". In the iPad layout, it opens in a new pane of the dock, and on a compact screen it is the panel of the sheet. It has the gestures of the other panels: a swipe on its header hides the dock, and the tab at the edge brings it back. On a compact screen, the sheet goes down and comes up again. The fit stays open while the panel is away, and the globe turns and zooms. The panel is in the dock only while the fit is open, and `panels.txt` does not keep it. The desktop layout shows step 2 in a card at the side of the globe. Until the read ends, a progress bar is in the place of the histogram, and the controls are off. The back button of the title row goes back to step 1 with its values, and the layer goes. "Cancel", the close button of the sheet, and "Close" in the menu of the tab end the import: the new layer goes, or the old heightmap comes back.

The fit maps the greys of the image to elevations, as a Levels tool does:

- The slider is the slider of the app with three handles: Black, Sea level, and White. They keep their order. A press moves the nearest handle. The drag has the fine scrub and the bubble of the other sliders. The axis is the grey of the image.
- The track has the colors of the default ramp of a height layer, stretched to the range of the fit: each grey has the color of the elevation that it gets. The histogram is above the track, on a square root scale, and each column has the color of its grey. A line goes from each handle up through the histogram.
- The greys below Black and above White get the elevation of Black and of White. They are flat, and they are dim on the histogram and on the track.
- Steppers below the slider set the elevation of Black, from the lowest elevation of the layer to 0 m, the grey of sea level in percent, and the elevation of White, from 0 m to the highest elevation. The eyedropper button at the end of the Sea level row makes the grey under the next tap on the globe sea level. In the iPad layout, the dock and the sheet go away until the tap, and a bar at the top shows "Tap the globe at sea level." with "Cancel".
- A line below the slider gives the elevation of the darkest and of the brightest grey of the image with the fit, for example "Heightmap from -3200 m to 5800 m". It changes with the handles, the steppers, and the range.
- The steppers "Lowest" and "Highest" set the range of the layer. An invalid range shows its error below them, and Done is off.

The fit is a straight line on each side of sea level: from Black to the sea level grey, and from the sea level grey to White. The elevations always stay inside the range of the layer.

The first guess comes from the histogram. If the darkest grey is a tall spike, which is a flat ocean, that grey is Black and sea level at 0 m, and White is the highest elevation of the range. Else Black is the lowest elevation of the range, mid grey is sea level, and White is the highest elevation. In the fit, an elevation of Black or White at an end of the range follows that end when Lowest or Highest changes.

While the fit is open, the tiles keep the greys of the image, and the shader of the globe applies the fit. The globe shows the result with the hillshade of the layer and the default ramp of a height layer, stretched to the range of the fit, and you can turn and zoom it. After "Done", a layer that had a heightmap keeps its own stops, moved to the new range. A cancel puts back its stops. You cannot paint, undo, or redo. "Done" writes the mapped levels and the range into the layer, and the layer is selected. The import, the fit, and the range are one undo step, unless the replaced tiles are larger than the undo limit. A cancel leaves the undo and redo steps as they are. A save that closes the world cancels the fit.

The plain layout shows the values of step 2 in a window.

The labels of the menu name the kind of the layer: "Heightmap…" and "Reference image…". The UI calls an image layer a reference image, because you cannot paint on it.

The form of a new raster layer can take its levels from an image file, for each kind of raster layer. For a layer that is not a height layer, the form maps the darkest and the brightest level of the image to two values in the layer. A height layer goes through the fit.

## Image layers

An image layer keeps the colors and the transparency of an image file, for example a drawing of the plate boundaries from another tool. Each pixel is RGBA, not a value. The source is an equirectangular PNG, TIFF, or flattened PSD file, with full-globe extents.

- A PSD file gives its composite image. Photoshop mixes the transparent parts of the composite with white, and the app removes that white.
- The file holds the image at the full size and at each half size.
- An image layer is in the one draw order. The opacity and the blend mode of the layer apply on top of the alpha of each pixel.
- An image layer has no color stops and no value range, and you cannot paint on it.
- If the image has no alpha channel or is not twice as wide as it is tall, the panel shows a warning.

## Resolution

A reprojected raster loses sharpness. The source needs at least as many pixels per kilometer as the output, and a world raster is often too coarse for a regional map.

The app has two answers. A regional source with partial extents draws over the world source inside its area. Coastlines, borders, and rivers are vector layers, which stay sharp at any scale.
