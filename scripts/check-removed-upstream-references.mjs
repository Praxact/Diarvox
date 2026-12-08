import { execFileSync } from "node:child_process"

// Split the needles so this audit does not match its own source text.
const needles = [
  ["open", "whis"].join(""),
  ["linux-system-", "audio-helper"].join(""),
  ["build:linux-system-", "audio"].join(""),
  ["build-linux-system-", "audio"].join(""),
]

const args = [
  "grep",
  "-n",
  "-i",
  "-F",
  ...needles.flatMap((needle) => ["-e", needle]),
  "--",
  ".",
  ":(exclude).project",
]

try {
  const output = execFileSync("git", args, { encoding: "utf8" })
  console.error(
    "Removed upstream or helper references remain outside .project/:\n" + output
  )
  process.exit(1)
} catch (error) {
  if (error.status === 1) {
    console.log(
      "No removed upstream or helper references found outside .project/."
    )
    process.exit(0)
  }

  console.error(error.stderr || error.message)
  process.exit(error.status ?? 1)
}
