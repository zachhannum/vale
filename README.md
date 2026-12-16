# Vale

Vale is a GIS for fictional worlds, for desktop, iPad, and iPhone. A GIS (geographic information system) is an app that makes, stores, and maps geographic data. In Vale, you draw an invented planet on a globe: its terrain, its coastlines, its rivers, and its places. Vale then makes maps of that world, with correct projections and with labels that it places automatically.

Vale is in active development. The app works, and most of the core workflow is in place. Some features are not finished, and the documentation is incomplete.

## What the prototype does

- Paints terrain on a globe with a pen, a touch screen, or a mouse. The brushes raise and lower land, cut valleys, and make mountain ranges, sea floors, and island chains. Rivers and lakes come from the painted land.
- Draws and edits vector layers of lines, polygons, and points, with attributes.
- Keeps raster layers, for example height, temperature, or precipitation, and styles them with color stops, bands, and hillshade.
- Shows the world as a globe or as a flat map in six projections.
- Lays out an atlas of pages with map frames, legends, scale bars, and labels, and exports the pages to PDF or PNG.
- Saves each world to one GeoPackage file, which QGIS can also open. It imports GeoJSON and heightmaps, and it exports heightmaps to GeoTIFF, PNG, or RAW.

The `vale-labeler` library places labels on points and lines. It does not depend on the rest of Vale.

## Requirements

- Rust 1.95 or later.
- `cmake` and a C++ compiler.
- A GPU that wgpu supports.

The first build compiles PROJ from source. It takes about one minute.

## Run the app

```sh
cargo run --release -p vale-app
```

The first time, the app opens on a start screen. Click "New world…" to make a world.

To make a PNG with the labeler demo, which uses Natural Earth data, run this command:

```sh
cargo run --release -p vale-labeler-demo -- --preset world --out target/demo/world.png
```

## Documents

- `docs/USER-GUIDE.md` describes the features of the app and how to use them.
- `docs/DEVELOPMENT.md` describes the command-line flags, the iPad and TestFlight builds, the performance traces, and the tests.
- `docs/DESIGN.md` is the full design of Vale, with the plan of the work in phases.
- `docs/EXPRESSIONS.md` describes the expression language of the labels and the styles.

## Repository layout

| Crate | Contents |
| --- | --- |
| `vale-app` | The app, for desktop, iPad, and iPhone |
| `vale-globe` | Globe renderer, navigation, and flat view |
| `vale-terrain` | Heightmap on a tiled cube map, and the terrain brushes |
| `vale-store` | Project model and GeoPackage project file |
| `vale-style` | Layer styles and map styles |
| `vale-render` | Display list, and the raster and PDF output |
| `vale-sphere` | Projections, clipping, and graticule on the sphere |
| `vale-import` | Import of vector and raster data |
| `vale-labeler` | Automatic label placement |
| `vale-labeler-demo` | Command-line demo of `vale-labeler` |
| `vale-shell` | Touch theme, touch widgets, and the iOS lifecycle |
| `vale-gpu-time` | GPU time of render passes for the performance trace |
| `vale-globe-proto` | Early test of pen drawing on a globe |

`vendor/` holds patched copies of third-party crates. `docs/mockups/` holds the HTML mockups of the UI.

## License

Vale is under the MIT license or the Apache License 2.0, at your choice. See `LICENSE-MIT` and `LICENSE-APACHE`. Natural Earth data is public domain. The Noto fonts and the Silkscreen test font use the SIL Open Font License.
