# Vale site

The site is an Astro site at https://vale.typeworks.dev. It has one page, the roadmap at `/roadmap/`. The address `/` redirects to it. The workflow "Site" builds the site for each pull request that changes it, and it deploys the site to GitHub Pages from `main`.

## Run the site

You need Node 22. Run these commands in this folder:

```sh
npm install
npm run dev
```

The site is then at `http://localhost:4321/roadmap/`.

This command checks the types and builds the site into `dist`:

```sh
npm run build
```

## The roadmap

The page shows the public GitHub project "Vale roadmap" of the organization `vale-atlas`: its topics, its statuses, and the title and the text of each issue. The browser of the visitor reads them from the GitHub API, so the page needs no server and no new build. To change the roadmap, change the project or the issue. To leave an issue out, give it the label `internal`.

GitHub allows 60 requests in an hour for each address without a login, and one read of the project uses three. The page stores the board in the browser and shares it between tabs. It reads GitHub again after 5 minutes, and it shows the stored board if GitHub refuses a request.

The page shows the labels of an issue as tags, except the labels that ask for a manual test. The tag `beta` comes from the milestone "Beta", not from the label. `src/scripts/github.ts` lists the hidden labels.

## The look

The pages use hard rules, square corners, and mono labels. The colors are in `src/styles/tokens.css`. Paper is the light scheme, and Stone is the dark scheme.
