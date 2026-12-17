# Import

An import copies the file into the project, and the project stores the extents with the copy. The project then opens complete on each device.

An imported file is a layer. You add it from the Layers panel, and the panel of the layer has three ways to set extents.

- Full globe. This is the default, and it maps the file to longitude -180 to 180 and latitude -90 to 90.
- Four numbers. You type the west, east, south, and north edges.
- Two control points. You click two known places and type their coordinates.

If a full-globe file is not twice as wide as it is tall, the panel shows a warning. A wrong aspect ratio is the most common import error.

The form of a new raster layer can take its levels from an image file, for each kind of raster layer. The form maps the darkest level and the brightest level of the image to two values in the layer.

An image layer keeps the colors and the transparency of an image file. Each pixel holds red, green, blue, and alpha (the opacity of the pixel), and not a value. An example is a drawing of the plate boundaries that you make in another tool. The source is an equirectangular PNG, TIFF, or flattened PSD file, and the extents are the full globe. A PSD file gives its composite image, which has an alpha channel only if the file has no Background layer and was saved with "Maximize compatibility". Photoshop mixes the transparent parts of the composite with white, and the app removes that white. The app reads the file in strips of 256 rows and writes tiles of 256 pixels, so an image of 16,384 by 8,192 pixels loads with a small amount of memory. The file holds the image at the full size and at each half size, down to a width of 256 pixels. The globe draws the first of those levels that is at most four times the display face size wide, which is 8,192 pixels for a face of 2,048 pixels. An image layer is in the one draw order, and a pixel with an alpha of 0 shows the layers below it. The opacity and the blend mode of the layer apply on top of the alpha of each pixel. An image layer has no color stops and no value range, and you cannot paint on it. If the image has no alpha channel or is not twice as wide as it is tall, the panel shows a warning.

When the app reprojects a raster, the raster loses sharpness, so resolution matters. The rule is that the source needs at least as many pixels per kilometer as the output.

A worked example shows the size of the problem. An Earth-size world at 16,384 by 8,192 pixels has 2.4 km per pixel at the equator. A 2,000 km regional map at 3,000 pixels wide needs 0.67 km per pixel. The world raster is 3.7 times too coarse for that map.

The app has two answers. A regional source with partial extents draws over the world source inside its area. For coastlines, borders, and rivers, use vector layers, because those stay sharp at any scale.

An import of a heightmap copies an equirectangular PNG or TIFF image with 16-bit depth into a height layer. Level 0 of the image is the lowest elevation of the layer, and level 65,535 is its highest elevation. A worker thread reads the file and makes the six faces. The import is one undo step. If the tiles that the import replaces are larger than the undo limit, the import has no undo step. After an import, each tile of the layer holds memory, which is 805 MB at faces of 8,192 pixels.

An imported vector layer goes above the layers of its kind, with polygons below lines and lines below points. The import of a heightmap makes a height layer with the name "Height" if the world has none.

You can import an equirectangular heightmap that you painted before. The app copies it into the cube map.
