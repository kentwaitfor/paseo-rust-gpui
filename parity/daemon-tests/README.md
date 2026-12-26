# Paseo's daemon tests

These are Paseo 0.22.4's own end-to-end tests of its daemon. There they start the daemon inside the test's process.
Here the daemon is a separate program, so the same test can check the original and the Rust daemon.

The tests are the ones with daemon phase 1 and `adapter` or `rewrite` in [the scope list](../../docs/scope/README.md).
All of them are here. Those of later phases are added with what they check. `tests/agent/agent-tools.e2e.test.ts` has
the parts about the tools that agents use on other agents. `tests/cli` has tests of Paseo's command line program. The
published program runs there. Only `paseo daemon start` is replaced, because it can start no daemon but the original.

## Run

Node 22.19 or later is needed. `parity` has the original daemon and its client, so install both folders.

```sh
(cd .. && npm ci)
npm ci
(cd ../relay && npm ci)                   # only for the tests of the relay
(cd ../../crates/paseo-daemon/claude-helper && npm ci)
cargo build --locked -p paseo-daemon --manifest-path ../../Cargo.toml
npm test                                  # both daemons, and a list of what fails on each
npm test -- agent-basics                  # only the files with this in their path
npm test -- --original                    # only the original, to check the tests themselves
npm test -- --daemon <program>            # another daemon
```

On a Mac, `npm test` runs everything in `sandbox.mjs`: the tests reach nothing but localhost, and not your own Paseo or
provider sign-ins.

On each system, `support/own-environment.ts` first takes away the environment of whoever runs the tests: the home
folder, the `PATH`, keys and settings. What starts a daemon or a `paseo` command then calls `refuseRealOnes` of
[`../src/programs.ts`](../src/programs.ts), which refuses your own home folder, Paseo, ports 6767 and 6869, and a `PATH`
with a real provider program. `support/kept-away.mjs` is loaded into each `paseo` command and does the same there, also when
the command starts a daemon by itself. Do that in a new helper too. `tests/no-real-programs.e2e.test.ts` tries it with programs
that would be noticed.

A test that fails on the original is a fault in the test. The command ends with 1 if any test failed on either daemon.
`PARITY_KEEP=1 npx vitest run` runs only the original and keeps each daemon's folder, with its log and everything that the
stand-ins were asked. Set `PARITY_DAEMON` to a program to do that with another daemon.

The tests of the relay start Paseo's own relay on your machine, with Cloudflare's `wrangler`. It has a folder and a port of
its own and no account, and it sends nothing out. No test uses the hosted relay: `support/relay-context.ts` names the
relay for each daemon, and all other daemons have it off.

## What the daemon gets

- A home folder, a data folder and a port of its own, all temporary. Your own Paseo is not touched.
- A `PATH` with stand-ins for the provider programs in front of the system's folders. Your own `codex` and `claude` are
  hidden, so no test can use a sign-in or a paid model. A provider without a stand-in is not installed for the daemon.
- Proxy settings that lead to a closed port, in `support/closed-network.ts`. A real `codex`, `opencode` or `claude` of a test
  uses them, so it reaches only this machine.

| Provider | Program | Replies |
| --- | --- | --- |
| Codex | `stand-ins/codex.ts`, which speaks `codex app-server` messages | Those of Paseo's own fake provider, in `stand-ins/replies.ts` |
| Codex, if a test sets `codexSettings` | A copy of your own `codex`, without your settings and sign-in | Those of the test, through `support/own-model.ts` |
| Claude, if a test asks for it | The real `claude` from the Agent SDK, with the scripted model below | The same |
| OpenCode, if a test sets `realOpenCode` | The program in `PARITY_OPENCODE` | Those of `support/opencode-service.ts` |
| OpenCode, in the tests of the command line | `stand-ins/opencode-cli.ts`, which answers like `opencode serve` of version 2 | Those of `stand-ins/replies.ts`. It calls no tools |
| An ACP program, if a test names it in `providerOverrides` | `stand-ins/acp-echo-fixture.cjs`, from Paseo's own tests | The prompt again |

`stand-ins/claude-with-helpers.cjs` takes the place of `claude` in a test that sets it as the command. It starts helpers of its own and
ends one of them, so that a test does not depend on when a real one is done.

`stand-ins/push-service.mjs` records the push messages of a daemon that runs in Node. The Rust daemon sends none yet. When
it does, it needs a way of its own to send them to a test.

The stand-in for Codex asks for approval, runs the command that a prompt names, and keeps its conversations in the daemon's home
folder, so that a daemon can resume them after a restart. It has no sandbox of its own: a test may only name commands
that stay in its own folders.

A test steers that stand-in with `daemon.codex`, from `support/codex-stand-in.ts`: it can hold a request, let one fail,
write a message bit by bit, start a turn of its own, stay open when it should end, and see what the daemon asked. `daemon.claudeSessions()` lists the `claude` programs that were
started for agents.

