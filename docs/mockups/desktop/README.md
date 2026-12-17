# Vale desktop UI mockups

These files show the desktop layout of Vale on macOS, Windows, and Linux. `docs/design/desktop.md` describes the layout. The screens are 1440 by 900 pixels, at a pixel ratio of 2.

## Files

| Path | Content |
| --- | --- |
| `kit.css` | The toolkit: the themes, the window, the docks, the glass, the controls, and the radii |
| `app.js` | The parts that each screen shares: the window, the title bar, the rail, the sliders, the layers, the flat view, the realm table, and the map labels |
| `icons.js` | The icons, and the profile icons of the brush modes |
| `world.html` | The World workspace |
| `atlas.html`, `atlas.js`, `atlas.css` | The Atlas workspace |
| `start.html` | The start screen |
| `index.html`, `serve.py` | The gallery of the screens, with comments on pins |
| `render.sh` | Renders the screens with Google Chrome |
| `gen/terrain.py` | Makes the height field, the flat map, and the globe of the sample world |
| `gen/vectors.py` | Draws the rivers, the borders, and the cities, and writes `assets/places.js` and `assets/rivers.json` |
| `gen/atlas.py` | Draws the regional maps of the Atlas page and of the flat view, and writes `assets/labels.js` |
| `fonts/` | Instrument Sans, Instrument Serif, and IBM Plex, with their licenses |

## Screens

The part of the URL after `#` chooses the screen. The query chooses the theme and the platform, for example `world.html?theme=fog&os=win#world`. The theme is `stone` or `fog`, and the platform is `mac`, `win`, or `linux`.

| Screen | Content |
| --- | --- |
| `world#world` | The World workspace with the Mountains brush on the Height layer |
| `world#modes` | The list of the brush modes |
| `world#dock` | A drag of the Layers panel to a split in the right dock, with the accent line of the split |
| `world#docktab` | A drag of the Layers panel into the group of the Mountains panel, with the accent outline of the group |
| `world#panels` | The Panels menu, and the resize edge of the left dock |
| `world#select` | The flat view with a realm selected, its attributes, and the attribute table |
| `world#layer` | The page of the Realms layer in the Layers panel, and the right dock with the Select panel over Attributes |
| `atlas#page` | A page of the atlas with the map frame selected |
| `start#recent` | The start screen with the menu of a world |

## Build

The scripts need Python 3 with numpy and Pillow, and Google Chrome. The sample world, Aldmere, and its names are invented. Run the commands from this folder.

```sh
python3 gen/terrain.py assets
python3 gen/vectors.py assets
python3 gen/atlas.py assets
for s in 11 23 31 44 58; do TW=1024 TSEED=$s THUMB=40,20 python3 gen/terrain.py assets; done
./render.sh
```

The first command takes about five minutes. The loop makes the small globes of the start screen. The pictures go to `assets/` and `screens/`, and they are not in git.

To see the screens and comment on them, run `python3 serve.py 8792` and open `http://localhost:8792/`.
