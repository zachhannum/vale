# Data model and file format

A project is one GeoPackage file. Features live in standard GeoPackage tables, and the app keeps its own records in extra tables in the same file.

| Record | Content |
| --- | --- |
| World | Radius, name, display units, seed, wind, rain shadow |
| Source | Name of the imported file, extents, and the pixels of an imported image |
| Raster | Face size, unit, value range, base level, smoothing with its sizes and blend depth, river switch, band line switch, and a copy of the colors and the band names of the style of its layer |
| Raster tile | Raster, level, face, column, row, and the pixels of one tile |
| Image | Width and height in pixels, number of levels, and a copy of the opacity and the blend mode of the style of its layer |
| Image tile | Image, level, column, row, and the RGBA pixels of one tile as a PNG |
| Thumbnail | A small picture of the globe, for the list of projects |
| Symbol | A point symbol that the user adds: a unique name and the text of an SVG file. The symbols are in the order of addition, and they are not in the undo log. |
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

The layer records are in storage order. The first layer is at the bottom. The globe, the flat view, and the map frames draw the layers in this order.

The shape of a map frame is a list of rings in millimeters from the top-left corner of the page. The first ring is the outer ring, and the other rings are holes. The frames and the furniture of a page are in draw order. The scale of a frame is a ratio 1:N on the standard lines of the projection. The projection uses the radius of the world, so the ratio is true for any radius. The rotation is in degrees clockwise.

QGIS opens the feature tables directly and ignores the extra tables. The extra tables have the prefix `vale_`. Each one has a row in `gpkg_contents` with the data type `vale`, and QGIS lists only the data types that it knows. That gives interchange with no export step. The topography polygons are feature tables, so QGIS reads them too. A raster layer is not a standard table, and the app exports it as an equirectangular GeoTIFF. By default, the image is four times the face size wide and two times the face size tall, and its levels have the value range of the layer. The form "Export layer" sets another region, size, and value range. A smaller image has the mean of the pixels of the full image that each pixel covers. A larger image samples the heightmap at each pixel. A value outside the range of the export gets the nearest end of the range. The samples are the 16-bit levels. The file gives the offset and the scale that turn a level into a value in the unit of the layer. The CRS is the sphere of the world, the same as in the feature tables.

Each feature has a UUID in addition to the integer row ID. The UUID never changes, so overrides and styles survive an edit or a new projection. The UUID is a text column of the feature table.

The world is a row in `gpkg_spatial_ref_sys`: a geographic coordinate system on a sphere of the world radius. Each feature table uses it. Each attribute field is one column. Its type is text, whole number, decimal number, or true or false, and the column type is TEXT, INTEGER, DOUBLE, or BOOLEAN. The default value of a field is the DEFAULT of its column. Each value is null or a value of the type of its field. An imported field with values of more than one type is a text field.

The display units of the world are a text column of the world table, with the value `metric` or `imperial`.

The file has a format version for the extra tables, in the table `vale_meta`. The store has one migration step for each version. When the app opens an older file, it runs the later steps in one transaction. The app does not open a file with a newer version.

The key of a raster tile is the raster, the level, the face, the column, and the row. The face is a number from 0 to 5. The column and the row count tiles of 256 pixels from the corner of the face. Level 0 has the face size of the raster, and the level is always 0 in version 1. A higher level is for finer tiles in a region, which come after version 1. The level field lets those tiles arrive with no change of the file format.

The base level of a raster is the pixel of each place that has no tile. A tile holds 256 by 256 pixels. A tile at the far side of a face can go past the face, and those pixels have the base level.

The pixels of a tile are one compressed blob, and the compression loses nothing. The first byte of the blob gives the codec. Codec 1 takes the difference of each pixel from the pixel to its left. It then compresses the low bytes and the high bytes of the differences with deflate.

A save writes the tiles that changed and removes the tiles that have no pixels now. The tiles and the Raster record go to the file in one transaction. If a raster gets a new face size, the save removes its old tiles.

The save after a stroke runs on a thread of its own, so the UI does not wait for it. An undo and a redo also run on that thread, after the save that runs. The undo and redo buttons are off until the result arrives, and the pen does not paint or draw. A write-back of the working copy waits for the save and the undo that run. If the save fails, the next save writes its tiles again, and the undo does not run.

The tiles of an image never change after the import, and they are not in the undo log. The import writes them while it runs, and the new layer and its Image record are one undo step after that. An undo step that holds an Image record keeps its tiles. When the file opens, when the undo log is emptied, and when an undo step goes, the store removes the tiles of each image that no record holds.

Overrides belong to a map frame and not to the feature. A label that you move in one frame stays where the engine put it in each other frame, also in another frame of the same map.

Each edit is one SQLite transaction with an entry in an undo log table. Undo and redo then work across sessions, and a crash cannot leave a half-written project.

The log is three tables. A step is one edit. A step holds an image of each record and each raster tile that the edit changed, from before the edit. A record is the world, one raster, one vector layer with its features, the atlas, or the collections. An image is one compressed blob. The image is empty if the record or the tile was not there. An undo swaps each image of the step with the record or the tile in the file, in one transaction. The step then holds the images from after the edit, and a redo swaps them back. A new edit removes the redo steps. An undo does not put back the next ID of a layer, of a raster, or of a collection, so an ID is not used again. The collections record holds each collection with its layers in order, the checked collections of the globe in their stacking order, and the stack of each map.

A step also holds the selection from before the edit and the selection from after it. The selection is the selected features with the key feature, and the selected frame or item of the atlas. An undo selects the selection from before, and a redo selects the selection from after. A restored selection leaves out each feature, frame, or item that is not there, and a frame or an item that is not on the open page. A restored selection that is not the entered frame of the Select tool exits that frame. A change of the selection alone is not an edit, so it makes no step. A step from a file of format version 35 or older has no selection, and its undo does not change the selection. The vertex selections are not in a step.

