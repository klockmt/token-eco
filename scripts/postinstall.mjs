// Builds the token-eco program into bin/ when cargo is installed. It never fails the
// install: without Rust the plugin stays idle, and `npm rebuild token-eco` tries again.
import { spawnSync } from "node:child_process"
import { dirname, join } from "node:path"
import { fileURLToPath } from "node:url"

const root = join(dirname(fileURLToPath(import.meta.url)), "..")
const cargo = spawnSync("cargo", ["--version"], { encoding: "utf8" })
if (cargo.error || cargo.status !== 0) {
  console.log("token-eco: cargo not found, so the program is not built and the plugin stays idle. Install Rust, then run: npm rebuild token-eco")
  process.exit(0)
}
const build = spawnSync("cargo", ["install", "--path", root, "--root", root, "--locked", "--quiet"], { stdio: "inherit" })
if (build.status !== 0) console.log("token-eco: the build failed, so the plugin stays idle. See the output above.")
process.exit(0)
