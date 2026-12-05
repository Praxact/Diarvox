import { chmodSync, mkdirSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const source = resolve(root, "src-tauri/resources/linux-key-listener.c");
const output = resolve(root, "vendor/linux/linux-key-listener");

if (process.platform !== "linux") {
  console.error("The Linux key listener can only be built on Linux.");
  process.exit(1);
}

mkdirSync(dirname(output), { recursive: true });

const compiler = process.env.CC || "cc";
const result = spawnSync(
  compiler,
  ["-O2", "-Wall", "-Wextra", ...splitFlags(process.env.CFLAGS), "-o", output, source],
  { stdio: "inherit" },
);

if (result.error) {
  console.error(`Could not run ${compiler}: ${result.error.message}`);
  process.exit(1);
}
if (result.status !== 0) {
  process.exit(result.status ?? 1);
}

chmodSync(output, 0o755);
console.log(`Built ${output}`);

function splitFlags(value) {
  return (value ?? "").trim().split(/\s+/).filter(Boolean);
}
