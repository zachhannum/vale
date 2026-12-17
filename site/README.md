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

The pages use hard rules, square corners, and mono labels. The colors are in `src/styles/tokens.css`. Paper is the light scheme, and Stone is the dark scheme.
