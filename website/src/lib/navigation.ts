import { withBase } from './paths';

export interface NavItem {
  href: string;
  label: string;
  external?: boolean;
}

export const globalNav: NavItem[] = [
  { href: withBase('/'), label: 'Home' },
  { href: withBase('/changelog'), label: 'Changelog' },
];

export const footerNav: NavItem[] = [
  ...globalNav,
  { href: 'https://github.com/Praxact/Diarvox', label: 'GitHub', external: true },
  { href: 'https://github.com/Praxact/Diarvox/releases', label: 'Releases', external: true },
  { href: 'https://github.com/Praxact/Diarvox/issues', label: 'Issues', external: true },
  {
    href: 'https://github.com/Praxact/Diarvox/blob/main/LICENSE',
    label: 'MIT License',
    external: true,
  },
];
