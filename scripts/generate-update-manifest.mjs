// Generates the release metadata manifest the app reads to detect updates.
// The release workflow publishes it as the `latest.json` asset of every GitHub
// Release, so the app can fetch it from /releases/latest/download/latest.json.
//
// Usage:
//   node scripts/generate-update-manifest.mjs \
//     --version 0.3.0 --tag v0.3.0 --out release-assets/latest.json [--date 2026-12-30]

import { writeFileSync } from "node:fs";
import { resolve } from "node:path";

const REPOSITORY_URL = "https://github.com/Praxact/Diarvox";
const VERSION_PATTERN = /^\d+\.\d+\.\d+$/;
const DATE_PATTERN = /^\d{4}-\d{2}-\d{2}$/;
const KNOWN_FLAGS = new Set(["--version", "--tag", "--out", "--date"]);

const args = parseArgs(process.argv.slice(2));
const version = requireArg(args, "--version");
const tag = requireArg(args, "--tag");
const out = requireArg(args, "--out");
const date = args["--date"] ?? new Date().toISOString().slice(0, 10);

if (!VERSION_PATTERN.test(version)) {
  fail(`--version '${version}' must be X.Y.Z.`);
}
if (tag !== `v${version}`) {
  fail(`--tag '${tag}' must equal v${version}.`);
}
if (!isValidDate(date)) {
  fail(`--date '${date}' must be a YYYY-MM-DD calendar date.`);
}

const downloadBase = `${REPOSITORY_URL}/releases/download/${tag}`;
const manifest = {
  version,
  date,
  notesUrl: `${REPOSITORY_URL}/releases/tag/${tag}`,
  platforms: {
    "windows-x86_64": {
      downloadUrl: `${downloadBase}/Diarvox_${version}_x64-setup.exe`,
    },
    "linux-x86_64": {
      downloadUrl: `${downloadBase}/Diarvox_${version}_amd64.AppImage`,
      alternateDownloadUrl: `${downloadBase}/Diarvox_${version}_amd64.deb`,
    },
  },
};

const outPath = resolve(out);
try {
  writeFileSync(outPath, `${JSON.stringify(manifest, null, 2)}\n`, "utf8");
} catch (error) {
  fail(`Cannot write ${outPath}: ${error.message}`);
}
console.log(`Generated ${outPath} for ${tag}`);

function parseArgs(argv) {
  const parsed = {};
  for (let index = 0; index < argv.length; index += 2) {
    const flag = argv[index];
    const value = argv[index + 1];
    if (!KNOWN_FLAGS.has(flag)) {
      fail(`Unknown argument '${flag}'.`);
    }
    if (value === undefined || value.startsWith("--")) {
      fail(`Missing value for ${flag}.`);
    }
    if (flag in parsed) {
      fail(`Duplicate argument '${flag}'.`);
    }
    parsed[flag] = value;
  }
  return parsed;
}

function requireArg(args, flag) {
  const value = args[flag]?.trim();
  if (!value) {
    fail(`${flag} is required.`);
  }
  return value;
}

function isValidDate(value) {
  if (!DATE_PATTERN.test(value)) {
    return false;
  }
  const parsed = new Date(`${value}T00:00:00Z`);
  return !Number.isNaN(parsed.getTime()) && parsed.toISOString().slice(0, 10) === value;
}

function fail(message) {
  console.error(`generate-update-manifest: ${message}`);
  process.exit(1);
}
