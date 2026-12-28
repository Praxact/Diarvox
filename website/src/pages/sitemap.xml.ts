import type { APIRoute } from 'astro';
import type { CollectionEntry } from 'astro:content';
import { getCollection } from 'astro:content';
import { withBase } from '../lib/paths';
import { guideSlug } from '../lib/guides';

const STATIC_ROUTES = ['/', '/changelog/', '/privacy/'];

export const GET: APIRoute = async ({ site }) => {
  if (!site) {
    throw new Error('Set `site` in astro.config.mjs to generate the sitemap.');
  }

  const entries = await getCollection('docs');
  const guideRoutes = entries.map((entry: CollectionEntry<'docs'>) => `/docs/${guideSlug(entry)}/`);
  const routes = [...new Set([...STATIC_ROUTES, ...guideRoutes])].sort();

  const urls = routes
    .map((route) => `  <url>\n    <loc>${new URL(withBase(route), site).href}</loc>\n  </url>`)
    .join('\n');

  const xml = `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${urls}\n</urlset>\n`;

  return new Response(xml, {
    headers: { 'Content-Type': 'application/xml; charset=utf-8' },
  });
};
