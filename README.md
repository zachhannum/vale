# Vale

[![Discord](https://img.shields.io/discord/1583103492132970549?label=Discord&logo=discord)](https://discord.gg/GA8pYWJ8Qa)

Vale is an app for drawing fictional worlds, for desktop, iPad, and iPhone. You draw a planet on a globe, with a pen or a finger. Terrain brushes paint whole landforms, such as mountain ranges, coastlines, river basins, and island chains, and the rivers and lakes follow the land that you paint. You also draw the borders, the roads, and the places.

Vale then makes maps of your world, as a GIS (geographic information system) does for real places. Each map has a correct projection and labels that Vale places automatically, and you put the maps on the pages of an atlas.

Vale is in active development. The app works, and most of the core workflow is in place. Some features are not finished, and the documentation is incomplete.

## What the app does

- Paints terrain on a globe with a pen, a touch screen, or a mouse. The brushes raise and lower land, cut valleys, and make mountain ranges, sea floors, and island chains. Rivers and lakes come from the painted land.
- Draws and edits vector layers of lines, polygons, and points, with attributes.
- Keeps raster layers, for example height, temperature, or precipitation, and styles them with color stops, bands, and hillshade.
- Shows the world as a globe or as a flat map in ten projections.
- Lays out an atlas of pages with map frames, legends, scale bars, and labels, and exports the pages to PDF or PNG.
- Saves each world to one GeoPackage file, which QGIS can also open. It imports GeoJSON and heightmaps, and it exports heightmaps to GeoTIFF, PNG, or RAW.

## Try the alpha

- iPad and iPhone: join the TestFlight group at https://testflight.apple.com/join/uB5hwKm7.
- Android tablets: download `Vale-android.apk` from the pre-release "Dailies", and open it on the tablet. It is a daily build.
- macOS, Windows, and Linux: download the files of the latest release at https://github.com/zachhannum/vale/releases/latest.
- Daily builds of the newest changes, which can be unstable: join https://testflight.apple.com/join/yzWeY8pE on iPad and iPhone, or download the files of the pre-release "Dailies" at https://github.com/zachhannum/vale/releases/tag/dailies.

## Requirements

- Rust 1.95 or later.
- `cmake` and a C++ compiler.
- A GPU that wgpu supports.

## Run the app

```sh
cargo run --release -p vale-app
```

The first time, the app opens on a start screen. Click "New world…" to make a world.

## Documents

- `docs/USER-GUIDE.md` describes the features of the app and how to use them.
- `docs/DEVELOPMENT.md` describes the command-line flags, the iPad and TestFlight builds, the Android builds, the performance traces, and the tests.
- `docs/DESIGN.md` is the design of Vale, with an index of the topic files in `docs/design/`.
- `docs/EXPRESSIONS.md` describes the expression language of the labels and the styles.
- `AI-POLICY.md` describes how Vale uses AI and the rules for contributions that use AI.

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

`vendor/` holds patched copies of third-party crates. `docs/mockups/` holds the HTML mockups of the UI.

## Roadmap

The pinned issue "Vale roadmap" shows the work by topic. The current builds are the alpha, and the milestone "First beta" marks the work that the first beta needs.

## Community

Join the Vale Discord server at https://discord.gg/GA8pYWJ8Qa to talk about the app, show your worlds, report bugs, and suggest features.

## License

Vale is under the MIT license or the Apache License 2.0, at your choice. See `LICENSE-MIT` and `LICENSE-APACHE`. Natural Earth data is public domain. The Noto fonts and the Silkscreen test font use the SIL Open Font License.
