# Vale: Design Document

## Summary

Vale is an app for drawing fictional worlds and making maps of them, for desktop, iPad, and iPhone. You draw the world on a globe, and Vale makes projected, styled, and labeled maps of it. One world dataset is the source of truth, and each map is a view of that dataset.

You paint a heightmap (a greyscale image where brightness is elevation), and maps draw it as elevation bands.

Vale has four differentiators.

- Terrain brushes. One stroke makes a whole landform with the look of nature, for example a mountain range, a coastline, or an island chain. The rivers and the lakes follow the painted ground.
- Drawing on the sphere, so you never draw on a distorted flat map.
- First-class projection support for a world of any size.
- An automatic labeling engine at the level of the ArcGIS Maplex engine, built clean-room as a standalone library.

The stack is Rust, with PROJ for projections, GeoPackage for storage, Vello for screen rendering, and Krilla for PDF export. The app and the labeling library are free and open source, under a dual MIT and Apache-2.0 license.

## Goals and non-goals

Vale has ten goals.

- Run on macOS, Windows, Linux, iPad, iPhone, and Android, with the same features on each platform. Each platform has pen input, but on a phone with no pen, a finger paints.
- Paint a heightmap on a globe with a pressure-sensitive brush, and see it as stepped elevation tints while you paint.
- Draw the heightmap on maps as elevation bands, with a line at each color stop.
- Import equirectangular vector and raster sources, and georeference them (assign world coordinates to them) in under a minute.
- Define a world as a sphere of any radius.
- Make regional maps, each in a projection that fits its region.
- Place labels automatically from stored attributes, at a quality that needs little manual repair.
- When the data, the projection, or the map frame changes, keep manual changes.
- Export an atlas as print-quality PDF, SVG, and raster files.
- Stay compatible with QGIS through open formats.

Vale does not include these items.

- Wholesale procedural world generation. This is a permanent non-goal, because the app presents a world that you designed. A brush mode can use noise or a seed only under the brush, near the stroke, or inside the area that you paint.
- A general painting or illustration tool. The app paints one thing, the heightmap. Photoshop and Illustrator keep color artwork and textures.
- Erosion and other terrain effects over the whole world. The brush modes change the ground only where you paint. The live rivers do not change the ground.
- Time-based data such as historical borders, and non-spherical worlds.
- Real-world GIS analysis such as routing or geocoding.
- A web version.

## Core workflow

The app has one main workflow with four steps, and every design choice serves it.

1. Define the world. You set the radius, the name, and the display units.
2. Draw the world. You paint the heightmap on the globe, draw rivers and borders as lines, and place data such as cities. You can also import equirectangular vector or raster files.
3. Make maps. A map shows the layers of the world in one projection. You put a map into a map frame on a page, and there you set the projection, the visible layers, the styles, and the labels.
4. Make the atlas. You set the scale and the extent of each frame, and you add the title, the legend, and the scale bar. A frame draws the graticule (the grid of latitude and longitude lines). You order the pages and export all of them.

The first start opens on a start screen that lists the projects, each with a picture of its globe, its name, and the date of its last change. A later start opens the project of the last run at its last view. From the start screen you make a new world, open, rename, copy, and delete a project. On the desktop, the File menu has the same actions and a list of the recent projects.

On the desktop, the panels are in docks at the edges of the window, as in Photoshop. You can drag the edge of a dock to set its width, drag the line between two panels to set their heights, fold a panel to its header, and close a panel. The Panels menu opens a closed panel again. During the drag of a panel, the panel follows the pointer at its full size, and only the target under the pointer shows: an accent line where the panel will dock, or an accent outline around the group that it will join. The details are in `design/desktop.md`.

The projects are the project files in the projects folders: a local folder, and "iCloud Drive > Vale" on iPad and on a Mac with iCloud Drive. A project moves between a Mac and an iPad with no export. The desktop app also opens a project file from another folder. The name of a project is the name of its world, and a rename does not change the name of the file.

The project file is in format 2. Each change to its schema increments the format, and the app migrates a file of an older format after it copies the file. The app does not open a file of a newer format or of a development build before format 1. The details are in `design/data-model.md`.

## Android

Vale runs on Android tablets and phones with Android 10 or later. An Android tablet has the iPad layout and the touch-size controls of the iPad. An Android phone has the iPhone layout: the short side of its screen is below 600 dp. On both, a finger paints at first, and a stylus also paints, with pressure. The Rust library `vale-android` starts the app through `GameActivity`, and the globe draws through Vulkan. The Java class `MainActivity` sends the window insets, the height of the soft keyboard, and the back gesture to the library.

- The insets of the system bars and of a display cutout are the safe area of the layout, as on the iPad.
- The back gesture closes the open panel, card, or form, one for each gesture. On the workspace with nothing open, it does nothing, and the app stays open.
- The soft keyboard edits a text buffer that holds only the text since the last tap or change of the field. The app applies each edit of the buffer at the caret of the field. The field of a formula has no suggestions and no composition.
- A finger has no pressure, as on the iPad. A stylus has its pressure.
- The app saves when it goes to the background, because Android can stop it there with no message. Android destroys the surface in the background, and the app makes it again when it comes back.
- The projects and the state of the app are in the private folder of the app. The Files app shows the projects folder as the location "Vale", with the worlds, the log, and the traces only. "Show files" on the About card opens it, because the file apps of some makers do not show such locations. The Java class `FilesProvider` is the documents provider (the component that gives these files to the system).
- Another app reads a copy of a world, which holds the last whole save. A write goes to a private file, and the app moves that file to the projects folder after the write ends.
- The Files app can rename, delete, and replace a world, but not the world that is open in Vale.
- An import opens the document picker of Android with the file types of the command. The app copies the picked file to its cache folder, and a banner shows the copy.
- An export form has two buttons. "Export…" saves the file to a folder that the user picks. The share icon opens the share sheet of Android. Android does not tell when another app finishes the read of a shared file. Thus an export stays in the cache folder for at least one hour.
- Copy and paste use the clipboard of Android.
- When Android reports low memory, the app frees the caches of the map frames, as on the iPad.

## Design files

Each topic has its own file in `docs/design/`.

| File | Topic |
| --- | --- |
| `architecture.md` | Technology choices, the crates, and the map pipeline |
| `data-model.md` | The project file, saves, undo, the working copy, and iCloud Drive |
| `worlds.md` | The world definition, the radius, the units, and the projections |
| `import.md` | Import of heightmaps, images, and vector files |
| `layers.md` | The draw order, the levels and tiles of vector layers, and collections |
| `heightmap.md` | Raster layers, height layers, rivers and lakes, the elevation range, the stepped preview, the color stops, and the color ramps |
| `brushes.md` | The brush and each brush mode |
| `tools.md` | The toolbox, the drawing tools, the editing tools, snapping, and the editing scope |
| `ipad.md` | Pen input, the iPad layout, the dock, the Panels menu, and motion |
| `iphone.md` | The iPhone layout and iPhone Duo |
| `desktop.md` | The desktop layout |
| `styling.md` | Layer styles, map styles, classification, and symbols |
| `labeling.md` | The labeling engine |
| `atlas.md` | Maps, pages, map frames, furniture, and export |

## Risks

| Risk | Response |
| --- | --- |
| Vello, Parley, and Krilla are before 1.0, and Vello and eframe must use the same `wgpu` version, so each upgrade has a cost. | The display list keeps the renderer in one place, and `vello_cpu` draws the same list with no GPU. |
| Two devices change the same project in iCloud Drive, and a bug in the conflict flow loses a world. | The app never merges. It keeps both versions and asks which one stays, as in `design/data-model.md`. |
