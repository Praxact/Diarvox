// Syncs the app version from shared/app-version.json into every file the release
// build reads. Edit only shared/app-version.json, then run this script (or
// `npm run release:installer`, which runs it before the build).
//
// Usage:  node scripts/sync-version.mjs [--quiet]

import { readFileSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const quiet = process.argv.includes("--quiet") || process.argv.includes("-q");

const version = readVersion();
const releaseTag = `v${version}`;
const windowsInstaller = `Diarvox_${version}_x64-setup.exe`;
const linuxAppImage = `Diarvox_${version}_amd64.AppImage`;
const linuxDeb = `Diarvox_${version}_amd64.deb`;

if (!quiet) {
  console.log(`==> Syncing app version ${version} from shared/app-version.json`);
}

syncFile(
  "src-tauri/tauri.conf.json",
  /^(\s*"version"\s*:\s*")[^"]*(")/m,
  `$1${version}$2`,
);
syncFile(
  "src-tauri/Cargo.toml",
  /^(\s*version\s*=\s*")[^"]*(")/m,
  `$1${version}$2`,
);
syncFile(
  "website/src/site.ts",
  /(const RELEASE_TAG\s*=\s*')v[^']+(';)/,
  `$1${releaseTag}$2`,
);
syncFile(
  "website/src/site.ts",
  /(const INSTALLER\s*=\s*')Diarvox_[^']+_x64-setup\.exe(';)/,
  `$1${windowsInstaller}$2`,
);
syncFile(
  "website/src/site.ts",
  /(const LINUX_APPIMAGE\s*=\s*')Diarvox_[^']+_amd64\.AppImage(';)/,
  `$1${linuxAppImage}$2`,
);
syncFile(
  "website/src/site.ts",
  /(const LINUX_DEB\s*=\s*')Diarvox_[^']+_amd64\.deb(';)/,
  `$1${linuxDeb}$2`,
);

if (!quiet) {
  console.log(`    windows: ${windowsInstaller}`);
  console.log(`    linux:   ${linuxAppImage}, ${linuxDeb}`);
  console.log("");
  console.log("Version files synced. Build with: npm run release:installer");
}

function readVersion() {
  const versionFile = resolve(root, "shared/app-version.json");
  let parsed;
  try {
    parsed = JSON.parse(readFileSync(versionFile, "utf8"));
  } catch (error) {
    throw new Error(`Cannot read ${versionFile}: ${error.message}`);
  }

  const value = typeof parsed.version === "string" ? parsed.version.trim() : "";
  if (!value) {
    throw new Error('shared/app-version.json must contain a non-empty "version" string.');
  }
  if (!/^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$/.test(value)) {
    throw new Error(`shared/app-version.json version '${value}' is not a valid semantic version.`);
  }
  return value;
}

function syncFile(relativePath, pattern, replacement) {
  const path = resolve(root, relativePath);
  let text;
  try {
    text = readFileSync(path, "utf8");
  } catch (error) {
    throw new Error(`${relativePath} not found: ${error.message}`);
  }

  const matches = text.match(pattern);
  if (!matches) {
    throw new Error(`${relativePath}: expected exactly one version match, found 0.`);
  }
  if (text.match(new RegExp(pattern.source, `${pattern.flags}g`)).length !== 1) {
    throw new Error(`${relativePath}: expected exactly one version match, found more than one.`);
  }

  const updated = text.replace(pattern, replacement);
  if (updated === text) {
    if (!quiet) console.log(`    unchanged ${relativePath}`);
    return;
  }
  writeFileSync(path, updated, "utf8");
  if (!quiet) console.log(`    updated   ${relativePath}`);
}
