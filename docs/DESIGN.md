# Vale: Design Document

## Summary

Vale is a GIS for fictional worlds, for desktop, iPad, and iPhone. One world dataset is the source of truth. Each regional map is a projected, styled, labeled view of that dataset.

You draw the world in the app, on a globe. You paint a heightmap (a greyscale image where brightness is elevation) with terrain brushes, and maps draw it as elevation bands.

Vale has four differentiators.

- An automatic labeling engine at the level of the ArcGIS Maplex engine, built clean-room as a standalone library.
- First-class projection support for a world of any size.
- Drawing on the sphere, so you never draw on a distorted flat map.
- Terrain brushes. One stroke makes a whole landform with the look of nature, for example a mountain range, a coastline, or an island chain. The rivers and the lakes follow the painted ground.

The stack is Rust, with PROJ for projections, GeoPackage for storage, Vello for screen rendering, and Krilla for PDF export. The app and the labeling library are free and open source, under a dual MIT and Apache-2.0 license.

## Goals and non-goals

Version 1 has ten goals.

- Run on macOS, Windows, Linux, iPad, and iPhone, with pen input on each platform but iPhone. iPad is an equal platform and not a later port. On iPhone, a finger paints.
- Paint a heightmap on a globe with a pressure-sensitive brush, and see it as stepped elevation tints while you paint.
- Draw the heightmap on maps as elevation bands, with a line at each color stop, and turn it into vector topography polygons when you need vector data.
- Import equirectangular vector and raster sources, and georeference them (assign world coordinates to them) in under a minute.
- Define a world as a sphere of any radius.
- Make regional maps, each in a projection that fits its region.
- Place labels automatically from stored attributes, at a quality that needs little manual repair.
- When the data, the projection, or the map frame changes, keep manual changes.
- Export an atlas as print-quality PDF, SVG, and raster files.
- Stay compatible with QGIS through open formats.

Version 1 does not include these items.

- Wholesale procedural world generation. This is a permanent non-goal, because the app presents a world that you designed. A brush mode can use noise or a seed only under the brush, near the stroke, or inside the area that you paint.
- A general painting or illustration tool. The app paints one thing, the heightmap. Photoshop and Illustrator keep color artwork and textures.
- Erosion and other terrain effects over the whole world. The brush modes change the ground only where you paint. The live rivers do not change the ground.
- Time-based data such as historical borders, and non-spherical worlds. These items come after version 1.
- Real-world GIS analysis such as routing or geocoding.
- A web version.

## Core workflow

The app has one main workflow with four steps, and every design choice serves it.

1. Define the world. You set the radius, the name, and the display units.
2. Draw the world. You paint the heightmap on the globe, draw rivers and borders as lines, and place data such as cities. Topography polygons are optional, and Polygonize makes them when you need vector data. You can also import equirectangular vector or raster files.
3. Make maps. A map shows the layers of the world in one projection. You put a map into a map frame on a page, and there you set the projection, the visible layers, the styles, and the labels.
4. Make the atlas. You set the scale and the extent of each frame, and you add the title, the legend, and the scale bar. A frame draws the graticule (the grid of latitude and longitude lines). You order the pages and export all of them.

The first start opens on a start screen that lists the projects, each with a picture of its globe, its name, and the date of its last change. A later start opens the project of the last run at its last view. From the start screen you make a new world, open, rename, copy, and delete a project. On the desktop, the File menu has the same actions and a list of the recent projects.

The projects are the project files in the projects folders: a local folder, and "iCloud Drive > Vale" on iPad and on a Mac with iCloud Drive. A project moves between a Mac and an iPad with no export. The desktop app also opens a project file from another folder. The name of a project is the name of its world, and a rename does not change the name of the file.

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
| `tools.md` | The toolbox, Polygonize, the drawing tools, the editing tools, snapping, and the editing scope |
| `ipad.md` | Pen input, the iPad layout, the dock, the Panels menu, and motion |
| `iphone.md` | The iPhone layout and iPhone Duo |
| `desktop.md` | The desktop layout |
| `styling.md` | Layer styles, map styles, classification, and symbols |
| `labeling.md` | The labeling engine |
| `atlas.md` | Maps, pages, map frames, furniture, and export |

## The app and the design

The app differs from the design in these ways.

The app edits a project in a plain folder in place, with no working copy. Only a project in an iCloud Drive folder has the working copy that `design/data-model.md` describes.

1. In the window, GPU Vello draws the maps and the furniture of the atlas from the display list of `vale-render`. With no window, `vello_cpu` draws them, so the headless commands and the tests need no GPU. `vello_cpu` also draws the PNG files, with no tiles.
2. `vale-store` holds the project in memory. A save that changes the world, a raster record, or a layer writes all the vector layers again, and only the raster tiles that changed. In memory, a feature ID is its index in the layer. With no project file, each raster layer keeps its tiles at the full face size in main memory.
3. The blend mode of a raster layer or an image layer mixes it only with the raster layers and the image layers below it, up to the next vector layer.
4. `vale-sphere` clips with one simple method: rotate, unwrap, and clip in a plane. A polygon that covers more than half of the sphere is not supported. A ring closes along the short longitude way. The app does not use `geo` and `rstar`.
5. `vale-style` has rule-based styles with a solid fill, the stroke types, a marker in five shapes with a solid or hatched fill, an SVG point symbol, and a scatter. Only the size and the rotation of a point symbol and the width of a line can come from an expression.
6. The map pipeline (query, clip, project, style, label, emit) lives in the library part of `vale-app`, in modules that do not use egui.

The app leaves out these items.

- Undo and redo of changes other than brush strokes when the app has no project file.
- Blend modes of the vector layers in the PNG and PDF export, regional source extents over a world source, SVG and Shapefile import, and georeferencing with extents or control points.
- The points, the symbols, and the scatter fills in the flat view of the globe workspace.
- The rows "From file…" and "From operation" in the menu of the new layers.
- The toolbox operations other than Polygonize and "Orient lines downhill".
- Pattern fills, texture fills, hatch fills of polygons, and edge effects.
- Manual label changes (pin, move, select a candidate, exclude).
- The overview of the pages, page templates, and SVG export.

## Risks and open questions

| Risk | Response |
| --- | --- |
| The labeling engine takes years to reach Maplex quality. | Keep it a standalone library. Ship strong manual control early, so that a weaker engine is still usable. |
| Vello, Parley, and Krilla are young libraries. | The display list isolates them. Skia is the fallback renderer, because it draws to screen, PDF, and SVG. |
| Vello must use the same wgpu version as eframe. | The display list isolates Vello, and `vello_cpu` draws the same list with no GPU. |
| egui limits the panels and tables. | Keep all logic in the core crates. If a real limit appears, change the shell. |
| Painting needs a fast, steady stroke, and a slow brush makes the tool useless. | Stamp on the GPU and repaint only the tiles under the brush. The debug panel shows the stroke delay. |
| Reprojected rasters look soft. | Show the resolution of each source against each map frame, and support regional sources. |

One question is open.

- [ ] Does export need CMYK for commercial print?
