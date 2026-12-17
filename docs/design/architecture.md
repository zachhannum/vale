# Technology and architecture

## Technology choices

The app is one Rust workspace. Rust gives one language for the engine and the app, and it has strong crates for geometry, text, and PDF output.

| Area | Choice | Reason |
| --- | --- | --- |
| Language | Rust | One language for all layers. The labeling library stays easy to embed in other tools. |
| App shell and panels | egui, through eframe on wgpu | Fast to build tool panels. It shares one GPU context with the map canvas. |
| Screen rendering | Vello | GPU vector renderer that draws paths, glyphs, and images on wgpu. |
| Text shaping and layout | Parley | Shaping, font fallback, and system font discovery in one crate. |
| Page-space geometry | kurbo | Curves, arc length, and offsets. Vello, Parley, and Krilla all use it. |
| World-space geometry | i_overlay, and rstar for the spatial index | Boolean operations on polygons, and an R-tree spatial index. |
| PDF export | Krilla | Text stays text, fonts are subset and embedded, vectors stay vectors. |
| SVG export | Own writer over the display list | The display list is small, so a writer is a few hundred lines. |
| Raster export | `vello_cpu`, the CPU renderer of the Vello project | It draws the same display list with no GPU. |
| Projections | PROJ, through the proj crate with a bundled build | Accepts a sphere of any radius and covers all common projections. |
| Spherical geometry | Own module, after the design of d3-geo | Clipping and adaptive resampling on a sphere are small, well-known algorithms. |
| Storage | GeoPackage, through rusqlite with bundled SQLite | One file, transactions, and QGIS reads it directly. |
| Vector import | Pure-Rust readers for SVG, GeoJSON, Shapefile, and GeoPackage | No native dependency to package. |
| Raster import | image and tiff crates, and an own PSD reader | PNG, TIFF with 16-bit depth, and flattened PSD cover the usual tools. |
| Raster reprojection | Own warp in a wgpu shader | PROJ computes a coarse mesh on the CPU, and the GPU interpolates and samples. |
| Heightmap storage | Cube map (six square images that wrap the sphere) in 16-bit tiles | Pixel size stays close to uniform over the sphere, and no pole has a pinch. |
| Heightmap painting | Own brush engine in wgpu shaders | The brush stamps into the cube map tiles, and the stepped preview is one shader pass. |

GDAL is not in version 1. Fantasy map sources are PNG, TIFF, PSD, and SVG files, and pure-Rust readers cover those. GDAL is hard to package on three platforms, and you can add it later behind the import interface.

The renderer writes a display list (a flat list of paths, glyph runs, and images in page coordinates). Each output backend reads that list. This boundary keeps screen and print output identical, and it lets you replace Vello or Krilla without a change to the map pipeline.

Vello has GPU buffers of a fixed size. The screen backend splits a large list into batches that fit the buffers. It draws each batch to a scratch texture and adds the batch over the last one.

In the Atlas workspace, each map frame has its display lists in page points: the water, one list of vector layers below each run of raster layers and image layers, the top list of vector layers with the labels, the graticule, and the world outline, and the decorations (the edge labels, the neatline, and the border). The lists change only when the frame or what it shows changes, and not when the page moves. The screen draws them as tiles of 512 by 512 pixels at the scale of the screen, and it renders only the tiles that it does not have. At rest, a pass of the UI renders 8 tiles at most, from the middle of the frame out, and then a ring of tiles around the canvas. While the page zooms, each part of the frame shows the tiles of the nearest scale, and new tiles render at a power of 2 pixels per page point. While a gesture moves a frame or its map, the old tiles move with the map, and a spill (the map at half the resolution in a margin around the frame) fills the shape. The app keeps at most 96 tiles on an iPad and 256 tiles on a desktop, and the tiles that the screen did not draw for the longest time go first.

The shell is egui on each platform. The core crates have no UI dependency.

The workspace depends on Vello 0.11.0, `vello_cpu` 0.3.0, Parley 0.11.1, Krilla 0.8.2, eframe 0.36.2, and `proj` 0.31.0. Vello, Parley, and Krilla are before 1.0. Vello and eframe use the same `wgpu` version, 30, so the GPU Vello backend shares the egui device. The labeler depends on Parley and on no renderer.

## Architecture

The labeling engine depends on no other crate of the workspace.

```
                app (egui shell, tools, panels: calls every crate below)

import ──> store ──> sphere ──> style ─────────────────────> render
                                  │                             ^
                                  │ projected geometry          │ placed text
                                  v                             │
                                labeler (standalone library) ───┘
```

Data moves from left to right. The terrain, globe, shell, and gpu-time crates are not in the diagram. The terrain crate writes the heightmap and the topography polygons to the store. The labeler sits beside the main line, takes projected geometry from the style step, and returns placed text to the renderer.

| Crate | Role |
| --- | --- |
| store | Data model, GeoPackage read and write, undo log |
| sphere | Spherical geometry, PROJ wrapper, graticule generation |
| import | File readers, GeoTIFF writer, georeferencing |
| terrain | Heightmap tiles, brush engine, heightmap tools |
| style | Style rules, expressions, symbol generation |
| labeler | Standalone labeling engine. It takes page-space geometry and returns placed text. |
| render | Display list and the Vello, Krilla, SVG, and raster backends |
| globe | Globe renderer, navigation, and flat view. The app gives it the layers and their looks. |
| shell | Pad theme, touch widgets, working copy, resume file, and iOS lifecycle |
| gpu-time | GPU time of render passes for the performance trace |
| app | egui shell, tools, panels |

The crate `vale-labeler-demo` is not published. It is the command-line demo of the labeler. The binary of the app crate is named `vale-app`.

The published crate names take a `vale-` prefix, for example `vale-labeler` and `vale-sphere`. The plain name `vale` is taken on crates.io by an unrelated validation library.

Each map frame runs the same pipeline, on screen and at export.

1. Query. The store returns the features of the visible layers that intersect the extent of the frame.
2. Resample and clip. The sphere crate adds points along each line so that it curves correctly, and it cuts geometry at the edge of the projection.
3. Project. PROJ converts longitude and latitude to page coordinates.
4. Style. The rules turn each feature into symbols.
5. Label. The labeler places text against the projected geometry and the symbols.
6. Emit. The render crate writes the display list.
7. Output. One backend draws the list to the screen, a PDF, an SVG, or a raster file.

Labeling runs after projection, so the engine never sees longitude and latitude. That rule keeps the library usable for real-world maps too.
