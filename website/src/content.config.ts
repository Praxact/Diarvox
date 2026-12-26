import { defineCollection } from 'astro:content';
import { glob, type Loader } from 'astro/loaders';
import { z } from 'astro/zod';

const GITHUB_RELEASES_URL = 'https://api.github.com/repos/Praxact/Diarvox/releases?per_page=100';

interface GitHubRelease {
  tag_name: string;
  draft: boolean;
  prerelease: boolean;
  published_at: string | null;
  created_at: string;
  html_url: string;
  body: string | null;
}

const githubReleases: Loader = {
  name: 'github-releases',
  load: async ({ generateDigest, parseData, renderMarkdown, store }) => {
    const token = process.env.GITHUB_TOKEN?.trim();
    const response = await fetch(GITHUB_RELEASES_URL, {
      headers: {
        Accept: 'application/vnd.github+json',
        'User-Agent': 'diarvox-website',
        ...(token ? { Authorization: `Bearer ${token}` } : {}),
      },
    });

    if (!response.ok) {
      throw new Error(`GitHub Releases API request failed: ${response.status} ${response.statusText}`);
    }

    const releases = (await response.json()) as GitHubRelease[];
    store.clear();

    for (const release of releases) {
      if (release.draft || release.prerelease) {
        continue;
      }

      const id = release.tag_name;
      const body = release.body?.trim() || 'No release notes provided.';
      const data = await parseData({
        id,
        data: {
          version: release.tag_name.replace(/^v/, ''),
          date: (release.published_at ?? release.created_at).slice(0, 10),
          url: release.html_url,
        },
      });
      const rendered = await renderMarkdown(body);

      store.set({
        id,
        data,
        body,
        digest: generateDigest({ ...data, body }),
        rendered,
      });
    }
  },
};

const docs = defineCollection({
  loader: glob({ pattern: '**/*.md', base: './src/content/docs' }),
  schema: z.object({
    title: z.string(),
    order: z.number().default(99),
  }),
});

const changelog = defineCollection({
  loader: githubReleases,
  schema: z.object({
    version: z.string(),
    date: z.string(),
    url: z.string().url(),
  }),
});

export const collections = { docs, changelog };
