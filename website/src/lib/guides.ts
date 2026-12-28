import type { CollectionEntry } from 'astro:content';

export const DOCS_LANDING_PATH = '/docs/requirements';

export function guideSlug(entry: CollectionEntry<'docs'>): string {
  return entry.id.replace(/\.md$/, '');
}

export function sortGuides(entries: CollectionEntry<'docs'>[]): CollectionEntry<'docs'>[] {
  return [...entries].sort((a, b) => a.data.order - b.data.order);
}
