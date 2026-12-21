// Builds the token-eco program with cargo the first time the plugin loads and no
// program is installed. npm does not run install scripts in OpenCode's installs
// (checked on OpenCode 2.6.4, 2026-12-21), so the plugin does the build itself.
// Without cargo, or when a build is already running, nothing happens.
import { spawn as spawnChild } from "node:child_process"
import { closeSync, existsSync, mkdirSync, openSync, statSync, unlinkSync } from "node:fs"
import { dirname, join } from "node:path"

// The end of cargo's stderr, kept so a failed build can say why.
const STDERR_TAIL_CHARS = 2_000
// A lock older than this was left by a killed process, not by a build still running.
const STALE_LOCK_MS = 15 * 60_000

// takeLock(lock): true when this process now holds the lock
function takeLock(lock) {
  try {
    closeSync(openSync(lock, "wx"))
    return true
  } catch (error) {
    if (error.code !== "EEXIST") throw error
    if (Date.now() - statSync(lock).mtimeMs < STALE_LOCK_MS) return false
    unlinkSync(lock)
    return takeLock(lock)
  }
}

// startBuildIfMissing({ root, bundled, homeProgram, env, spawn, log }): starts
// `cargo install` into root/bin when no program is set, built or in ~/.local/bin.
// Returns the child process, or null when nothing was started.
export function startBuildIfMissing({ root, bundled, homeProgram, env, spawn = spawnChild, log = console.error }) {
  if (env.TOKEN_ECO_BIN || existsSync(bundled) || existsSync(homeProgram)) return null
  const lock = join(dirname(bundled), ".building")
  mkdirSync(dirname(bundled), { recursive: true })
  if (!takeLock(lock)) return null
  const release = () => unlinkSync(lock)
  const child = spawn("cargo", ["install", "--path", root, "--root", root, "--locked", "--quiet"], { stdio: ["ignore", "ignore", "pipe"] })
  child.on("error", (error) => {
    release()
    log(`token-eco: cannot run cargo (${error.code ?? error.message}); the plugin stays idle until a program is installed`)
  })
  let stderr = ""
  child.stderr.on("data", (chunk) => {
    stderr = (stderr + chunk).slice(-STDERR_TAIL_CHARS)
  })
  child.on("exit", (code) => {
    release()
    if (code === 0) return
    const lastLines = stderr.trim().split("\n").slice(-3).join(" | ")
    log(`token-eco: the build failed, so the plugin stays idle. cargo said: ${lastLines || "(nothing)"}`)
  })
  return child
}
