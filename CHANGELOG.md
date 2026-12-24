# Changelog

What changes for people who use the port. [docs/releases.md](docs/releases.md) says how versions are numbered:
they mirror the Paseo version that the port matches.

This file is written when a release is prepared, so pull requests don't edit it. Everything since then is in the
[list of commits](https://github.com/kentwaitfor/paseo-rust-gpui/commits/main).

## Unreleased

Nothing has been released yet. This is what `main` held on 24 December 2026, on the way to
0.22.4-alpha.1.

### Added

- A daemon in Rust that Paseo 0.22.4's own command and web app can connect to. It keeps its data in
  `~/.paseo-rust` and listens on `127.0.0.1:6869`, so it runs next to an installed Paseo.
- Projects and workspaces can be opened, created and listed.
- Codex agents, through your own `codex` program: turns, approvals, questions, messages during a turn and stopping.
- Agents and conversations are saved, and continue after a restart.
- A client that loses its connection gets the text it missed.

### Known limits

- Codex has run with a scripted model only, not yet with a real account.
- The daemon tells clients that it has every ability of Paseo 0.22.4. Terminals, Git status, schedules and plugins
  are not there yet, and requests for them fail.
- There is no GPUI client yet.
