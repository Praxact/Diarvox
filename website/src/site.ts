// Release metadata for the download page. Updated at release time after
// staging the installer under website/public/downloads/ (gitignored).
export const site = {
  version: '0.1.0',
  installer: 'OffRecord_0.1.0_x64-setup.exe',
  sha256: 'cbfb6c2a0ec88a8e6c1ac2ba395c8781a1307e7fcdddb95e14a0d0642923cdca',
  minOs: 'Windows 10/11, 64-bit',
} as const;

export const installerUrl = `/downloads/${site.installer}`;
