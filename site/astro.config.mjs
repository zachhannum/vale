// @ts-check
import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';

// GitHub Pages serves the site from the repository's path.
export default defineConfig({
  site: 'https://zachhannum.github.io',
  base: '/vale/',
  trailingSlash: 'always',
  integrations: [
    starlight({
      title: 'Vale',
      description: 'A GIS for fictional worlds, for desktop, iPad, and iPhone.',
      favicon: '/favicon.svg',
      expressiveCode: {
        themes: ['github-dark', 'github-light'],
        styleOverrides: {
          borderRadius: '0',
          borderColor: 'var(--line-strong)',
          codeFontFamily: 'var(--mono)',
          uiFontFamily: 'var(--mono)',
          frames: { shadowColor: 'transparent' },
        },
      },
      customCss: [
        './src/styles/fonts.css',
        './src/styles/tokens.css',
        './src/styles/glass.css',
        './src/styles/theme.css',
      ],
      components: {
        ThemeProvider: './src/components/ThemeProvider.astro',
        ThemeSelect: './src/components/ThemeSelect.astro',
        SiteTitle: './src/components/SiteTitle.astro',
        SocialIcons: './src/components/SocialIcons.astro',
        PageTitle: './src/components/PageTitle.astro',
      },
      sidebar: [
        { label: 'Start here', items: ['start/install', 'start/first-world', 'start/the-globe'] },
        { label: 'Terrain', items: ['terrain/layers', 'terrain/brushes'] },
        { label: 'Vectors', items: ['vectors/draw', 'vectors/edit'] },
        { label: 'Atlas', items: ['atlas/pages-and-frames'] },
        { label: 'Reference', items: ['reference/shortcuts', 'reference/command-line'] },
      ],
    }),
  ],
});
