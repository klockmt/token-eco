# token-eco

An OpenCode plugin that cuts a little waste from coding sessions, after two
ideas of Microsoft's TokenEconomizer (MIT; this is a separate implementation,
not its code):

- **Tool pruning.** A tool that a repository's sessions never use still costs
  its definition on every request. After 10 unused prompts over at least 2
  sessions, or 5 unused sessions, it is left out of new sessions there.
- **Failure-loop notes.** When the same failure comes back a third time in one
  turn, the model gets one note at the end of that tool result: change the
  approach, or ask the user. Nothing is ever blocked.

**Status:** version 0.1.0, on trial. In the author's real sessions the expected
saving is about 1-2% of cost; it is not measured yet. Only OpenCode is supported.

## Install

Add the package to the `plugin` list of `~/.config/opencode/opencode.json`:

```json
{ "plugins": ["token-eco"] }
```

The plugin needs the program, which is built with `cargo` (Rust, for example
through `rustup`). npm 12 does not run install scripts of packages until they
are approved, so after installing, allow the build once:

```sh
npm install-scripts approve token-eco
npm rebuild token-eco
```

Without the approval the plugin stays idle. The program can also be set with
`TOKEN_ECO_BIN`.

## Commands

Run inside a repository:

```sh
token-eco status              # tools left out here, their size, notes sent
token-eco restore websearch   # give a tool back for good (all, without names)
```

A restore reaches new sessions only. To turn everything off, remove `token-eco`
from the plugin list.

## What it stores

Under `~/.local/state/token-eco` (`TOKEN_ECO_STATE_DIR` moves it): tool names,
counts and hashes. Never a command, an output, a prompt or a file path. The
hashes are FNV-1a, so the files are not reversible into paths.

## Safety

- A missing, slow (over 1 s) or failing program changes nothing in the session.
- The tools left out of a session are decided at its first request and kept,
  so a running or resumed session keeps its prompt cache.
- Never left out: the basic tools (`shell`, `read`, `edit`, `write`, `grep`,
  `glob`, `question`, `skill`, `execute`, `subagent`, `session_comms`) and the
  `ctx_*` tools. The list is in `src/prune.rs`.
- A tool that worked once in a repository is kept there for good.

## Development

```sh
npm test    # plugin tests (node), then cargo test and clippy
```

Tests use named fakes for OpenCode and for the program; no network.

## License

MIT, see [LICENSE](LICENSE).
