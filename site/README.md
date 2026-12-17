# Vale docs site

The docs site is an Astro site with Starlight. The landing page is `src/pages/index.astro`, and the docs pages are in `src/content/docs`. The workflow "Site" builds the site for each pull request that changes it, and it deploys the site to GitHub Pages from `main`.

## Run the site

You need Node 22. Run these commands in this folder:

```sh
npm install
npm run dev
```

The site is then at `http://localhost:4321/vale/`.

This command checks the types and builds the site into `dist`:

```sh
npm run build
```

## The look

The pages use hard rules, square corners, and mono labels. The cards over the globe on the landing page are glass, after the glass of the app. `src/scripts/glass.ts` gives each `.glass` element a rim that bends the picture below it. Only Chromium applies an SVG filter to the backdrop, so other browsers show the blur and the tone only.

The colors are in `src/styles/tokens.css`. Paper is the light scheme, and Stone is the dark scheme.

## The screenshots

The screenshots in `src/assets/shots` come from the app. These commands make the source pictures. Run them from the root of the repository, with a project file in place of `<project>`:

```sh
cargo run --release -p vale-app -- --project <project> --layout pad --zoom 0.8 --screenshot target/site/globe.png --size 1800x1300 --pixel-ratio 2
cargo run --release -p vale-app -- --project <project> --layout pad --panel layers --screenshot target/site/pad.png --size 1194x834 --pixel-ratio 2
```

`globe.jpg` is the square around the globe in `globe.png`, at 1,800 pixels. `pad.jpg` is `pad.png` as a JPEG.
