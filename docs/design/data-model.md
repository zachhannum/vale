# Data model and file format

A project is one GeoPackage file. Features live in standard GeoPackage tables, and the app keeps its own records in extra tables in the same file.

| Record | Content |
| --- | --- |
| World | Radius, name, display units, seed, wind, rain shadow |
| Source | Name of the imported file, extents, and the pixels of an imported image |
| Raster | Face size, unit, value range, base level, smoothing with its sizes and blend depth, river switch, band line switch, a copy of the colors and the band names of the style of its layer, and the size of a rock cell and the types of rock as JSON if the rock layers are on |
| Raster tile | Raster, level, face, column, row, and the pixels of one tile |
| Rock tile | Raster, face, column, row, and the rock cells of one tile |
| Image | Width and height in pixels, number of levels, and a copy of the opacity and the blend mode of the style of its layer |
| Image tile | Image, level, column, row, and the RGBA pixels of one tile as a PNG |
| Thumbnail | A small picture of the globe, for the list of projects |
| Symbol | A point symbol that the user adds: a unique name and the text of an SVG file. The symbols are in the order of addition, and they are not in the undo log. |
| Rock set | A set of rock layers that the user adds: a stable ID, a unique name, and the thickness and the hardness of each layer. The sets are JSON in the key `rock_sets` of the table `vale_meta`, in the order of the list, and they are not in the undo log. |
| Layer | Name, type (raster, image, points, lines, or polygons), visibility, attribute schema (fields with a name, a type, and a default value), link to a source, to a raster, to an image, or to an in-app table |
| Feature | Geometry in longitude and latitude, attributes, a stable ID |
| Collection | A unique name and its layers in order, from the bottom to the top. The collections are in the order of creation, and World is first. The project also keeps the checked collections of the globe in their stacking order, and each map keeps its stack of collections. |
| Style | Ordered rules of one layer, stored as JSON. The style of a vector layer also holds its opacity and its blend mode. The style of a raster layer holds its colors: the color stops with their lines, the band colors, the display, the opacity, and the blend mode. |
| Label class | Name, layer, text expression, filter, font family, weight, italic, size, case, letter spacing, color, halo color and width, placement, priority, fallbacks. The map holds its classes as JSON for each layer. |
| Map | Name, projection preset and center, map style, the layers that are off or on in the map, layer styles, label classes |
| Map style | Name, the layers that are off, layer styles, label classes |
| Page | Name, page size in millimeters, units of the page size, paper color, page template, furniture |
| Map frame | Page, map, shape on the page, center, scale, rotation, fill, neatline, world outline, border, reference grid, graticule, frame break |
| Furniture | Page, kind (text, legend, scale bar, north arrow, or color key), rectangle on the page, link to a map frame of the page, and the properties of the kind as JSON. A legend keeps a changed name or a hidden flag for each entry, keyed by layer and rule. A color key keeps a changed name or a hidden flag for each band, keyed by the name of the band, or by the value of its lower edge for a band with no name. |
| Override | One manual change, keyed by map frame, feature ID, and label class |
| Layout grid | Switch, spacing in millimeters, color. One grid for all pages of the atlas. |
| Page template | Page size, margins, positions of the furniture |
| Atlas | Ordered list of pages |

## Stored values

- The layer records are in draw order, from the bottom.
- The shape of a map frame is a list of rings in millimeters from the top-left corner of the page. The first ring is the outer ring, and the others are holes. The frames and the furniture of a page are in draw order.
- The scale of a frame is a ratio 1:N on the standard lines of the projection, true for any radius. The rotation is in degrees clockwise.
- Each feature has a UUID text column beside the integer row ID. The UUID never changes, so overrides and styles survive an edit or a new projection.
- Overrides belong to a map frame and not to the feature.
- The world is a row in `gpkg_spatial_ref_sys`: a geographic coordinate system on a sphere of the world radius. Each feature table uses it.
- Each attribute field is one column of type TEXT, INTEGER, DOUBLE, or BOOLEAN, with the default value as its DEFAULT. A value is null or of the type of its field. An imported field with mixed types is a text field.

