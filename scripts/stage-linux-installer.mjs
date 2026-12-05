// Stages the freshly-built Linux bundles into the website's downloads folder,
// writes SHA256SUMS, and verifies the copies byte-for-byte. Run after
// `npm run tauri build -- --bundles appimage,deb`.
//
// Usage:  node scripts/stage-linux-installer.mjs

import { createHash } from "node:crypto";
import {
  chmodSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { basename, dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const version = readVersion();
const expected = [
  { file: `Diarvox_${version}_amd64.AppImage`, dir: "appimage", mode: 0o755 },
  { file: `diarvox_${version}_amd64.deb`, dir: "deb", mode: 0o644 },
];

const bundleRoot = resolve(root, "src-tauri/target/release/bundle");
const staged = resolve(root, "website/public/downloads/linux");
const checksums = resolve(staged, "SHA256SUMS");

console.log(`==> Staging Linux ${version} bundles`);
const resolved = expected.map((artifact) => ({
  ...artifact,
  source: findArtifact(artifact.dir, artifact.file),
}));
for (const artifact of resolved) {
  console.log(`    built: ${artifact.file} (${megabytes(artifact.source)} MB)`);
}

mkdirSync(staged, { recursive: true });

for (const artifact of resolved) {
  const { source } = artifact;
  const destination = resolve(staged, artifact.file);
  copyFileSync(source, destination);
  chmodSync(destination, artifact.mode);

  const sourceHash = sha256(source);
  const destinationHash = sha256(destination);
  if (sourceHash !== destinationHash) {
    throw new Error(`Staged copy of ${artifact.file} does not match the built artifact.`);
  }
  console.log(`    sha256 ${artifact.file}: ${sourceHash}`);
}

const expectedNames = new Set(expected.map((artifact) => artifact.file));
for (const entry of readdirSync(staged)) {
  if (expectedNames.has(entry) || entry === "SHA256SUMS") continue;
  if (!/\.(AppImage|deb|sha256|asc)$/i.test(entry)) continue;
  console.log(`    removing stale ${entry}`);
  rmSync(resolve(staged, entry), { force: true });
}

const lines = expected.map(
  (artifact) => `${sha256(resolve(staged, artifact.file))}  ${artifact.file}`,
);
writeFileSync(checksums, `${lines.join("\n")}\n`, "utf8");
console.log(`    wrote ${basename(checksums)}`);

console.log("");
console.log(`Staged Linux downloads in ${staged}`);
console.log("Verify with: cd website/public/downloads/linux && sha256sum -c SHA256SUMS");

function readVersion() {
  const versionFile = resolve(root, "shared/app-version.json");
  const parsed = JSON.parse(readFileSync(versionFile, "utf8"));
  const value = typeof parsed.version === "string" ? parsed.version.trim() : "";
  if (!value) {
    throw new Error('shared/app-version.json must contain a non-empty "version" string.');
  }
  return value;
}

function findArtifact(bundleDir, expectedFile) {
  const directory = resolve(bundleRoot, bundleDir);
  if (!existsSync(directory)) {
    throw new Error(
      `${bundleDir} bundle directory is missing. Run: npm run tauri build -- --bundles appimage,deb`,
    );
  }

  const extension = expectedFile.endsWith(".AppImage") ? ".AppImage" : ".deb";
  const candidates = readdirSync(directory).filter((entry) => entry.endsWith(extension));
  if (candidates.length !== 1) {
    throw new Error(
      `Expected exactly one ${extension} in ${directory}, found ${candidates.length}.`,
    );
  }
  if (candidates[0] !== expectedFile) {
    throw new Error(
      `Unexpected bundle filename '${candidates[0]}'; expected '${expectedFile}'. ` +
        "Update scripts/stage-linux-installer.mjs and website/src/site.ts if Tauri changed the name.",
    );
  }

  const path = resolve(directory, candidates[0]);
  if (!statSync(path).isFile()) {
    throw new Error(`${path} is not a file.`);
  }
  return path;
}

function sha256(path) {
  return createHash("sha256").update(readFileSync(path)).digest("hex");
}

function megabytes(path) {
  return (statSync(path).size / (1024 * 1024)).toFixed(1);
}
