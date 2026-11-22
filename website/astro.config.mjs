import { defineConfig } from 'astro/config';

// https://docs.astro.build/en/reference/configuration-reference/
export default defineConfig({
  site: 'https://diarvox.app',
  server: {
    port: 5174,
  },
});
