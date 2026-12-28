// Release metadata. Synced from shared/app-version.json by scripts/sync-version.mjs.
export const RELEASE_TAG = 'v0.2.0';
const RELEASE_BASE = `https://github.com/Praxact/Diarvox/releases/download/${RELEASE_TAG}`;
const INSTALLER = 'Diarvox_0.2.0_x64-setup.exe';
const LINUX_APPIMAGE = 'Diarvox_0.2.0_amd64.AppImage';
const LINUX_DEB = 'Diarvox_0.2.0_amd64.deb';

export const installerUrl = `${RELEASE_BASE}/${INSTALLER}`;
export const linuxAppImageUrl = `${RELEASE_BASE}/${LINUX_APPIMAGE}`;
export const linuxDebUrl = `${RELEASE_BASE}/${LINUX_DEB}`;
export const sha256SumsUrl = `${RELEASE_BASE}/SHA256SUMS`;
export const releaseDate = 'April 3, 2026';