The log has a size limit, which is 256 MB of images. If the log goes over the limit, the oldest undo steps go first. A step that is larger than the limit goes at once.

The project file holds all the data of the project. The app does not edit the file in place. When you open a project, the app copies the file into its private storage and edits that working copy. Each edit is on disk in the working copy a short time after the edit ends.

The app saves with no action from you. It writes the working copy back as one whole file, in one atomic step. It does this when you close the project, when the app goes to the background, 15 seconds after the last change, and at most two minutes after the first change. The app also has a Save command, because people expect one. The command writes the working copy back at once. A small mark shows the state of the save. The mark turns during a save, and it is a tick when the file holds each change. On Apple platforms, the write uses file coordination. A sync service such as iCloud Drive then sees only complete files.

If the app stops before it writes back, the working copy keeps each edit, and the app writes it back at the next start.

To move a project between devices, you move or sync the file. The app does not merge. If two devices change the same project, the app keeps both versions, and you pick one.

On iPad, the app keeps each project in one of two folders. The local folder is the Documents folder of the app, and the Files app shows it as "On My iPad > Vale". The iCloud folder is the Documents folder of the iCloud container of the app. The Files app and the Finder show it as "iCloud Drive > Vale". The app owns both folders, so it needs no saved permission to open them again. If the device has no iCloud account, or the build has no iCloud entitlement, the app has the local folder only. The recent list and the working copies are in the Application Support folder of the app, which the Files app does not show.

The app declares the GeoPackage file type to iPadOS, so the Files app opens a project in Vale. A project in one of the two folders opens in place. For a project in another place, the app copies the file into the local folder and opens the copy.

The versions of a project come in two ways. If two devices save the same project while they are offline, iCloud Drive keeps each version, and the start screen asks which one stays. While a project is open, the app looks at its file every two seconds. If another device changed the file and the open project has no unsaved change, the world opens again from the file, at the same view. If the open project has unsaved changes, the dialog "World changed on another device" asks which version stays, and the changes wait. "Use other version" drops the changes on this device. "Keep both" writes them to a new file beside the file, with " conflict" after the name, and the project continues in that file. If the app goes to the background before an answer, the changes go to that new file.

The form "Export layer" writes a raster layer to an equirectangular image in one of these formats: a GeoTIFF of 16-bit levels or of 32-bit float values, a 16-bit or 8-bit grayscale PNG, or a RAW file of 16-bit levels. Only a GeoTIFF has a georeference. The region is the whole world, the current view, or custom bounds in degrees. The size is the native size of the region, a scale of it, or a width and a height, and a preset sets the width. The values of the lowest and the highest level are the range of the layer, the range of the data in the region, or a custom range. A preview at the top of the form shows the image, with the pixels below the range in the accent color and the pixels above it in the warning color. The details give the image size, the pixel size, the file size, the level step, and the share of the pixels that the range clips. The session keeps the settings of each layer. A worker thread writes the file, and the form shows the progress and the button "Cancel export". A canceled export removes the file. You can paint while the export runs, and the file holds the layer at the time that the export started.

A project in iCloud Drive that is not on the device shows the name of its file and no picture, and a tap downloads it and then opens it. A project in iCloud Drive opens only at its current version. If the device has an older version, the app downloads the current version first. This is also true for the project of the last run, the menu of the worlds, and a file from the Files app. While the app waits, the screen shows "Downloading" and the name, with "Cancel". If the device has an older version, the screen also has "Open this copy", which opens that version with no connection. While a download runs, the app reads the folders again each second. If a project has more than one version, its card shows the count, and a tap opens a dialog with one button for each version. The version of that button stays, and the other versions go away. On iPad, the system gives the iCloud folder on a worker thread, each time the app comes to the front. On macOS, the app uses the folder "iCloud Drive > Vale" as a second projects folder if the Mac has it.

The file `resume.txt` holds the path of the open project and its view. The file is in the projects folder, and on iPad it is in the Application Support folder. The view is the workspace, the view switch, the place and the zoom of the globe and of the flat view, the projection of the flat view, and the open page of the atlas. While the view changes, the app writes the file one time in a second at most. If the file of the last project is not there, the app opens on the start screen. The store reads the name and the picture of a project with no read of its features. The CPU makes the picture from the heightmap, 256 pixels wide, when the project closes and after each stroke. The picture is not an undo step. The date of a project on the start screen is the UTC date of the last change of the file. A rename is one undo step of the project. The name of a copy is the name of its source with " copy".

The app saves an edit to the working copy a short time after the change. When a stroke or an import ends, the app saves at once, so each of them is one undo step. While you hold a control, the save waits, so one drag is one undo step. The save of a stroke waits until the texels of the stroke are back from the GPU. Before another layer becomes the active raster layer, the app ends the stroke or the import and saves it. On iPad, the app saves each change that waits when it stops being active, and again when it goes to the background. A stroke that still waits for its texels at that time, or when the app closes, is not in the file.

The save mark turns while a change waits, and for 0.9 seconds after a save. After that it is a tick. After a save that failed, it is a warning sign. In the desktop layout, the mark is next to the File menu. In the iPad layout, the mark is at the bottom-right corner of the Worlds button, and in the compact layout, at the corner of the workspace menu button. There, the mark has no tick. It shows only while it turns and after a save that failed. After a save that failed, a banner at the top center, below the top row, says "Could not save. Changes are kept and saved again." It stays until a save succeeds.

The thumbnail blends the visible raster layers and the shapes of the visible vector layers in the draw order, with no symbols.
