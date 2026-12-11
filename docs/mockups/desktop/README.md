# Vale desktop UI mockups

These files show the desktop layout of Vale on macOS, Windows, and Linux. The app draws its own UI, so only the window controls and the menu button change with the platform.

The main panels dock to the edges of the window. You can drag the tab of a panel to another edge, into the tabs of another panel, to a split, or out over the canvas. The controls that act on the canvas float over it in Liquid Glass: the tool card, the view and zoom control, and the menus and lists that open from them. The app has two themes: Stone (dark) and Fog (light).

## Files

| Path | Content |
| --- | --- |
| `kit.css` | The toolkit: the themes, the docks, the glass, and the controls |
| `app.js` | The parts that each screen shares: the title bar, the amount bar, the limits strip, the layers, and the map labels |
| `icons.js` | The icons, and the profile glyphs of the brush modes |
| `controls.js`, `controls.html` | The component sheet of the controls |
| `world.html` | The World workspace |
| `atlas.html` | The Atlas workspace |
| `start.html` | The start screen |
| `palettes.html` | The boards of palettes: bold, and with `?set=subtle`, subtle |
| `index.html`, `serve.py` | The gallery of the screens, with comments on pins |
| `gen/terrain.py` | Makes the height field, the flat map, and the globe of the sample world |
| `gen/vectors.py` | Draws the rivers, the borders, and the cities, and writes `assets/places.js` and `assets/rivers.json` |
| `gen/atlas.py` | Draws the regional maps of the Atlas page and of the flat view, and writes `assets/labels.js` |
| `fonts/` | Instrument Sans, Instrument Serif, and IBM Plex, with their licenses |

## Screens

The part of the URL after `#` chooses the screen. The query chooses the theme and the platform, for example `world.html?theme=fog&os=win#world`.

| Screen | Content |
| --- | --- |
| `world#world` | The World workspace with the Mountains brush on the Height layer |
| `world#modes` | The list of the brush modes |
| `world#dock` | A drag of the Layers panel to a split in the right dock |
| `world#select` | The flat view with a realm selected, its attributes, and the attribute table |
| `atlas#page` | A page of the atlas with the map frame selected |
| `start#recent` | The start screen with the menu of a world |

## Build

The scripts need Python 3 with numpy and Pillow, and Google Chrome. The sample world, Aldmere, and its names are invented. Run the commands from this folder.

```sh
python3 gen/terrain.py assets
python3 gen/vectors.py assets
python3 gen/atlas.py assets
TW=1024 TSEED=11 THUMB=40,20 python3 gen/terrain.py assets
./render.sh
```

`gen/terrain.py` takes about five minutes. The start screen also uses the small globes of the seeds 23, 31, 44, and 58, which the fourth command makes one at a time. The pictures go to `screens/`, and they are not in git. To comment on the screens, run `python3 serve.py` and open the gallery.