## QGIS interchange

QGIS opens the feature tables directly, with no export step. The extra tables have the prefix `vale_` and the data type `vale` in `gpkg_contents`, so QGIS ignores them. A raster layer is not a standard table, and "Export layer" writes it as an image.

## Format version

The key `format` of the table `vale_meta` holds the format of the file. The first format is 1. Each change to the schema on `main` adds one migration step and increments the format. Step N changes a file of format N to format N + 1.

Before the store migrates a file of an older format, it copies the file to `<name> (format N).<extension>` in the same folder, with the old format as N. If the copy fails, no step runs. All the steps run in one transaction, so a step that fails leaves the file as it was.

The app does not open a file of a newer format, and it does not change the file. The development builds before format 1 wrote the key `format_version`, with formats 1 to 47. The app does not open such a file, and it tells you that the file is from a development build.

Each format has a fixture project in `crates/vale-store/tests/fixtures`: a small file with data in each `vale_` table. A test migrates each fixture and compares its schema with the schema of a new file. A fixture does not change after its format is on `main`.

## Raster tiles

A raster tile holds 256 by 256 pixels. Its key is the raster, the level, the face (0 to 5), and the column and the row from the corner of the face. The level is always 0. A place with no tile has the base level of the raster.

The pixels of a tile are one lossless blob, and the first byte gives the codec. Codec 1 stores the difference of each pixel from its left neighbor, with the low and the high bytes deflated apart.

A save writes the changed tiles with the Raster record in one transaction. A new face size removes the old tiles.

A rock tile holds the rock cells of the ground of one raster tile, and it has the same face, column, and row. It holds 256, 128, or 64 cells on a side, for a rock cell of 1, 2, or 4 pixels. A place with no rock tile has plain rock. A new size of a rock cell removes the old rock tiles, and so does a layer with the rock off. A tile can have rock with no pixels, or pixels with no rock.

The blob of a rock tile has these parts, with the low byte first in each number:

| Bytes | Content |
| --- | --- |
| 0 | The codec, which is 2 |
| 1 | The side of a rock cell in pixels |
| 2 to 5 | The number of layers in the tile |
| 6 and later | The data, compressed with raw deflate |

The data has four parts in this order: the number of layers of each cell, row by row, the type of each layer, the low byte of each thickness, and the high byte of each thickness. The layers are in the order of the cells, from the top down. The types of rock in the Raster record are a list with the number and the hardness of each type.

The tiles of an image never change after the import, and they are not in the undo log. The store removes the tiles of each image that no record and no undo step holds.

## Undo log

Each edit is one SQLite transaction with an entry in an undo log table. Undo and redo work across sessions, and a crash cannot leave a half-written project.

The log is four tables: the steps, and the images of the records, of the raster tiles, and of the rock tiles. A step is one edit. A step holds an image (one compressed blob) of each record, each raster tile, and each rock tile that the edit changed, from before the edit. A record is the world, one raster, one vector layer with its features, the atlas, or the collections. The image is empty if the record or the tile was not there. The image of a raster record starts with a marker and a version, and an image of format 1 starts with the raster ID.

- An undo swaps each image of the step with the record or the tile in the file, in one transaction. The step then holds the images from after the edit, and a redo swaps them back.
- A new edit removes the redo steps.
- An undo does not put back the next ID of a layer, a raster, or a collection, so an ID is not used again.
- A step also holds the selection (features with the key feature, and the atlas frame or item) from before and after the edit, and undo and redo restore it. A change of the selection alone makes no step. Vertex selections are not in a step.
- The log has a limit of 256 MB of images, and the oldest steps go first.

One stroke, one import, one drag of a control, and one rename are each one undo step.

## Saves and the working copy

The app edits a project in a plain folder in place. For a project in an iCloud Drive folder, the app copies the file into its private storage and edits that working copy. Each edit is in the file or the working copy a short time after it ends.

The open project is in memory. A save that changes the world, a raster record, or a layer writes all the vector layers again, and it writes only the raster tiles and the rock tiles that changed. In memory, a feature ID is the index of the feature in its layer, and the UUID is its lasting identity.

