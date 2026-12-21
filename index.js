// OpenCode plugin: passes turns and tool results to the token-eco program
// (the Rust crate in this package), which decides; this file only applies its answer:
// leave unused tools out of the request, add a note to a result that repeats a failure.
// Any error leaves the request and the result as they were.
import { spawnSync } from "node:child_process"
import { existsSync } from "node:fs"
import { homedir } from "node:os"
import { dirname, join } from "node:path"
import { fileURLToPath } from "node:url"
import { startBuildIfMissing } from "./build.js"

const TIMEOUT_MS = 1_000
// bin/token-eco is built into the package by build.js the first time the plugin loads
const packageRoot = dirname(fileURLToPath(import.meta.url))
const bundled = join(packageRoot, "bin/token-eco")
const homeProgram = join(homedir(), ".local/bin/token-eco")
const OUTPUT_TAIL = 20_000 // errors come last; the rest of a long log is not needed
const INPUT_HEAD = 2_000

// programPath(): TOKEN_ECO_BIN, else the program the package built, else ~/.local/bin
export function programPath(env = process.env, builtPath = bundled) {
  if (env.TOKEN_ECO_BIN) return env.TOKEN_ECO_BIN
  return existsSync(builtPath) ? builtPath : homeProgram
}

// ask(event): the program's reply, or {} when it is missing, slow or fails
function ask(event) {
  const program = programPath()
  const res = spawnSync(program, ["hook"], { input: JSON.stringify(event) + "\n", encoding: "utf8", timeout: TIMEOUT_MS })
  if (res.error || res.status !== 0) return {}
  return JSON.parse(res.stdout)
}

// toolSizes(tools): { name: estimated tokens }, 4 characters per token
export function toolSizes(tools) {
  return Object.fromEntries(Object.entries(tools).map(([name, def]) => [name, Math.ceil(JSON.stringify(def).length / 4)]))
}

// toolResultOf(event): what the program needs from an execute.after event. A shell
// command that exits != 0 is a completed call for OpenCode, but a failure here.
export function toolResultOf(event) {
  const exit = event.result?.metadata?.exit
  const content = event.result?.content
  const text = Array.isArray(content) ? content.map((part) => part?.text ?? "").join("\n") : content
  return {
    tool: event.tool,
    failed: event.status === "error" || (typeof exit === "number" && exit !== 0),
    input: (JSON.stringify(event.input) ?? "").slice(0, INPUT_HEAD),
    output: String((event.status === "error" ? event.error?.message : text) ?? "").slice(-OUTPUT_TAIL),
  }
}

// addNote(event, note): appended to the result, never to the system prompt: a
// change there would throw away the cache of the whole conversation
export function addNote(event, note) {
  if (event.status === "error") {
    event.error.message = `${event.error.message}\n\n${note}`
    return
  }
  const content = event.result.content ?? []
  const parts = Array.isArray(content) ? content : [{ type: "text", text: content }]
  event.result = { ...event.result, content: [...parts, { type: "text", text: note }] }
}

export default {
  id: "dotfiles.token-eco",
  async setup(ctx) {
    try {
      startBuildIfMissing({ root: packageRoot, bundled, homeProgram, env: process.env })
    } catch {
      // a failed build must not stop OpenCode: the plugin stays idle
    }
    const places = new Map() // session id -> { repo, subagent }
    const drops = new Map() // session id -> tools left out, fixed while the session lives
    const prompted = new Set() // sessions with a new prompt and no request for it yet

    async function placeOf(sessionID) {
      if (!places.has(sessionID)) {
        const session = await ctx.session.get({ sessionID })
        places.set(sessionID, { repo: session.location.directory, subagent: Boolean(session.parentID) })
      }
      return places.get(sessionID)
    }

    async function startTurn(event) {
      const id = event.sessionID
      const isNewTurn = prompted.delete(id)
      const isFirst = !drops.has(id)
      if (!isNewTurn && !isFirst) return
      if (isFirst) drops.set(id, []) // stays empty if the program fails: no change mid-session
      const reply = ask({ type: "turn", session: id, ...(await placeOf(id)), tools: toolSizes(event.tools) })
      if (isFirst) drops.set(id, reply.drop ?? [])
    }

    await ctx.session.hook("prompt", (event) => {
      prompted.add(event.sessionID)
    })
    await ctx.session.hook("context", async (event) => {
      try {
        await startTurn(event)
        for (const name of drops.get(event.sessionID)) delete event.tools[name]
      } catch {
        // the request goes out as it was
      }
    })
    await ctx.tool.hook("execute.after", async (event) => {
      try {
        const { repo } = await placeOf(event.sessionID)
        const { note } = ask({ type: "tool_result", session: event.sessionID, repo, ...toolResultOf(event) })
        if (note) addNote(event, note)
      } catch {
        // the result stays as it was
      }
    })
  },
}
