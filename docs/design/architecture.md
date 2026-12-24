# Technology and architecture

## Technology choices

| Area | Choice | Reason |
| --- | --- | --- |
| Language | Rust | One language for all layers. The labeler stays easy to embed. |
| App shell and panels | egui, through eframe on wgpu | Fast to build panels. One GPU context with the map canvas. |
| Screen rendering | Vello | GPU vector renderer on wgpu. |
| Text shaping and layout | Parley | Shaping, font fallback, and system fonts. |
| Page-space geometry | kurbo | Vello, Parley, and Krilla all use it. |
| World-space geometry | i_overlay | Polygon booleans. |
| PDF export | Krilla | Text stays text, and vectors stay vectors. |
| SVG export | Own writer over the display list | The display list is small. |
| Raster export | `vello_cpu`, the CPU renderer of the Vello project | Same display list, no GPU. |
| Projections | PROJ, through the proj crate with a bundled build | A sphere of any radius and all common projections. |
| Spherical geometry | Own module, after the design of d3-geo | Clipping and resampling on a sphere are small algorithms. |
| Storage | GeoPackage, through rusqlite with bundled SQLite | One file, transactions, and QGIS reads it. |
| Vector import | Pure-Rust readers for SVG, GeoJSON, Shapefile, and GeoPackage | No native dependency to package. |
| Raster import | image and tiff crates, and an own PSD reader | PNG, 16-bit TIFF, and flattened PSD. |
| Raster reprojection | Own warp in a wgpu shader | PROJ makes a coarse mesh, and the GPU samples. |
| Heightmap storage | Cube map (six square images that wrap the sphere) in 16-bit tiles | Near-uniform pixel size, and no pinch at a pole. |
| Heightmap painting | Own brush engine in wgpu shaders | The brush stamps into the cube map tiles. |

GDAL is not in version 1. Pure-Rust readers cover the usual fantasy map sources, and GDAL is hard to package on all platforms. It can come later behind the import interface.

The renderer writes a display list (a flat list of paths, glyph runs, and images in page coordinates), and each output backend reads it. Screen and print output stay identical, and Vello or Krilla can change with no change to the map pipeline. In the window, Vello draws the list on the GPU. With no window, `vello_cpu` draws it, so the headless commands and the tests need no GPU. The PNG export draws each page in one pass with `vello_cpu`.

In the Atlas workspace, a map frame keeps its display lists in page points, and the screen draws them as cached tiles. A move of the page does not rebuild the lists.

The shell is egui on each platform. The core crates have no UI dependency.

Vello, Parley, and Krilla are before 1.0. Vello and eframe must use the same `wgpu` version, so the GPU Vello backend shares the egui device. The labeler depends on Parley and on no renderer.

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

Data moves from left to right. The terrain crate writes the heightmap to the store.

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
| app | egui shell, tools, panels, and the map pipeline |
| android | The library that the Android app loads |

Each crate name has the prefix `vale-`, for example `vale-labeler`. The plain name `vale` is taken on crates.io. The binary of the app crate is `vale-app`. The crate `vale-labeler-demo` is the command-line demo of the labeler, and it is not published.

Each map frame runs the same pipeline, on screen and at export.

1. Query. The store returns the features of the visible layers that intersect the extent of the frame.
2. Resample and clip. The sphere crate adds points along each line so that it curves correctly, and it cuts geometry at the edge of the projection. It rotates, unwraps, and clips in a plane. A ring closes along the short way in longitude, and a polygon that covers more than half of the sphere is not supported.
3. Project. PROJ converts longitude and latitude to page coordinates.
4. Style. The rules turn each feature into symbols.
5. Label. The labeler places text against the projected geometry and the symbols.
6. Emit. The render crate writes the display list.
7. Output. One backend draws the list to the screen, a PDF, an SVG, or a raster file.

The pipeline is in the library part of `vale-app`, in modules that do not use egui.

Labeling runs after projection, so the engine never sees longitude and latitude. That rule keeps the library usable for real-world maps too.

## Shader compiles

A GPU driver compiles each shader when the app makes its pipeline (the GPU program of one kind of draw). On a slow device, this takes many seconds, so no frame waits for it. Worker threads compile the pipelines in this order.

1. The pipelines that the shown view needs. Until they are ready, the card "Compiling globe shaders" is in the place of the globe. At the start, this is the view that the app restores.
2. The cache of the band edges, the lines of the color stops, the other view, and the exact band edges. The two views are the globe and the flat view.
3. The brush modes, with the common ones first. Each mode has its own pipeline, which holds no code of the other modes.

The shader that calculates the exact band edges for each pixel is large. Thus the layers of a view draw with a small shader that reads the cache of the band edges. Until the cache shader is ready, the bands have the edge of the spline. The exact shader draws only what the cache cannot hold, and the exports and the map frames.

A world opens as soon as its file is read, also while the shaders compile. The panels work, and the texels of the raster layers stay in the main memory until the GPU can take them.

On OpenGL, a compile blocks the frames, so steps 2 and 3 run only on demand.

On Vulkan, the app saves the compiled pipelines in the file `pipelines.bin` in the folder of its state, and the next start loads them. The file has a checksum and the names of the GPU, the driver, and the build. If the file is damaged or one of the names is different, the app ignores the file and compiles the shaders again.

## App settings

The settings of the app belong to the computer, not to a world. The app keeps them in a text file in the folder of its state, and it reads them before it opens the window. A missing or damaged file gives the default settings. The Settings page of both layouts shows them.

On Windows, a setting chooses the graphics backend: Automatic, DirectX 12, Vulkan, or OpenGL. Automatic uses DirectX 12, or OpenGL if the computer has no DirectX 12 adapter. The app cannot change the GPU device while it runs, so a new backend starts at the next start. "Restart now" on the page saves the open world, closes the window, and starts the app again with the same arguments. The variable `WGPU_BACKEND` has priority over the setting.

A backend can stop the app before the user can change it back. If the user chose a backend, the app writes a marker file before it starts the GPU, and removes the file after the first frame. If the app finds the file at a start, it sets the backend to Automatic and opens the Settings page with a message.
