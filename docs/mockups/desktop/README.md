# Vale desktop UI mockups

These files show the desktop layout of Vale on macOS, Windows, and Linux. The app draws its own UI, so only the window controls and the menu button change with the platform.

The main panels dock to the edges of the window. You can drag the header of a panel to another edge, into the tabs of another panel, or out over the canvas. The controls that act on the canvas float over it in Liquid Glass: the tools, the view switch, the readout, the menus, and the popovers. The app has two themes: Stone (dark) and Fog (light).

## Files

| Path | Content |
| --- | --- |
| `kit.css` | The toolkit: the themes, the docks, the glass, and the controls |
| `icons.js` | The icons, and the profile glyphs of the brush modes |
| `hero.html` | The World workspace with the Mountains brush, and a drag of a panel |
| `palettes.html` | The boards of palettes: bold, and with `?set=subtle`, subtle |
| `ui.css`, `parts.js`, `world.html`, `atlas.html`, `start.html` | The screens of the earlier system, before the toolkit |
| `index.html`, `serve.py` | The gallery of the screens, with comments on pins |
| `gen/terrain.py` | Makes the height field, the flat map, and the globe of the sample world |
| `gen/vectors.py` | Draws the rivers, the borders, and the cities, and writes `assets/places.js` |
| `gen/atlas.py` | Cuts the regional maps of the Atlas screen and of the flat view |
| `fonts/` | Instrument Sans, Instrument Serif, and IBM Plex, with their licenses |

## Screens

The part of the URL after `#` chooses the screen, and the query chooses the theme and the platform, for example `hero.html?theme=fog&os=win#world`.

| Screen | Content |
| --- | --- |
| `hero#world` | The World workspace with the Mountains brush on the Height layer |
| `hero#dock` | A drag of the Layers panel into the tabs of the Brush panel, with the drop zones |

## Build

The scripts need Python 3 with numpy and Pillow, and Google Chrome. The sample world, Aldmere, and its names are invented. Run the commands from this folder.

```sh
python3 gen/terrain.py assets
python3 gen/vectors.py assets
python3 gen/atlas.py assets
./render.sh "hero#world?theme=stone" "hero#world?theme=fog" "hero#dock?theme=stone"
```

`gen/terrain.py` takes about five minutes. The pictures go to `screens/`, and they are not in git.
