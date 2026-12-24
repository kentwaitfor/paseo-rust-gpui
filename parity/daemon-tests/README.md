# Stand-ins for daemon tests

These let a test run the real `claude` and `codex` programs through a daemon, without an account and without a live model.

| File | What it does |
|---|---|
| `model-server.mjs` | A scripted model. The text of the prompt picks the reply; the list is at the top of the file |
| `stand-ins.mjs` | Starts that model, and gives the environment in which `claude` or `codex` talks to it |
| `sandbox.mjs` | On macOS, runs a command that can reach localhost only, and not the user's own Paseo, Claude or Codex |
| `try.mjs` | A short conversation through a daemon. It shows how the parts fit together |

To start a daemon, use `Daemon` in [`../src/daemon.ts`](../src/daemon.ts), or `World` in [`../src/world.ts`](../src/world.ts), which adds an empty home and a Git repository. `originalDaemon()` is Paseo 0.22.4. Any other program is `{ name, command, args, cwd }`.

## Try it

```sh
cd parity && npm ci
(cd ../crates/paseo-daemon/claude-helper && npm ci)
(cd .. && cargo build -p paseo-daemon)
cd daemon-tests
claude=$(ls ../../crates/paseo-daemon/claude-helper/node_modules/@anthropic-ai/claude-agent-sdk-*/claude)
node sandbox.mjs "$(which node)" try.mjs claude "$claude"                                      # the original daemon
node sandbox.mjs "$(which node)" try.mjs claude "$claude" ../../target/debug/paseo-daemon      # the Rust daemon
```

For Codex, give `try.mjs codex` the path of a `codex` program. Version 0.180.0 was tried.

## Limits

- Codex puts each command in a sandbox of its own, which macOS does not allow inside another one. So under `sandbox.mjs` its commands fail with code 71 unless they run with full access. Everything else works.
- `sandbox.mjs` stops writes to the home folder, so build first, and keep test folders in the system's folder for temporary files.
- The model says the same for the same prompt. Its token counts are made up.
