# Import

An import copies the file into the project, and the project stores the extents with the copy. The project then opens complete on each device.

An imported file is a layer. You add it from the Layers panel. The panel of the layer has three ways to set extents.

- Full globe. This is the default: longitude -180 to 180 and latitude -90 to 90.
- Four numbers: the west, east, south, and north edges.
- Two control points. You click two known places and type their coordinates.

If a full-globe file is not twice as wide as it is tall, the panel shows a warning. A wrong aspect ratio is the most common import error.

An imported vector layer goes above the layers of its kind, with polygons below lines and lines below points.

## Heightmaps

An import of a heightmap copies an equirectangular 16-bit PNG or TIFF into the cube map of a height layer. "Heightmap…" in the menu of the new layers asks for the file, and then makes a height layer with the name of the file and the range -6,000 m to 6,000 m. "Import heightmap…" in the panel of a height layer replaces its heightmap. After you pick the file, the image comes in at once, and the panel of the layer shows the page "Fit heightmap".

The fit maps the greys of the image to elevations. It has two parts:

- The input, in the section "Image". A slider shows the histogram of the image, from black to white. It has three handles: Black, Sea level, and White. Black and White show the elevation of the darkest and the brightest grey, and a drag changes it. Sea level shows the grey at 0 m, and a drag moves it along the greys. Each has a field that you can type in.
- The output, in the section "Layer": the Lowest and the Highest elevation of the layer.

The fit is a straight line on each side of sea level: from black to the sea level grey, and from the sea level grey to white. An elevation outside the range of the layer clips to the range, and the slider shows the clipped greys in the warning color.

The first guess comes from the histogram. If the darkest grey is a tall spike, which is a flat ocean, that grey is sea level at 0 m, and white is 6,000 m. Else black is -6,000 m, mid grey is sea level, and white is 6,000 m. The switch "Pick sea level" makes the grey under the next tap on the globe sea level.

While the fit is open, the tiles keep the levels of the image, and the shader of the globe applies the fit. The globe shows the result with the color ramp and the hillshade of the layer, and you can turn and zoom it. You cannot paint, undo, or redo. "Done" writes the mapped levels and the range into the layer. The import, the fit, and the range are one undo step, unless the replaced tiles are larger than the undo limit. "Cancel" and the back button put the old heightmap back, or remove the new layer, and leave the undo and redo steps as they are. A save that closes the world cancels the fit.

The labels of the menu name the kind of the layer: "Heightmap…" and "Reference image…". The UI calls an image layer a reference image, because you cannot paint on it.

The form of a new raster layer can take its levels from an image file, for each kind of raster layer. The form maps the darkest and the brightest level of the image to two values in the layer.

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
