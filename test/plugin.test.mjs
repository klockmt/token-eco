import assert from "node:assert/strict"
import { EventEmitter } from "node:events"
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, utimesSync, writeFileSync } from "node:fs"
import { homedir, tmpdir } from "node:os"
import { dirname, join } from "node:path"
import plugin, { addNote, programPath, toolResultOf, toolSizes } from "../index.js"
import { startBuildIfMissing } from "../build.js"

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

// FakeCargo: stands in for `cargo install`. mode "build" writes the program into --root/bin,
// "fail" exits 1, "missing" emits the error Node gives when cargo is not on PATH.
class FakeCargo {
  calls = []
  constructor(mode) {
    this.mode = mode
  }
  spawn = (command, args) => {
    this.calls.push([command, args])
    const child = new EventEmitter()
    child.stderr = new EventEmitter()
    queueMicrotask(() => {
      if (this.mode === "fail") child.stderr.emit("data", "warning: x\nerror: could not compile `token-eco`\n")
      if (this.mode === "missing") {
        child.emit("error", Object.assign(new Error("spawn cargo ENOENT"), { code: "ENOENT" }))
        return
      }
      if (this.mode === "build") {
        const bin = join(args[args.indexOf("--root") + 1], "bin")
        mkdirSync(bin, { recursive: true })
        writeFileSync(join(bin, "token-eco"), "#!/bin/sh\n")
      }
      child.emit("exit", this.mode === "fail" ? 1 : 0)
    })
    return child
  }
}
// buildPaths(name): a fresh package folder and the paths the plugin would use
function buildPaths(name) {
  const root = join(tmp, name)
  mkdirSync(root, { recursive: true })
  return { root, bundled: join(root, "bin/token-eco"), homeProgram: join(tmp, `${name}-home-token-eco`) }
}
const finished = (child) => new Promise((resolve) => child.on("exit", resolve).on("error", resolve))
const test = (name, body) => tests.push([name, body])

test("the program is the one named by TOKEN_ECO_BIN, then the built one, then ~/.local/bin", () => {
  const built = new FakeProgram("built", "{}").path
  assert.equal(programPath({ TOKEN_ECO_BIN: "/x/named" }, built), "/x/named")
  assert.equal(programPath({}, built), built)
  assert.equal(programPath({}, join(tmp, "not-built")), join(homedir(), ".local/bin/token-eco"))
})

test("the first load builds the program when none is installed", async () => {
  const paths = buildPaths("build")
  const cargo = new FakeCargo("build")
  const child = startBuildIfMissing({ ...paths, env: {}, spawn: cargo.spawn, log: () => {} })
  await finished(child)
  assert.equal(cargo.calls.length, 1)
  assert.deepEqual(cargo.calls[0].slice(0, 2), ["cargo", ["install", "--path", paths.root, "--root", paths.root, "--locked", "--quiet"]])
  assert.equal(existsSync(paths.bundled), true, "the program is in bin/")
  assert.equal(existsSync(join(paths.root, "bin/.building")), false, "the lock is released")
})

test("nothing is built when a program is set, built or installed at ~/.local/bin", () => {
  const paths = buildPaths("skip")
  const cargo = new FakeCargo("build")
  const options = { ...paths, spawn: cargo.spawn, log: () => {} }
  assert.equal(startBuildIfMissing({ ...options, env: { TOKEN_ECO_BIN: "/x" } }), null)
  writeFileSync(paths.homeProgram, "#!/bin/sh\n")
  assert.equal(startBuildIfMissing({ ...options, env: {} }), null)
  rmSync(paths.homeProgram)
  mkdirSync(dirname(paths.bundled), { recursive: true })
  writeFileSync(paths.bundled, "#!/bin/sh\n")
  assert.equal(startBuildIfMissing({ ...options, env: {} }), null)
  assert.equal(cargo.calls.length, 0)
})

test("a second load does not start a build while the first one runs", async () => {
  const paths = buildPaths("locked")
  const cargo = new FakeCargo("build")
  const options = { ...paths, env: {}, spawn: cargo.spawn, log: () => {} }
  const first = startBuildIfMissing(options)
  assert.equal(startBuildIfMissing(options), null)
  await finished(first)
  assert.equal(cargo.calls.length, 1)
})

test("a lock left by a killed build does not block the next one", async () => {
  const paths = buildPaths("stale")
  mkdirSync(dirname(paths.bundled), { recursive: true })
  writeFileSync(join(paths.root, "bin/.building"), "")
  const old = new Date(Date.now() - 16 * 60_000)
  utimesSync(join(paths.root, "bin/.building"), old, old)
  const cargo = new FakeCargo("build")
  await finished(startBuildIfMissing({ ...paths, env: {}, spawn: cargo.spawn, log: () => {} }))
  assert.equal(existsSync(paths.bundled), true)
})

test("without cargo the plugin stays idle and says so", async () => {
  const paths = buildPaths("nocargo")
  const messages = []
  await finished(startBuildIfMissing({ ...paths, env: {}, spawn: new FakeCargo("missing").spawn, log: (m) => messages.push(m) }))
  assert.equal(existsSync(paths.bundled), false)
  assert.equal(existsSync(join(paths.root, "bin/.building")), false, "the lock is released")
  assert.match(messages[0], /cannot run cargo/)
})

test("a failed build is reported and releases the lock", async () => {
  const paths = buildPaths("failed")
  const messages = []
  await finished(startBuildIfMissing({ ...paths, env: {}, spawn: new FakeCargo("fail").spawn, log: (m) => messages.push(m) }))
  assert.equal(existsSync(join(paths.root, "bin/.building")), false)
  assert.match(messages[0], /the build failed, so the plugin stays idle\. cargo said: .*error: could not compile/)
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
