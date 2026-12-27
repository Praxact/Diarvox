import type { CollectionEntry } from 'astro:content';

export type ChangelogEntry = CollectionEntry<'changelog'>;

export const RELEASES_PAGE_URL = 'https://github.com/Praxact/Diarvox/releases';

const DATE_FORMATTER = new Intl.DateTimeFormat('en-US', {
  year: 'numeric',
  month: 'long',
  day: 'numeric',
  timeZone: 'UTC',
});

// Release bodies are rendered as standalone markdown, so their first heading is
// an H1. Inside the changelog those headings sit under the release version (H2).
const DEMOTED_HEADING_LEVELS: Record<number, number> = { 1: 3, 2: 4, 3: 5, 4: 6, 5: 6 };

export function sortChangelogEntries(entries: ChangelogEntry[]): ChangelogEntry[] {
  return [...entries].sort((a, b) =>
    b.data.version.localeCompare(a.data.version, undefined, { numeric: true }),
  );
}

export function formatReleaseDate(date: string): string {
  return DATE_FORMATTER.format(new Date(`${date}T00:00:00Z`));
}

export function demoteReleaseHeadings(html: string): string {
  return html.replace(/<(\/?)h([1-5])\b/g, (_match, closing: string, level: string) => {
    return `<${closing}h${DEMOTED_HEADING_LEVELS[Number(level)]}`;
  });
}
