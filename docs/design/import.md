# Import

An import copies the file into the project, and the project stores the extents with the copy. The project then opens complete on each device.

An imported file is a layer. You add it from the Layers panel. The panel of the layer has three ways to set extents.

- Full globe. This is the default: longitude -180 to 180 and latitude -90 to 90.
- Four numbers: the west, east, south, and north edges.
- Two control points. You click two known places and type their coordinates.

If a full-globe file is not twice as wide as it is tall, the panel shows a warning. A wrong aspect ratio is the most common import error.

An imported vector layer goes above the layers of its kind, with polygons below lines and lines below points.

## Heightmaps

An import of a heightmap copies an equirectangular 16-bit PNG or TIFF into the cube map of a height layer. Level 0 is the lowest elevation of the layer, and level 65,535 is its highest. "Heightmap…" in the menu of the new layers adds a height layer named "Height", with a number if the name is taken. "Import heightmap…" in the panel of a height layer replaces its heightmap. The import is one undo step, unless the replaced tiles are larger than the undo limit.

The labels of the menu name the kind of the layer: "Heightmap…" and "Reference image…". The UI calls an image layer a reference image, because you cannot paint on it. Only a height layer takes the terrain brushes, so the app leads a heightmap to a height layer in two places.

- If each pixel of an image from "Reference image…" that is not fully transparent is grey, a dialog offers "Import as heightmap" and "Import as reference image". The heightmap import reads a PNG or TIFF file again at its full depth, and it reads a PSD file from the 8-bit tiles of the image.
- If an image layer is selected, a tap on a brush cell opens a popover with "Terrain brushes paint only a height layer." and "Convert to height layer". The panel of an image layer has the same button.

The form of a new raster layer can take its levels from an image file, for each kind of raster layer. The form maps the darkest and the brightest level of the image to two values in the layer.

## Image layers

An image layer keeps the colors and the transparency of an image file, for example a drawing of the plate boundaries from another tool. Each pixel is RGBA, not a value. The source is an equirectangular PNG, TIFF, or flattened PSD file, with full-globe extents.

- A PSD file gives its composite image. Photoshop mixes the transparent parts of the composite with white, and the app removes that white.
- The file holds the image at the full size and at each half size.
- An image layer is in the one draw order. The opacity and the blend mode of the layer apply on top of the alpha of each pixel.
- An image layer has no color stops and no value range, and you cannot paint on it.
- "Convert to height layer" replaces an image layer with a height layer, as one undo step. The height layer takes the name, the place in the draw order, and the collections of the image layer. The Rec. 709 luma of each pixel of the full size is its level, and the alpha does not count.
- If the image has no alpha channel or is not twice as wide as it is tall, the panel shows a warning.

## Resolution

A reprojected raster loses sharpness. The source needs at least as many pixels per kilometer as the output, and a world raster is often too coarse for a regional map.

The app has two answers. A regional source with partial extents draws over the world source inside its area. Coastlines, borders, and rivers are vector layers, which stay sharp at any scale.
