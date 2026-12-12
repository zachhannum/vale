# UI mockups

These files are the source of the Vale UI mockups. The mockups show sixteen desktop screens, seventeen iPad screens, and eleven iPhone screens. The desktop screens show a Mac window on a screen of 1440 by 900 pixels.

View the mockups at https://claude.ai/artifact/K7SGPcJf76r1k1HhgvQi8T. The link is private to its owner. The screen files need the Claude Design runtime, so they do not open from this folder.

## Content

| Path | Content |
| --- | --- |
| `desktop/` | The desktop layout of Vale on macOS, Windows, and Linux, in HTML. The desktop screens of `project/` do not show this layout. Its README lists the screens. |
| `gen/gen.py` | Draws the sample regional map, Vesperan, and the atlas page parts. |
| `gen/world.py` | Draws the sample world as an equirectangular map. |
| `gen/globe.py` | Draws the sample world on a globe. |
| `gen/build.py` | Writes the desktop and iPad screen files. |
| `gen/phone.py` | Writes the iPhone screen files. It imports `gen/build.py`. |
| `gen/coast-scan.jpg` | The sketch image on the screens of a layer from a file. The artifact holds it as an uploaded asset. |
| `project/` | The published files: screens, `canvas.json`, `vale.css`, and the generated SVG maps. |
| `pad-layout/` | The iPad layout with the top bar, the tool column, and the dock, as HTML over pictures from the app. It does not need the Claude Design runtime. Its README lists the screens. |
| `pad-panels/` | Floating panels with pins and tabs, and chrome on the edges of the screen, for the iPad layout, in HTML. Its README lists the screens. |
| `duo-inner/` | The app on the inner screen of iPhone Duo, in portrait and in landscape, as pictures from the app. Its README lists the screens. |
| `duo-layout/` | The layout of iPhone Duo in each pose, as HTML over pictures from the app. Its README lists the screens. |
| `pad-export/` | The export command in the world menu and the export form, for the iPad, the iPhone, and the desktop, as HTML over pictures from the app. Its README lists the screens. |
| `pad-brush-strip/` | The pins of the strip sliders of the brush in the Brush panel of the iPad layout, as HTML over a picture from the app. Its README lists the screens. |
| `pad-readout/` | A proposal for the readout at the lower left of the World workspace of the iPad layout, in HTML. Its README lists the states. |
| `collections/` | Collections as ordered stacks of layers, with the Layers panel, the collection popover, the page of a collection, Edit on globe, and the management page, for the iPad layout, as HTML over pictures from the app. Its README lists the screens. |
| `pad-stops/` | A proposal for the page of the color stops of the iPad layout: a list of the bands with the values on the seams, and a histogram of the area at each value, as HTML over a picture from the app. Its README lists the screens. |
| `pad-ramps/` | The card of a ramp with the choice of the stops, and the editor of a custom ramp with its sea level, for the iPad layout, as HTML over pictures from the app. Its README lists the screens. |
| `isotherm/` | The UI of Isotherm for the iPad, the iPhone, and the desktop, in HTML over globes from a script. Its README lists the screens. |

The sample world, Kareth, and all names on the maps are invented for the mockups.

The pictures of the mockups are not in git, except four inputs that no script or app command makes: `gen/coast-scan.jpg`, `duo-inner/assets/height.png`, `pad-ramps/assets/ramps.png`, and `pad-export/assets/pages.png`. The README of each folder gives the commands that make its pictures.

## Build

The scripts need Python 3 and Pillow. Run them from this folder.

```sh
python3 gen/gen.py project
python3 gen/world.py project
python3 gen/globe.py project
python3 gen/build.py project
python3 gen/phone.py project
```

Run `gen/build.py` and `gen/phone.py` last. Each script writes over its files in `project/`.