The app writes the working copy back as one whole file, in one atomic step, with no action from you: on close, when the app goes to the background, and a short time after a change. The Save command writes it back at once. On Apple platforms, the write uses file coordination, so iCloud Drive sees only complete files. If the app stops before it writes back, the app writes the working copy back at the next start.

A save mark turns during a save, is a tick when the file holds each change, and is a warning sign after a failed save. A failed save also shows the banner "Could not save. Changes are kept and saved again."

The app does not merge. If two devices change the same project, the app keeps both versions, and you pick one.

## iCloud Drive

On iPad, the app keeps each project in one of two folders, and the app owns both.

- The local folder is the Documents folder of the app. The Files app shows it as "On My iPad > Vale".
- The iCloud folder is the Documents folder of the iCloud container of the app. The Files app and the Finder show it as "iCloud Drive > Vale".

With no iCloud account or no iCloud entitlement, the app has the local folder only. The recent list and the working copies are in the Application Support folder. On macOS, "iCloud Drive > Vale" is a second projects folder if the Mac has it.

The app declares the GeoPackage file type, so the Files app opens a project in Vale. A project in one of the two folders opens in place. A project in another place is copied into the local folder.

A project in iCloud Drive opens only at its current version, and the app downloads it first if needed. The wait screen shows "Downloading" with "Cancel", and "Open this copy" if the device has an older version.

Versions conflict in two ways.

- Two devices save the same project offline. iCloud Drive keeps each version. The card of the project shows the count, and a dialog picks the version that stays.
- Another device changes the file of the open project. With no unsaved change, the world opens again from the file. Otherwise the dialog "World changed on another device" asks which version stays. "Use other version" drops the local changes. "Keep both" writes them to a new file with " conflict" after the name, and the project continues there. If the app goes to the background before an answer, "Keep both" applies.

## Resume file and thumbnail

The file `resume.txt` holds the path of the open project and its view: the workspace, the globe and flat view positions, the projection of the flat view, and the open page. It is in the projects folder, and on iPad in the Application Support folder.

The thumbnail blends the visible layers with no symbols. The store reads the name and the thumbnail with no read of the features.

## Export layer

The form "Export layer" writes a raster layer to an image.

- Image: the levels in grayscale, or the colors of the layer.
- Format: for the levels, a GeoTIFF of 16-bit levels or 32-bit floats, a 16-bit or 8-bit grayscale PNG, or a RAW file of 16-bit levels. For the colors, a GeoTIFF or a PNG with 8 bits for each of red, green, blue, and alpha.
- Region: the whole world, the current view, or custom bounds in degrees.
- Projection: each preset of the map frames, with its center, its standard parallels, and its oblique aspect. The default is equirectangular. In a projection, the image is the smallest rectangle that holds the region.
- Size: the native size, a scale of it, or a width and a height. The native world image in the equirectangular projection is four face sizes wide and two tall. In another projection, a native pixel is as wide as a pixel of that image at the equator.
- Resolution: for the colors, the dots per inch. It sets the width of the lines and the detail of the hillshade.
- Range: for the levels, the range of the layer, of the data in the region, or a custom range. A value outside the range gets the nearest end.

Only a GeoTIFF has a georeference, on the sphere of the world. GeoTIFF cannot describe an oblique aspect, so a file in an oblique projection has no coordinate system, and the form shows a warning.

A place outside the map has no value. It is transparent in colors, "not a number" in a file of floats, and level 0 in a file of levels. A 16-bit GeoTIFF in a projection declares level 0 as the value for no data, and its lowest value has level 1.

The GPU draws the image in colors as it draws a map frame, with the bands, the band lines, the hillshade, and the smoothing of the layer. The image is opaque, and it has no rivers and no graticule. The GPU draws one tile at a time, and the memory holds a few bands of rows.

A worker thread writes the file, and "Cancel export" removes it. A file of levels holds the layer at the start of the export. If the layer changes during an export in colors, the export stops with an error.
