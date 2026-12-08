import { chmodSync, copyFileSync, mkdirSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const manifest = resolve(root, "src-tauri/linux-key-listener/Cargo.toml");
const built = resolve(
  root,
  "src-tauri/linux-key-listener/target/release/linux-key-listener",
);
const output = resolve(root, "vendor/linux/linux-key-listener");

if (process.platform !== "linux") {
  console.error("The Linux key listener can only be built on Linux.");
  process.exit(1);
}

const result = spawnSync(
  "cargo",
  ["build", "--release", "--manifest-path", manifest],
  { stdio: "inherit" },
);

if (result.error) {
  console.error(`Could not run cargo: ${result.error.message}`);
  process.exit(1);
}
if (result.status !== 0) {
  process.exit(result.status ?? 1);
}

mkdirSync(dirname(output), { recursive: true });
copyFileSync(built, output);
chmodSync(output, 0o755);
console.log(`Built ${output}`);
