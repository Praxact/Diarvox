import { chmodSync, mkdirSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const source = resolve(root, "src-tauri/resources/linux-system-audio-helper.c");
const output = resolve(root, "vendor/linux/linux-system-audio-helper");

if (process.platform !== "linux") {
  console.error("The Linux system-audio helper can only be built on Linux.");
  process.exit(1);
}

const packages = ["libpipewire-0.3", "glib-2.0"];
const pkgconfig = spawnSync("pkg-config", ["--exists", ...packages]);
if (pkgconfig.error) {
  console.error(
    "Could not run pkg-config. Install libpipewire-0.3-dev, libglib2.0-dev, and pkg-config.",
  );
  process.exit(1);
}
if (pkgconfig.status !== 0) {
  console.error(
    "Missing PipeWire/GLib development files. Install libpipewire-0.3-dev, libglib2.0-dev, and pkg-config.",
  );
  process.exit(1);
}

const cflags = spawnSync("pkg-config", ["--cflags", ...packages], { encoding: "utf8" });
const libs = spawnSync("pkg-config", ["--libs", ...packages], { encoding: "utf8" });
if (cflags.status !== 0 || libs.status !== 0) {
  console.error("pkg-config could not describe the PipeWire/GLib build flags.");
  process.exit(1);
}

mkdirSync(dirname(output), { recursive: true });

const compiler = process.env.CC || "cc";
const args = [
  "-O2",
  "-Wall",
  "-Wextra",
  ...splitFlags(process.env.CFLAGS),
  "-DHAVE_PIPEWIRE",
  ...splitFlags(cflags.stdout),
  "-o",
  output,
  source,
  ...splitFlags(libs.stdout),
];
const result = spawnSync(compiler, args, { stdio: "inherit" });

if (result.error) {
  console.error(`Could not run ${compiler}: ${result.error.message}`);
  process.exit(1);
}
if (result.status !== 0) {
  process.exit(result.status ?? 1);
}

chmodSync(output, 0o755);
console.log(`Built ${output}`);

function splitFlags(output) {
  return output.trim().split(/\s+/).filter(Boolean);
}
