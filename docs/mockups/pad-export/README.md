# Export in the Atlas workspace

These mockups show a proposal for the export command and its options. `export.html` draws the screens into one picture, `screens/export.png`. The pictures in `assets/` come from the app, and the menus, the forms, and the sheets on top of them are HTML.

1. Now: the export rows at the bottom of the Pages panel.
2. The world menu with the row "Export…".
3. The export form with PDF and all pages.
4. The export form with PNG and one page.
5. The export form with a range of pages.
6. The export form while the export runs.
7. The share sheet of the system after the export.
8. The same steps on an iPhone 16 in portrait.
9. File › Export… and the export sheet of the desktop layout.

## Render the screens

The pictures are not in git. These commands make the assets. Run them from the root of the repository.

```sh
out=docs/mockups/pad-export/assets
mkdir -p "$out"
cargo run --release -p vale-app -- --layout pad --workspace atlas --size 1194x834 --screenshot "$out/atlas.png"
cargo run --release -p vale-app -- --layout pad --workspace atlas --frame 1 --size 1194x834 --screenshot "$out/atlas-frame.png"
cargo run --release -p vale-app -- --layout pad --workspace atlas --size 393x852 --safe-area 59,0,34,0 --screenshot "$out/phone.png"
cargo run --release -p vale-app -- --layout pad --workspace atlas --frame 1 --size 393x852 --safe-area 59,0,34,0 --screenshot "$out/phone-frame.png"
```

`assets/pages.png` is the Pages panel with the export rows of step 1. The app does not have these rows, so no command makes this picture, and it is in git.

This command renders the screens. Run it from this folder.

```sh
mkdir -p screens
google-chrome --headless --no-sandbox --hide-scrollbars --allow-file-access-from-files --force-device-scale-factor=2 --window-size=1234,8240 --screenshot=screens/export.png "file://$PWD/export.html"
```
