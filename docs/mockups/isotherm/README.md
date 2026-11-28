# Isotherm UI mockups

These files show the UI of Isotherm for the iPad, the iPhone, and the desktop. The section "The app" of `docs/isotherm/DESIGN.md` gives the rules that they show. The world is the sample heightmap of the Earth in the app. The climate on it is synthetic, and the world cards on the start screens show invented worlds.

The chrome uses the colors of `ui/pad/theme.rs`. The numbers on the screens agree with each other: the world "Earth test" has a stable Medium result after 32 years with a global mean of 14.7 °C, and a change of CO2 from 420 to 1,200 ppm warms it by 4.2 °C.

## Files

| Path | Content |
| --- | --- |
| `isotherm.html` | The iPad screens, 1194 by 834 points |
| `phone.html` | The iPhone 16 screens in portrait, 393 by 852 points, with the safe area |
| `desktop.html` | The desktop screens, a Mac window of 1440 by 900 pixels |
| `common.css`, `common.js` | The theme, the icons, the parts of the chrome, the charts, and the state of the sample world, for the three pages |
| `assets/` | The globes and the data that `gen/fields.py` makes |
| `img/` | The 8-bit heightmap of the new world form, and the vector preview of the export form |
| `fonts/` | Ubuntu Light and Hack from egui, with their licenses |
| `gen/fields.py` | Makes the globes, the thumbnails, and the JSON data from `crates/isotherm-app/data/earth.png` |
| `gen/sync.py` | Copies the JSON data into `common.js` |
| `gen/vector.py` | Makes the vector preview of the export form |
| `render.sh` | Renders the screens to `screens/` |
| `index.html` | The gallery of the screens, with comments on pins |
| `serve.py` | Serves the gallery and keeps its comments in `comments.json` |

## Screens

The part of the URL after `#` chooses the screen. The file in `screens/` has the same name.

| Screen | Content |
| --- | --- |
| `pad-start` | The start screen with the world cards and the run state of each world |
| `pad-new-world` | The heights step of the new world form, with an 8-bit image and the sea level |
| `pad-empty` | A new world with no run |
| `pad-preview` | The Air card with CO2 changed, a preview in progress, the change strip, and the Run panel with the recent results |
| `pad-stable` | The climate classes, the probe and a pin, and the Point panel with the climograph and "Why this climate" |
| `pad-layers` | The Layers panel and the graticule |
| `pad-compare` | The before and after split, with "Preview ready" |
| `pad-change` | The layer "Change from before" |
| `pad-orbit` | The Orbit card with the figure of the orbit |
| `pad-presets` | The Presets card after a tap on Arid |
| `pad-run` | The Run panel during a Medium run |
| `pad-stale` | Settings changed with previews off |
| `pad-picker` | The layer picker of the layer card, with the dock closed |
| `pad-export` | The export form with GeoJSON |
| `anatomy` | The parts of the layout, with labels |
| `phone-start` | The start screen |
| `phone-explore` | The climate classes, and the Point tab with the climograph |
| `phone-planet` | The Planet tab with the sections |
| `phone-air` | The Air page, with a preview in progress |
| `phone-layers` | The Layers tab |
| `phone-run` | The Run tab |
| `phone-collapsed` | The sheet collapsed to its tabs, with a large globe |
| `phone-compare` | The before and after split |
| `desk-start` | The start screen with the sidebar |
| `desk-explore` | The climate classes, the Point tab, and the value under the pointer |
| `desk-preview` | The Air card and a preview in progress |
| `desk-export` | The export form as a sheet |

## Build

These commands make the assets and the screens. Run them from this folder. `gen/fields.py` needs Python 3 with numpy and Pillow, and it takes about two minutes. `render.sh` needs Google Chrome.

```sh
python3 gen/fields.py
python3 gen/sync.py
python3 gen/vector.py .
./render.sh
```

`./render.sh pad-run phone-run` renders only the screens that you name.

## Comments

This command serves the gallery on port 8765. Open `http://<host>:8765/`, tap a screen, and tap a place on it to add a comment there.

```sh
python3 serve.py 8765
```

A comment has replies, and it can be resolved. The server keeps all comments in `comments.json`. Without the server, the gallery shows the screens with no comments.
