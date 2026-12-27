const base = import.meta.env.BASE_URL.replace(/\/+$/, '');

export function withBase(path: string): string {
  return `${base}${path === '/' ? '/' : path}`;
}

export function normalizePath(path: string): string {
  return path.replace(/\/+$/, '') || '/';
}

export function isCurrentPath(currentPath: string, href: string): boolean {
  return normalizePath(currentPath) === normalizePath(href);
}
