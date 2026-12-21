# Changelog

All notable changes to this project are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions follow
[Semantic Versioning](https://semver.org/).

## [0.1.0] - 2026-12-21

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
- The program is built by an install script, which npm 12 runs only after
  `npm install-scripts approve token-eco`. Without that and Rust, the plugin
  stays idle.