With `gh`, `glab` or `tea`, the daemon finds `stand-ins/host-program.ts` in the place of the program for GitHub, GitLab
or Gitea. A test writes down its answers with `daemon.gh`, `daemon.glab` or `daemon.tea`, from
`support/host-program-stand-in.ts`. Without these options there are no such programs, and your own are hidden like the
providers' programs.

`npm test` copies the `codex` program into the folder of the run. If you have none, the tests in
`tests/agent/providers/codex-app-server-agent.local.e2e.test.ts` and the others that need the real program are skipped on
both daemons. Use version 0.180.0. Paseo's own checks install 0.105.0, but with that one several of these tests fail on
Paseo as well.

The tests that need the real OpenCode 2 are skipped too, unless `PARITY_OPENCODE` is the path of such a program. `npm test`
never looks for one. Use version 2.4.2, which Paseo's own tests name: `npm install @opencode/cli@2.4.2` in an empty folder,
then `node_modules/@opencode/cli-<system>-<processor>/bin/opencode`. With 2.6.7, one of these tests fails on Paseo as well.

The test of a slow relay connection, `relay-transport.latency.e2e.test.ts`, only runs on Linux and with
`PARITY_RELAY_LATENCY=1`. It needs `sudo` without a password, to make a network of its own with a delay. The machine's own
network and files stay as they are, and the daemon does not run as root.

With `timelinePlugin`, the daemon gets the plugin in `stand-ins/timeline-plugin`. It is a provider that puts any entry in
a timeline.

## Made-up actions

`crates/paseo-daemon/tests/random.rs` makes up series of actions, such as creating an agent, switching a branch or restarting
the daemon. `random/play.ts` plays each one on Paseo and on the Rust daemon, with the stand-ins above, and compares what a
client can read after every action. When the two differ, the test looks for the shortest series that still shows it.
Some actions don't wait for the one before them to end. Two clients are connected, and what they hear is compared too.

```sh
cargo test -p paseo-daemon --test random -- --ignored --nocapture                              # as in the checks
DAEMON_RANDOM_SEED=2 DAEMON_RANDOM_CASES=200 cargo test -p paseo-daemon --test random -- --ignored --nocapture
```

A failure prints its series as a line of JSON. Give that line to `PARITY_DAEMON=<program> node random/play.ts` to play it
again. With `PARITY_ITSELF=1`, Paseo is compared with itself, which shows whether a difference is only chance.
`random/masks.ts` says what does not count, such as ids and times.

## Rules for moving a test

- Keep the scenario and every assertion. Change only the setup, and say at the top of the file what changed.
- A test that needs something the Rust daemon lacks stays and fails.
- If the maintainer moves such a test to a later phase, its title ends with that phase, as in `(phase 7)`. It still runs.
  A failure on the Rust daemon is listed, but does not count.
- If a test fails on 0.22.4 in Paseo's own setup too, say so at the top and change only what 0.22.4 itself requires.

## The real programs with a scripted model

These let a test run the real `claude` and `codex` programs through a daemon, without an account and without a live model.

| File | What it does |
|---|---|
| `model-server.mjs` | A scripted model. The text of the prompt picks the reply; the list is at the top of the file |
| `support/own-model.ts` | A model whose test decides each answer |
| `support/codex-program.ts` | The real `codex app-server` without a daemon, for conversations that Paseo did not start |
| `support/cli-daemon.ts` | Starts a daemon for the tests in `tests/cli`, and runs Paseo's published command line program against it |
| `support/shell.ts` | Runs `npx paseo` in a shell, for the command line tests that were written with `zx` |
| `support/saved-timeline.ts` | Starts a daemon with timelines that are already filled |
| `report.ts` | Writes the results for `run.ts`, with the expected and received values |
| `stand-ins.mjs` | Starts that model, and gives the environment in which `claude` or `codex` talks to it |
| `sandbox.mjs` | On macOS, runs a command that can reach localhost only, and not the user's own Paseo, Claude or Codex |
| `try.mjs` | A short conversation through a daemon. It shows how the parts fit together |

To start a daemon, use `Daemon` in [`../src/daemon.ts`](../src/daemon.ts), or `World` in [`../src/world.ts`](../src/world.ts), which adds an empty home and a Git repository. `originalDaemon()` is Paseo 0.22.4. Any other program is `{ name, command, args, cwd }`.

### Try it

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

### Limits

- Codex puts each command in a sandbox of its own, which macOS does not allow inside another one. So under `sandbox.mjs` its commands fail with code 71 unless they run with full access. Everything else works.
- `sandbox.mjs` stops writes to the home folder, so build first, and keep test folders in the system's folder for temporary files.
- The model says the same for the same prompt. Its token counts are made up.
