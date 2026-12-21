// Tests for index.js with a stub OpenCode context and a fake program (the Rust
// program has its own tests: cargo test). Run: npm test
import assert from "node:assert/strict"
import { chmodSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { homedir, tmpdir } from "node:os"
import { join } from "node:path"
import plugin, { addNote, programPath, toolResultOf, toolSizes } from "../index.js"

const tmp = mkdtempSync(join(tmpdir(), "token-eco-plugin-"))
process.on("exit", () => rmSync(tmp, { recursive: true, force: true }))

// FakeProgram: stands in for the token-eco binary; logs each event, answers `reply`
class FakeProgram {
  constructor(name, reply, exit = 0) {
    this.log = join(tmp, `${name}.log`)
    this.path = join(tmp, name)
    writeFileSync(this.path, `#!/bin/sh\ncat >> '${this.log}'\nprintf '%s\\n' '${reply}'\nexit ${exit}\n`)
    chmodSync(this.path, 0o755)
    process.env.TOKEN_ECO_BIN = this.path
  }
  events() {
    return existsSync(this.log) ? readFileSync(this.log, "utf8").trim().split("\n").map((l) => JSON.parse(l)) : []
  }
}

// FakeOpenCode: collects the plugin's hooks and answers session.get
class FakeOpenCode {
  hooks = {}
  session = {
    hook: async (name, cb) => void (this.hooks[name] = cb),
    get: async ({ sessionID }) => ({ location: { directory: "/repo" }, parentID: sessionID.startsWith("child") ? "s0" : undefined }),
  }
  tool = { hook: async (name, cb) => void (this.hooks[name] = cb) }
  async request(sessionID, tools = { shell: { d: "x" }, websearch: { d: "y" } }) {
    const event = { sessionID, tools, system: [] }
    await this.hooks.context(event)
    return Object.keys(event.tools)
  }
  async after(event) {
    await this.hooks["execute.after"](event)
    return event
  }
}
async function load() {
  const host = new FakeOpenCode()
  await plugin.setup(host)
  return host
}
const failedShell = () => ({
  sessionID: "s1", tool: "shell", status: "completed", input: { command: "make" },
  result: { content: [{ type: "text", text: "boom" }, { type: "text", text: "Exit code: 2" }], metadata: { exit: 2 } },
})

const tests = []
const test = (name, body) => tests.push([name, body])

test("the program is the one named by TOKEN_ECO_BIN, then the built one, then ~/.local/bin", () => {
  const built = new FakeProgram("built", "{}").path
  assert.equal(programPath({ TOKEN_ECO_BIN: "/x/named" }, built), "/x/named")
  assert.equal(programPath({}, built), built)
  assert.equal(programPath({}, join(tmp, "not-built")), join(homedir(), ".local/bin/token-eco"))
})

test("tools the program names leave every request of the session", async () => {
  const program = new FakeProgram("drop", '{"drop":["websearch"]}')
  const host = await load()
  await host.hooks.prompt({ sessionID: "s1" })
  assert.deepEqual(await host.request("s1"), ["shell"])
  assert.deepEqual(await host.request("s1"), ["shell"])
  assert.equal(program.events().length, 1, "one question per turn, not per request")
  assert.deepEqual(program.events()[0], { type: "turn", session: "s1", repo: "/repo", subagent: false, tools: { shell: 3, websearch: 3 } })
})

test("a new prompt is a new turn, and the tool set stays fixed", async () => {
  new FakeProgram("fixed-a", '{"drop":["websearch"]}')
  const host = await load()
  await host.hooks.prompt({ sessionID: "s1" })
  await host.request("s1")
  const program = new FakeProgram("fixed-b", "{}")
  await host.hooks.prompt({ sessionID: "s1" })
  assert.deepEqual(await host.request("s1"), ["shell"])
  assert.equal(program.events()[0].type, "turn")
})

test("a program that fails on the first turn cannot change the tools later", async () => {
  new FakeProgram("late-a", "", 1)
  const host = await load()
  await host.hooks.prompt({ sessionID: "s1" })
  assert.deepEqual(await host.request("s1"), ["shell", "websearch"])
  new FakeProgram("late-b", '{"drop":["websearch"]}')
  await host.hooks.prompt({ sessionID: "s1" })
  assert.deepEqual(await host.request("s1"), ["shell", "websearch"])
})

test("a subagent's session is marked as one", async () => {
  const program = new FakeProgram("child", "{}")
  const host = await load()
  await host.request("child1")
  assert.equal(program.events()[0].subagent, true)
})

test("the note goes at the end of a completed result", async () => {
  const program = new FakeProgram("note", '{"note":"NOTE"}')
  const event = await (await load()).after(failedShell())
  assert.deepEqual(event.result.content.map((p) => p.text), ["boom", "Exit code: 2", "NOTE"])
  assert.equal(event.result.metadata.exit, 2)
  const { failed, output, input } = program.events()[0]
  assert.deepEqual({ failed, output, input }, { failed: true, output: "boom\nExit code: 2", input: '{"command":"make"}' })
})

test("the note goes in the message of a failed call", () => {
  const event = { status: "error", error: { message: "not found" } }
  addNote(event, "NOTE")
  assert.equal(event.error.message, "not found\n\nNOTE")
})

test("plain text results take a note too", () => {
  const event = { status: "completed", result: { content: "text" } }
  addNote(event, "NOTE")
  assert.deepEqual(event.result.content.map((p) => p.text), ["text", "NOTE"])
})

test("exit 0 and calls without an exit code are not failures", () => {
  assert.equal(toolResultOf({ tool: "shell", status: "completed", result: { metadata: { exit: 0 } } }).failed, false)
  assert.equal(toolResultOf({ tool: "read", status: "completed", result: { content: "error" } }).failed, false)
  assert.equal(toolResultOf({ tool: "read", status: "error", error: { message: "gone" } }).output, "gone")
})

test("tool sizes are estimated at 4 characters per token", () => {
  assert.deepEqual(toolSizes({ a: { d: "12345" } }), { a: 4 })
})

for (const [name, path] of [["missing", join(tmp, "none")], ["not answering JSON", new FakeProgram("junk", "junk").path]]) {
  test(`a program ${name} changes nothing`, async () => {
    process.env.TOKEN_ECO_BIN = path
    const host = await load()
    assert.deepEqual(await host.request("s1"), ["shell", "websearch"])
    assert.deepEqual(await host.after(failedShell()), failedShell())
  })
}

let fails = 0
for (const [name, body] of tests) {
  try {
    await body()
    console.log(`ok    ${name}`)
  } catch (e) {
    console.log(`FAIL  ${name}: ${e.message}`)
    fails++
  }
}
if (fails === 0) console.log("all tests passed")
else { console.log(`${fails} test(s) failed`); process.exit(1) }
