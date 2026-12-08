import {
  accessSync,
  chmodSync,
  constants as fsConstants,
  copyFileSync,
  mkdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { spawnSync } from "node:child_process";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const stage = resolve(root, "vendor/linux/pulse-tools");
const libDir = join(stage, "lib");
const licenseDir = join(stage, "licenses");
const tools = ["parec", "pactl"];
const toolDir = "/usr/bin";
const glibcRuntime = [
  /^ld-linux/,
  /^linux-vdso/,
  /^libc\.so/,
  /^libm\.so/,
  /^libmvec\.so/,
  /^libpthread\.so/,
  /^libdl\.so/,
  /^librt\.so/,
  /^libutil\.so/,
  /^libresolv\.so/,
  /^libnsl\.so/,
  /^libnss_/,
  /^libanl\.so/,
  /^libBrokenLocale\.so/,
  /^libthread_db\.so/,
];

if (process.platform !== "linux") {
  console.error("The PulseAudio tools can only be staged on Linux.");
  process.exit(1);
}

function run(command, args, options = {}) {
  const result = spawnSync(command, args, {
    encoding: "utf8",
    ...options,
  });
  if (result.error) {
    throw new Error(`Could not run ${command}: ${result.error.message}`);
  }
  if (result.status !== 0) {
    throw new Error(
      `${command} ${args.join(" ")} failed: ${(result.stderr || "").trim()}`,
    );
  }
  return result.stdout ?? "";
}

function requireExecutable(path) {
  try {
    accessSync(path, fsConstants.X_OK);
  } catch {
    throw new Error(
      `${path} is missing; install pulseaudio-utils on the build host.`,
    );
  }
}

function parseLdd(path) {
  const output = run("ldd", [path]);
  const dependencies = [];
  for (const rawLine of output.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (
      !line ||
      line.startsWith("linux-vdso") ||
      line.includes("statically linked") ||
      line.includes("not a dynamic executable")
    ) {
      continue;
    }
    if (line.includes("=> not found")) {
      throw new Error(`Unresolved dependency for ${path}: ${line}`);
    }
    const found = line.match(/=>\s+(\/\S+)\s+\(/);
    if (found) {
      dependencies.push(found[1]);
    } else if (line.startsWith("/")) {
      dependencies.push(line.split(/\s+/)[0]);
    }
  }
  return dependencies;
}

function isGlibcRuntime(name) {
  return glibcRuntime.some((pattern) => pattern.test(name));
}

function packageFor(library) {
  const candidates = [library];
  try {
    const resolved = realpathSync(library);
    if (!candidates.includes(resolved)) {
      candidates.push(resolved);
    }
  } catch {
    // Keep the ldd path when it cannot be resolved.
  }
  for (const candidate of candidates) {
    try {
      const output = run("dpkg", ["-S", candidate]);
      const packageName = output.split(":")[0]?.trim();
      if (packageName) {
        return packageName;
      }
    } catch {
      // Try the next path spelling.
    }
  }
  return "unknown";
}

function packageMetadata(packageName) {
  if (packageName === "unknown") {
    return { version: "unknown", homepage: "" };
  }
  try {
    const [version, homepage] = run("dpkg-query", [
      "-W",
      "-f=${Version}\t${Homepage}",
      packageName,
    ]).split("\t");
    return { version: version || "unknown", homepage: homepage ?? "" };
  } catch {
    return { version: "unknown", homepage: "" };
  }
}

function licenseIds(packageName) {
  if (packageName === "unknown") {
    return [];
  }
  const copyright = `/usr/share/doc/${packageName}/copyright`;
  try {
    const text = readFileSync(copyright, "utf8");
    const ids = [...text.matchAll(/^License:\s*(.+)$/gm)]
      .map((match) => match[1].trim())
      .filter(Boolean);
    return [...new Set(ids)];
  } catch {
    return [];
  }
}

function copyCopyright(packageName) {
  if (packageName === "unknown") {
    return null;
  }
  const source = `/usr/share/doc/${packageName}/copyright`;
  const target = join(licenseDir, `${packageName}.copyright`);
  try {
    accessSync(source, fsConstants.R_OK);
    copyFileSync(source, target);
    return target;
  } catch {
    return null;
  }
}

function sourceUrl(packageName, homepage) {
  if (homepage) {
    return homepage;
  }
  return `https://packages.ubuntu.com/jammy/${packageName}`;
}

function describe(packageName, item) {
  const metadata = packageMetadata(packageName);
  const ids = licenseIds(packageName);
  const copyright = copyCopyright(packageName);
  const license = ids.length > 0 ? ids.join(", ") : "see package copyright";
  const copyrightLine = copyright
    ? ` (full text: licenses/${basename(copyright)})`
    : "";
  return [
    `- \`${item}\` (package \`${packageName}\`, version \`${metadata.version}\`)`,
    `  - Source: ${sourceUrl(packageName, metadata.homepage)}`,
    `  - License: ${license}${copyrightLine}`,
  ].join("\n");
}

rmSync(stage, { recursive: true, force: true });
mkdirSync(libDir, { recursive: true });
mkdirSync(licenseDir, { recursive: true });

const seen = new Set();
const libraries = new Map();
const queue = [];

for (const tool of tools) {
  const source = join(toolDir, tool);
  requireExecutable(source);
  const target = join(stage, tool);
  copyFileSync(source, target);
  chmodSync(target, 0o755);
  queue.push(source);
}

while (queue.length > 0) {
  const library = queue.shift();
  for (const dependency of parseLdd(library)) {
    const name = basename(dependency);
    if (isGlibcRuntime(name) || seen.has(name)) {
      continue;
    }
    seen.add(name);
    const target = join(libDir, name);
    copyFileSync(dependency, target);
    chmodSync(target, 0o644);
    libraries.set(name, packageFor(dependency));
    queue.push(dependency);
  }
}

const licenseSource = "/usr/share/common-licenses/LGPL-2.1";
try {
  accessSync(licenseSource, fsConstants.R_OK);
} catch {
  throw new Error(`${licenseSource} is missing; install base-files on the build host.`);
}
copyFileSync(licenseSource, join(stage, "LICENSE.LGPL-2.1"));

const packages = new Map([["pulseaudio-utils", tools]]);
for (const [library, packageName] of libraries) {
  const entries = packages.get(packageName) ?? [];
  entries.push(`lib/${library}`);
  packages.set(packageName, entries);
}

const notices = [
  "# Third-party notices: bundled PulseAudio tools",
  "",
  "The Diarvox AppImage stages `parec` and `pactl` from the Ubuntu 22.04 build host.",
  "The `.deb` relies on the `pulseaudio-utils` package instead.",
  "",
  `Bundled files: ${tools.map((tool) => `\`${tool}\``).join(", ")}, ` +
    `${libraries.size} shared libraries, and this notice set.`,
  "",
  "## Components",
  "",
  ...[...packages.entries()].map(([packageName, items]) =>
    describe(packageName, items.join("`, `")),
  ),
  "",
  "## License texts",
  "",
  "- `LICENSE.LGPL-2.1`: LGPL-2.1 text used by PulseAudio and several libraries.",
  "- `licenses/*.copyright`: Ubuntu package copyright files for each component.",
  "",
  "## Source code",
  "",
  "The corresponding source for each bundled component is available at the",
  "upstream URL listed above and from the Ubuntu 22.04 source archive.",
  "Browse https://packages.ubuntu.com/jammy/<package> or run",
  "`apt-get source <package>` on Ubuntu 22.04.",
  "",
].join("\n");

writeFileSync(join(stage, "THIRD_PARTY_NOTICES.md"), notices);
console.log(`Staged ${tools.join(", ")} and ${libraries.size} libraries in ${stage}`);
