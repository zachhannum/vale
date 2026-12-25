// @ts-check
import { defineConfig } from 'astro/config';

export default defineConfig({
  site: 'https://vale.typeworks.dev',
  trailingSlash: 'always',
  // The roadmap is the only page. Remove this redirect when the site gets a
  // landing page at src/pages/index.astro.
  redirects: { '/': '/roadmap/' },
});
