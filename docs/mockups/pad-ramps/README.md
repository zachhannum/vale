# Color ramps on iPad

These files show the card of a color ramp and the editor of a custom ramp in the Layers panel of the iPad layout. The pictures in `assets` come from the app, and `ramps.html` draws the card and the editor over them. The sample ramp, Coast, has teal sea colors, which are not mostly blue.

The rendered pictures are not in git. `assets/ramps.png` is the page of the color ramps of a height layer. No command of the app opens that page alone, so this picture is in git. These commands make `assets/editor.png` and render the screens. Run them from the root of the repository. The heightmap is the input of `../duo-inner`. Set `CHROME` to the path of Chromium or Chrome if the command `chromium` does not exist.

```sh
mkdir -p docs/mockups/pad-ramps/assets
cargo run --release -p vale-app -- --layout pad --import-heightmap docs/mockups/duo-inner/assets/height.png \
  --panel layers --ramp-editor --size 1194x834 --screenshot docs/mockups/pad-ramps/assets/editor.png
docs/mockups/pad-ramps/render.sh
```

| Screen | Content |
| --- | --- |
| `card-keep` | The card of Coast on Keep, with "Fit to 12 bands" and "Edit ramp…". |
| `card-new` | The card on New, with the stepper "Bands" and "Make 10 bands". |
| `editor` | The top of the editor of Coast, with the switch "Sea level" and the line of sea level between two colors. |
| `editor-end` | The end of the editor, with "Add color", "Reverse colors", and "Save ramp". |
