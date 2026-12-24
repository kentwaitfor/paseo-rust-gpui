# Paseo port comparison test design

Written 23 December 2026.

## Approach

Run the same actions against the original TypeScript version and the Rust port, then compare what users and clients can observe. Internal code structure is not compared.

*Diagram: Two runs of the original show the noise, one run of the port shows the faults (one scenario · three runs, one comparison)*

Scenario · same actions\
Original, run 1 · clean folder\
Original, run 2 · clean folder\
Rust port · clean folder\
Compare · mask IDs, times · and folder paths\
Originals differ · write a rule\
Port differs · fix or approve

Paseo’s WebSocket protocol makes this practical. Each side can be tested against the original version of the other side, so a failure points to either the daemon or the client. The first capture is recorded and is described at the end.

## Named checks

Each part of the port has one named check. A part is done when its check passes and the maintainer has approved every listed difference.

| Check | Part of the port | What is compared | Starts from |
| --- | --- | --- | --- |
| `wire-schema` | Protocol messages and binary frames | Rust and TypeScript accept, reject and re-encode the same message samples | Paseo’s Zod schemas, plus captured frames |
| `daemon-replay` | Daemon: projects, workspaces, agents, timelines, permissions, schedules | Client-visible messages and the files and git state left behind | New captures |
| `daemon-suite` | Same, through existing tests | Test results against each daemon | Paseo’s browser, CLI and client-only daemon tests |
| `daemon-random` | Daemon ordering and race bugs | Generated action sequences, run on both daemons | New |
| `terminal-screen` | Terminals | Final screen, cursor, scrollback and exit | Existing screen-parity test |
| `provider-tape` | Claude, Codex, OpenCode and Antigravity | What the daemon sends to the agent program, and the timeline it produces | Fake agents first, then recorded sessions |
| `saved-data` | `~/.paseo` database, config and history | A home folder written by the original opens in the port with the same content | Test home folders and a versioned copy of \~/.paseo. The live folder is never opened by the port. |
| `cli-output` | `paseo` command | Exit code, JSON output, and text after masking | 52 existing CLI test files |
| `relay-vectors` | Pairing, encryption, relay | Published key vectors, then original and port talking to each other | Existing Noise vectors |
| `desktop-ui` | macOS and Linux app | Actions, screen structure, layout, appearance | New captures, plus 28 desktop end-to-end files |
| `ios-ui` | iPhone and iPad app | Same, plus touch and keyboard | 21 existing iOS flows |
| `web-ui` | Browser client and the server that hosts it | Same, plus page loading and reconnect | 173 existing browser specs |
| `plugin-host` | TypeScript plugins (later phase) | Example plugins load and give the same results | Paseo’s plugin examples |
| `speed-budget` | Responsiveness and memory | Start time, input delay, frame time and memory, on one machine | Measured from the original |

## Existing tests that can check either daemon

The browser and CLI tests are the best ready-made check, because they start the daemon as a separate program. Most other tests are tied to the TypeScript code.

