import { defineConfig } from 'astro/config';

// https://docs.astro.build/en/reference/configuration-reference/
export default defineConfig({
  site: 'https://praxact.github.io',
  base: '/Diarvox',
  server: {
    port: 5174,
  },
});
