# Vale desktop UI mockups

These files show the desktop layout of Vale on macOS, Windows, and Linux. The app draws its own UI, so only the window controls and the menu button change with the platform.

The canvas fills the window. The docks are inset panels of a dense frosted glass, so they read as calm surfaces of the same material as the controls over the canvas. You can drag the tab of a panel to another edge, into the tabs of another panel, to a split, or out over the canvas. The tools are a glass rail at an edge of the canvas. As in the tool column of the iPad, the rail also holds the controls of the active tool. The user can snap the rail to another edge, or use a strip across the top. An amount is the slider of the app: a capsule track with a round knob inside it. The app has two themes: Stone (dark) and Fog (light).

## Files

| Path | Content |
| --- | --- |
| `kit.css` | The toolkit: the themes, the docks, the glass, and the controls |
| `app.js` | The parts that each screen shares: the window shell, the title bar, the sliders, the layers, the flat view, the realm table, and the map labels |
| `icons.js` | The icons, and the profile glyphs of the brush modes |
| `controls.js`, `controls.html` | The component sheet of the controls |
| `world.html` | The World workspace |
| `atlas.html`, `atlas.js`, `atlas.css` | The Atlas workspace, and the page that the prototype also draws |
| `proto.html`, `proto.js`, `proto.css` | The interactive prototype of the World workspace |
| `proto-shots.js` | Clicks through the prototype and saves a picture after each step |
| `start.html` | The start screen |
| `palettes.html` | The boards of palettes: bold, and with `?set=subtle`, subtle |
| `values.html` | The six value controls that were compared |
| `options.html` | The options of the corners of the docks and the glass, side by side |
| `index.html`, `serve.py` | The gallery of the screens, with comments on pins |
| `gen/terrain.py` | Makes the height field, the flat map, and the globe of the sample world |
| `gen/vectors.py` | Draws the rivers, the borders, and the cities, and writes `assets/places.js` and `assets/rivers.json` |
| `gen/atlas.py` | Draws the regional maps of the Atlas page and of the flat view, and writes `assets/labels.js` |
| `fonts/` | Instrument Sans, Instrument Serif, and IBM Plex, with their licenses |

## Screens

The part of the URL after `#` chooses the screen. The query chooses the theme and the platform, for example `world.html?theme=fog&os=win#world`. On `world#world`, `tools=strip` shows the strip in place of the rail.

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

## Prototype

The prototype is a page that you can click through. It uses the same toolkit as the screens. Its globe reads the flat map with WebGL, and a browser does not let a `file://` page do that. Make the assets first, then serve the folder and open the prototype:

```sh
python3 serve.py 8791
```

Open `http://localhost:8791/proto.html`. Add `?theme=fog` for the Fog theme, or `&os=win` or `&os=linux` for the window controls of those platforms. The world menu ("Aldmere") also switches the theme.

These are the controls:

- Click a tool on the rail. Click the active brush tool, or its mode, to open the list of the modes. Type in the list to search it.
- Drag a slider in the dock or on the rail. Click a value to type it. Click a pin to put the slider on the rail, or to take it off.
- Click a layer to make it active. Click its eye to hide or show it. The eye of a visible layer shows when the pointer is over the row.
- Drag the globe with the Hand tool, with the right or middle button, or with Space held. Scroll to zoom.
- Drag the rail by its edge, between the buttons, to another edge of the canvas.
- Drag a panel by its tab to another dock, to the tabs of a panel, to a split, or over the canvas. Click a tab to open it.
- With the Select tool, in the flat view, click Iskari Steppe to select it. Show the attribute table from the Attributes panel.
- The keys H, B, L, P, N, V, A, and M choose a tool. Command or Control with Z undoes, and with Shift it redoes.

The part of the URL after `#` sets a start state, for example `proto.html#select`, `#flat`, `#modes`, `#atlas`, `#rail-top`, `#float`, or `#split`. You can join them with commas.

`proto-shots.js` needs Node and Playwright, or playwright-core and Google Chrome. It saves the pictures to `screens/`:

```sh
node proto-shots.js stone
node proto-shots.js fog
```
