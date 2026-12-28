import { DOCS_LANDING_PATH } from './guides';
import { withBase } from './paths';

export interface NavItem {
  href: string;
  label: string;
  external?: boolean;
}

export const globalNav: NavItem[] = [
  { href: withBase('/'), label: 'Home' },
  { href: withBase(DOCS_LANDING_PATH), label: 'Docs' },
  { href: withBase('/changelog'), label: 'Changelog' },
  { href: withBase('/privacy'), label: 'Privacy' },
];

export const footerNav: NavItem[] = [
  ...globalNav,
  { href: 'https://github.com/Praxact/Diarvox', label: 'GitHub', external: true },
  { href: 'https://github.com/Praxact/Diarvox/issues', label: 'Issues', external: true },
  {
    href: 'https://github.com/Praxact/Diarvox/blob/main/LICENSE',
    label: 'MIT License',
    external: true,
  },
  {
    href: 'https://github.com/Praxact/Diarvox/security/policy',
    label: 'Security',
    external: true,
  },
];
