import { defineConfig } from 'astro/config';

// https://docs.astro.build/en/reference/configuration-reference/
// fallow-ignore-next-line unused-export
export default defineConfig({
  site: 'https://offrecord.app',
  server: {
    port: 5174,
  },
});
