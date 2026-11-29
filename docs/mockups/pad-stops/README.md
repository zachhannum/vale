# The color stops page of the iPad layout

These files show a proposal for the page of the color stops in the Layers panel of the iPad layout. The proposal replaces only the vertical bar with the leader lines. The list of the bands is the editor, and the histogram above it only shows. The card of a band, the reset row, the row of the color ramps, and "Save as ramp…" stay as they are.

`assets/now.png` is the present page from `vale-app`, at 1194 by 834 points and a pixel ratio of 2, with an imported heightmap. `stops.html` draws the new dock over that picture, in the font of the app, if the system has it. `render.sh` renders the screens with Chromium into `screens/`. The part of the URL after `#` chooses the screen.

The pictures are not in git. These commands make `assets/now.png` and render the screens. Run them from the root of the repository. The heightmap is the input of `../duo-inner`. The command shows the page as the app has it now, so a new `now.png` can differ from the page that the proposal replaces.

```sh
mkdir -p docs/mockups/pad-stops/assets
cargo run --release -p vale-app -- --layout pad --import-heightmap docs/mockups/duo-inner/assets/height.png \
  --panel layers --stops-page --size 1194x834 --pixel-ratio 2 --screenshot docs/mockups/pad-stops/assets/now.png
docs/mockups/pad-stops/render.sh
```

| Screen | Content |
| --- | --- |
| `now` | The present page. |
| `rest` | The default stops: the histogram of the area at each value, in the colors of the bands, and the list of the bands. In the list, the colors touch, and the value of each stop is on the seam between its two bands. Each row has the name of its band and its share of the area. |
| `many` | The most bands, 32, with the stops close together near sea level. Some bands have names. |
| `many-selected` | The band from 300 m to 400 m is selected. Its card is at the left of the panel, as in the app, and its row has the button that adds a stop in the middle of the band. The histogram dims the other bands. |
| `many-scrub` | A drag up or down on the value of the stop at 200 m. The value stays between the stops next to it, and the histogram marks it. |
