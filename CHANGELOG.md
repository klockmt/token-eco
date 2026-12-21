# Changelog

All notable changes to this project are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Fixed

- The plugin builds the program itself the first time it loads, when none is
  installed. Before, it relied on an install script, which OpenCode does not run
  (checked on 2.6.4), so an OpenCode install stayed idle.

## [0.1.0] - 2026-12-21

Tested: the unit tests of the program (`cargo test`) and of the plugin (`npm test`); a tarball installed in a clean folder, approved and built with npm 12; a live OpenCode 2.6.4 session with Claude Haiku, where the note reached the model on the third failure of the same command. The saving is not measured yet.

### Added

- Tool pruning per repository: a tool unused over 10 prompts in at least 2
  sessions, or over 5 sessions, is left out of new sessions. `token-eco
  restore` gives tools back.
- Failure-loop notes: the third equal failure in one turn gets one note at the
  end of its tool result. Nothing is blocked.
- `token-eco status` shows what was left out and why.

### Known issues

- The saving is not measured. The expected gain is about 1-2% of cost in the
  author's sessions.
- Only OpenCode is supported. Other agents would need their own plugin.
- Without Rust the plugin stays idle; a manual install in `~/.local/bin` also works.