These counts come from searching the source at [commit ed8ff29](https://github.com/getpaseo/paseo) (December 23, 2026, just after the 0.22.4 release). The suites have not been run.

| Existing tests | Files | Can they run against a Rust daemon? |
| --- | --- | --- |
| Browser specs, no live providers | 173 | Mostly yes. One helper, `startIsolatedHostDaemon`, launches the main test daemon. At least 9 specs also start older or special daemons and need separate work. |
| CLI tests | 52, of which 25 start a daemon through the shared helper | Yes for those 25, by changing one helper, `startTestDaemon`. |
| Daemon end-to-end tests that only use a client | 49 | Yes, after two changes: launch an outside daemon, and replace the in-process fake providers with fake agent programs. |
| Daemon end-to-end tests that inject or inspect TypeScript objects | 65 | Not as written. Keep the scenario, rewrite the setup. |
| Daemon end-to-end tests with their own startup | 4 | Decide one by one. |
| Tests that need live providers or local-only resources | 89 | Not used as a gate. They can cost money. |
| Unit tests | About 2,200 | No. Use them as a source of cases for Rust unit tests. |

The port must also match what these helpers rely on: `PASEO_HOME`, `PASEO_LISTEN`, the `paseo.pid` file, the owner socket and `/api/status`. The browser tests use the development-only `mock` provider heavily, so the Rust daemon needs an equivalent early.

Paseo has no screenshot-comparison tests today. Appearance baselines must be created from scratch.

**Protect these tests.** GitHub’s Copilot port ran its existing end-to-end tests at every step, and warns that rewriting tests during a port means [“you lose your oracle”](https://blog.github.com/ai-and-ml/generative-ai/migrating-the-github-copilot-runtime-to-rust-using-copilot/). An agent there also deleted a test along with a feature. Copied tests and captures should live in a folder that agents cannot change without the maintainer’s approval.

## Daemon and protocol

Run the same client actions against both daemons, each with its own empty home folder and test repository, and compare everything the client sees. A recorder between client and daemon saves every message.

**Do not replay raw recordings blindly.** Later requests contain IDs that the daemon made earlier. The scenario must be a small script that reads each reply and uses its IDs. The recording is what gets compared.

**A trial of this works.** The published 0.22.4 daemon was recorded with its mock provider:

| Trial | Raw result | After masking IDs, times and folder paths |
| --- | --- | --- |
| Open a project, run one good and one failing agent turn, read timelines. Two runs, 38 messages each. | 423 differing values | 0 |
| Stream a reply, read a diff, use a terminal. Three runs, 80 messages each. | Same message types in the same order | Two causes left: where the reply text was split, and a voice status that depended on a model download |
| Five faults added on purpose: dropped field, changed text, swapped updates, wrong request ID, lost timeline entry | Not applicable | All five caught |

In the streaming trial the joined reply text, terminal bytes and final screen were identical across all three runs. This was a small sample on one Linux machine.

**Four layers, cheapest first:**

1. `wire-schema` feeds valid, invalid and unknown messages to both parsers. Paseo’s [compatibility rules](https://github.com/getpaseo/paseo/blob/main/docs/protocol-compatibility.md) are the contract. For example, an unknown item in a list is dropped and the rest is kept.
2. `daemon-replay` compares scripted scenarios. It also checks files, git state and the daemon after a restart.
3. `daemon-suite` runs the existing tests against the Rust daemon.
4. `daemon-random` generates action sequences and shrinks any failure to a short case. Rust’s [proptest state-machine support](https://proptest-rs.github.io/proptest/proptest/state-machine.html) fits this, with the original daemon as the reference.

**Swap one side at a time.** The original client against the Rust daemon isolates daemon faults. The Rust client against the original daemon isolates client faults. Only then test Rust with Rust.

## AI providers without paid calls

Replace each agent program with a stand-in that plays back a recorded session. Paseo’s `command` setting can [swap the program for any provider](https://github.com/getpaseo/paseo/blob/main/docs/custom-providers.md), so both daemons can use the same stand-in without code changes.

The first version covers Claude, Codex, OpenCode and Antigravity. The port talks to each one the way Paseo 0.22.4 does, unless that would break the provider’s terms. The plan’s [Provider rules](port-plan.md#provider-rules) decide those exceptions.

**Compare both sides.** The stand-in sends the recorded agent output, and fails if the daemon sends something different from the recorded input. The resulting Paseo messages and timeline are compared too.

**Exceptions are listed, not hidden.** A feature left out because of a provider’s terms goes on the approved differences list. The likely ones are the Claude and Codex usage meters, which read saved sign-in tokens.

**Better routes wait.** A cleaner permitted route than Paseo’s is noted for later, and is built only after the port passes these checks.

| Provider | Where to record, as in Paseo | Stand-in available today |
| --- | --- | --- |
| Claude | JSON lines between the daemon’s SDK and the `claude` program | Partial. The existing fake only answers startup. |
| Codex | JSON messages to `codex app-server`, with its experimental switch on | Partial. A standalone fake covers the model list; the fuller one is in-process. |
| OpenCode | HTTP requests and event stream of its local server | Yes, in another form. Paseo runs the real OpenCode program against a scripted local model. |
| Antigravity | ACP messages to `agy acp` | Partial. ACP fixtures exist for other agents. |

**Claude carries the most risk.** Paseo uses the TypeScript Agent SDK. A Rust daemon would need to talk to the `claude` program itself, so its messages must match what the SDK sends. The [streaming JSON output](https://code.claude.com/docs/en/headless.md) is documented. No public documentation was found for every control message. Copy what the SDK sends, treat those messages as version-specific, and pin the program version.

**Cases for every provider:** normal reply, tool call, permission allowed and denied, question, interrupt, message sent mid-turn, resume, crash, malformed line and sign-in failure.

**Realistic tapes can also be free.** Paseo already runs the real OpenCode program against a scripted model server on the same machine. Claude and Codex accept a custom server address too, so the same method should work for them (guess). This records real program messages without a paid call.

**Live recording is the last resort.** Antigravity may need one short real session, if it cannot use a scripted model (guess). That uses a real account and may cost money, so it needs the maintainer’s approval first. All tapes must be scrubbed of keys, account details and private paths before they are saved.

## Desktop, iOS and web interfaces

Compare behavior and layout first, and pixels last. The original draws with a browser or native iOS views and GPUI draws its own text, so exact pixel equality between them is the wrong test. Even one browser’s screenshots [vary with operating system, settings and hardware](https://playwright.dev/docs/test-snapshots).

**Each screen is checked in this order:**

1. **Actions.** The same clicks, keys and gestures send the same requests to the daemon and lead to the same screen.
2. **Structure.** The same named elements, text, order, enabled state and focus.
3. **Layout.** Position and size of named elements, within a small tolerance.
4. **Appearance.** Colors and icons sampled directly, then a side-by-side image score. [FLIP](https://research.nvidia.com/publication/flip) is a good candidate, because it estimates the difference a person would notice.
5. **Motion.** Scroll position, streaming text, drag and resize, checked at fixed moments and by short video review.

**Then lock the port to itself.** Once the maintainer approves a GPUI screen beside the original, that GPUI image becomes the strict baseline for later changes on the same platform.

| Target | Drive and capture the original | Drive and capture the port |
| --- | --- | --- |
| Desktop | Playwright and Paseo’s Electron tests | A test driver inside the GPUI app. Zed has a [macOS visual test runner](https://zed.dev/docs/development/macos). [gpui-shot](https://github.com/AprilNEA/gpui-shot) covers macOS and Linux, but is very new. |
| iOS | Paseo’s existing `agent-device` flows on the simulator | The same flows, if the port exposes named accessibility elements |
| Web | Playwright on the current web app | Playwright. A canvas-drawn GPUI page would need a parallel accessibility tree or the in-app driver. |

**Design requirement for the port:** keep Paseo’s existing test IDs as stable element names. The app has about 1,200 distinct ones, and the browser tests use them thousands of times. Without them, the existing UI tests cannot be reused.

Paseo also ships an [experimental GPUI build](https://github.com/getpaseo/paseo/blob/main/packages/app/gpui/README.md) of its current app. Its driver can click, type, list elements and take screenshots, so it is a working example and a useful third comparison point.  If a target keeps the TypeScript client at first, its UI check becomes the existing suite against the Rust daemon.

## Match rules

A difference fails the check unless a rule below allows it or the maintainer has approved it by name. Numbers marked “guess” must be set from repeat captures of the original.

| Area | Counts as a match | Accepted difference | Always a failure |
| --- | --- | --- | --- |
| IDs | The same ID links the same things throughout | The ID’s value | A reply linked to the wrong request |
| Times | Present, valid and in order | The clock value | Missing, or out of order |
| Message fields | Same fields and values | Key order in JSON | Missing, extra or null instead of absent |
| Message order | Same order for one agent, terminal or request | Order between unrelated streams, once seen to vary in the original | Turn finished before its last text |
| Streamed text | Same joined text | Where the text is split | Lost, repeated or reordered text |
| Terminal | Same final screen, cursor and scrollback | How output bytes are grouped | Different characters, colors or size |
| Errors | Same error code and same recovery | Operating system wording inside the message | Success where the original fails |
| Version and process details | Present and valid | Version, process number, memory values | A lower protocol version or missing feature flag |
| Files and git | Same content, branches and commits | Commit times and resulting hashes | Extra, lost or changed user files |
| UI structure | Same text, order, state and focus | Renderer-only wrapper elements | Missing control or label |
| UI layout | Within 2 px, or 4 px where text sets the size (guess) | Text width from a different text engine | Clipping, overlap or different wrapping of key text |
| UI appearance | Same theme colors and icons | Edge smoothing of text and shapes | Wrong color, icon or font weight |
| Speed | No worse than the original’s slowest normal run (guess) | Faster | Dropped input or visible stutter |

**Finding noise.** Run the original twice and the port once. If the two original runs disagree on a field, that field is noisy and needs its own rule. Twitter’s [Diffy](https://blog.x.com/engineering/en_us/a/2015/diffy-testing-services-without-writing-tests) used this method. Never ignore a field only because the port differs.

**Testing the checker.** Each comparison must catch a set of faults added on purpose, such as a dropped field or a button moved by 8 px.

**Approved differences.** Keep one list with the check, field, reason, approver and review date. Only the maintainer adds to it. If the original has a bug, copy the behavior first and list the fix as a later change.

## First capture

The first capture is recorded and repeats on Linux and on an Apple silicon Mac. It is in the `parity` folder, using the mock provider only. Macs have recordings of their own, because the original behaves differently there.

**Fixed setup**

- Original: published `@getpaseo/server` and `@getpaseo/client` 0.22.4, built from tag v0.22.4. The source counts in this document come from a slightly later commit, `ed8ff29`.
- Development mode, which turns on the `mock` provider. Relay off, UTC, a fresh home folder and a fixed test repository.
- Speech and voice off, using the same settings as Paseo’s browser tests. Without this, the daemon starts a model download and its status varies.

**Scenarios, in order**

1. Connect, and be refused with a wrong password.
2. Open a project folder, and a missing folder.
3. Create an agent, get a reply, read the timeline.
4. Watch a reply stream, then reconnect halfway.
5. Interrupt a turn.
6. Send a second message during a turn.
7. Failed turn, then recovery.
8. Permission allowed, then denied.
9. Question answered.
10. Edit a file and watch the diff update.
11. Create and archive a worktree workspace.
12. Open a terminal, type, resize, reattach and close.
13. Restart the daemon, then reopen everything.

**Saved for each scenario:** the script, two raw recordings, the masked result, final file and git state, and the exact versions used.

**Finished when**

- [x] All 13 scenarios run twice with no unexplained difference.
- [x] Every masking rule names the field it covers and why.
- [x] The checker catches all five trial faults in every scenario where they apply.
- [x] The results repeat on Linux and on an Apple silicon Mac.

**Next captures:** message samples for `wire-schema`, then original screens for the web app, desktop app and iOS simulator. The macOS desktop and iOS captures need a Mac with Xcode.

## Decisions and guesses

**Decided:** 0.22.4 is the version to match. Paseo changes daily, so moving to a newer version is done only on purpose.

**Open:** whether to record one short real session for each agent that a scripted model cannot cover.

**Guesses to test**

- The 2 px and 4 px layout limits and the speed rule.
- That FLIP separates real faults from text-drawing differences. It was designed for rendered images, not app screens.
- That a GPUI app on iOS can expose named elements to the simulator’s test tools.
- That the 49 client-only daemon tests move over with only the two changes listed. They were sorted by a text search, not by running them.
- That swapping one launch helper is enough for most browser specs. Readiness and shutdown also go through Paseo’s owner socket and CLI.

## Sources

- [Paseo source](https://github.com/getpaseo/paseo), commit `ed8ff29`: testing, protocol compatibility, custom provider and GPUI guides, and test helpers
- [Migrating the Copilot runtime to Rust](https://blog.github.com/ai-and-ml/generative-ai/migrating-the-github-copilot-runtime-to-rust-using-copilot/), GitHub: existing end-to-end tests as the gate
- [Discord Rust client rewrite](https://www.andrealosavio.com/en/blog/discord-rust-client-rewrite), Andrea Losavio: commentary that does not describe a comparison method, so nothing here relies on it
- [Diffy](https://blog.x.com/engineering/en_us/a/2015/diffy-testing-services-without-writing-tests), Twitter: two known-good runs to measure noise
- [Scientist](https://blog.github.com/developer-skills/application-development/scientist/), GitHub: side-by-side runs, but not for code with side effects, which is why both daemons get separate test folders here
- [How Pact works](https://docs.pact.io/getting_started/how_pact_works): checking a provider against what its client needs
- [Proptest state machines](https://proptest-rs.github.io/proptest/proptest/state-machine.html): generated action sequences and shrinking
- [insta](https://docs.rs/crate/insta/1.47.2/source/src/lib.rs): Rust golden files with masking and review
- [Playwright visual comparisons](https://playwright.dev/docs/test-snapshots): limits of screenshot comparison
- [FLIP](https://research.nvidia.com/publication/flip), NVIDIA: perceptual image difference
- [Zed macOS development](https://zed.dev/docs/development/macos) and [gpui-shot](https://github.com/AprilNEA/gpui-shot): GPUI screenshot testing
- [Run Claude Code programmatically](https://code.claude.com/docs/en/headless.md): streaming JSON output
