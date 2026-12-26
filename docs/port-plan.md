# Paseo Rust and GPUI port plan

Written 23 December 2026. The findings of the trials it mentions are in [findings.md](findings.md).

The port should run as two tracks that meet at Paseo’s existing WebSocket protocol: a Rust daemon that today’s Paseo clients can connect to, and a Rust GPUI client that can connect to today’s Paseo daemon. Each half is then usable and testable before the other exists. The GPUI client targets desktop, iOS and web from its first screen, as decided on 23 December 2026. Paseo’s TypeScript clients stay in use only to test the Rust daemon and to fill in until each GPUI release. The Rust message types are written; no daemon or client code is.

Items marked **(guess)** are judgement, not something read or tested.

## Decisions

The maintainer has made decisions 1 to 7. Decision 8 is needed before Phase 5.

| # | Decision | Recommendation | Main alternative | Needed before |
| --- | --- | --- | --- | --- |
| 1 | Is a full Rust client still the goal, now that Paseo ships its own experimental GPUI client? | Decided: yes, a Rust daemon and a Rust GPUI client. Upstream’s client still runs the TypeScript React Native app inside a Rust window, so it does not deliver either. | Not chosen: port only the daemon and use upstream’s GPUI client, or choose the client later. | Decided |
| 2 | How closely should the port follow upstream? | Decided: match release 0.22.4. Reviewing upstream’s changes every two to four weeks is still a recommendation. | Not chosen: track upstream continuously. | Decided |
| 3 | What is in the first usable version? | Decided for providers: Claude, Codex, OpenCode and Antigravity, connected the way Paseo connects them, with nothing that breaks a vendor’s terms. Still a recommendation: agents that start other agents, workspaces, Git, terminals, files, permissions, relay and the permitted built-in plugins. Defer voice, Hub, schedules, third-party plugins and other ACP agents. Decided later: the daemon runs schedules from Phase 3 on, and their screens stay in Phase 7. Built-in and third-party plugins come in Phase 3.5, because Phases 1 to 3 work without them. The in-app browser of the desktop app, which was deferred too, is built in Phase 4, [with Chromium](adr/2026-12-26-show-web-pages-with-chromium-on-desktops.md). | Full parity before first use. | Providers decided |
| 4 | How should Rust drive Claude? | Decided: as Paseo does, through Anthropic’s official Agent SDK. The SDK has no Rust version, so a small Node helper runs it behind the provider port. | Left for after the port: run the claude program directly from Rust with its documented options ([issue 1](https://github.com/kentwaitfor/paseo-rust-gpui/issues/1)). | Decided |
| 5 | Which clients are built in GPUI first? | Decided: GPUI on every target now. The known cost is that the web client is unusable with a screen reader until the accessibility bridge in Phase 6 is built. | Not chosen: desktop first, with the TypeScript clients kept on iOS and web. | Decided |
| 6 | What does plugin compatibility cover? | Decided: [plugin screens in the GPUI apps](adr/2026-12-25-show-plugin-screens-in-the-gpui-apps.md), drawn by GPUI from unchanged TypeScript plugins, in Phase 7. Server plugins run in a Node host, in Phase 3.5: the built-in ones that pass the provider rules, and third-party ones. Until the GPUI apps can show plugin screens, Paseo’s own apps do. Plugin screens on the iPhone are decided before Phase 5. | Not chosen: no plugin screens, or all of React Native inside the GPUI app. | Decided |
| 7 | Where does the Rust daemon keep its data? | Decided: a separate folder, started fresh at \~/.paseo-rs. A Paseo installed on the same machine may be in live use, so its folder is never written to. | Not chosen: share \~/.paseo from the start. | Decided |
| 8 | How do phone notifications reach a GPUI iOS app? | Send them through Apple’s push service with the project’s own key **(guess)**. Paseo’s daemon sends through Expo’s service, which is tied to the Expo app. | Ship without push at first. | Phase 5 |

## What Paseo is today

Paseo is roughly 900,000 lines of TypeScript source, and the daemon and the app are 85% of it. This was read from the public repository at version 0.22.4, commit `ed8ff29` (23 December 2026), slightly after the 0.22.4 release tag. The baseline to match is the release itself.

| Package | Role | Source lines | Test lines | In the port |
| --- | --- | --- | --- | --- |
| `app` | iOS, Android, web and desktop interface (Expo, React Native) | 456,900 | 424,600 | Rewritten in GPUI, core screens first |
| `server` | The daemon: agents, providers, Git, terminals, plugins | 330,400 | 523,100 | Ported to Rust |
| `protocol` | Message schemas shared by both sides | 24,700 | 21,800 | Rust types generated from it |
| `cli` | The `paseo` command | 21,300 | 24,200 | Kept as is; used as a test client |
| `desktop` | Electron shell | 19,500 | 22,600 | Replaced by the GPUI app |
| `client` | Connection and sync library | 19,200 | 24,100 | Ported to Rust |
| `plugin` | Plugin SDK | 12,600 | 17,500 | Kept; hosted later |
| `relay` | Encrypted remote access | 3,300 | 3,800 | Endpoints ported; the relay service is unchanged |

Lines are TypeScript only and exclude generated files. The website and smaller packages are left out.

Five facts drive the plan:

- **The protocol is a real seam.** It has 288 message types from client to daemon and 322 back. Upstream keeps it backward compatible in both directions, because apps and daemons update separately.
- **Provider code is the largest daemon area.** It holds about 74,800 lines behind two interfaces, `AgentClient` and `AgentSession`. Claude, Codex, OpenCode, Pi and OMP have their own adapters; Copilot, Cursor and others share the ACP one.
- **A few files carry most of the coupling.** `session.ts` has 13,000 lines and `agent-manager.ts` has 10,800. These need splitting by domain, not translating whole.
- **Upstream moves fast.** The last seven days brought 566 commits, with 263,000 lines added and 68,000 removed across the app, server and protocol, tests included.
- **Upstream already uses GPUI.** Its experimental client for Apple silicon Macs and x64 Linux hosts the existing React Native app in a Rust window with the V8 JavaScript engine. It needs a separate daemon. Electron is still the default.

### What to reuse from upstream’s GPUI work

| Piece | Use | Why |
| --- | --- | --- |
| `paseo-ghostty-vt`, the Rust terminal engine | Do not reuse. [rio-vt](adr/2026-12-25-use-rio-vt-as-the-terminal-engine.md) replaces it | rio-vt needs no Zig, and with the port's code around it matches 0.22.4 in all 71 scenarios of the trial |
| Terminal painter and markdown renderer | Adapt | Useful drawing code, but wired to the React Native host |
| React Native host and V8 | Do not build on it | It keeps the TypeScript interface that the port sets out to replace |
| Its list of gaps and `.gpui` overrides | Use as a checklist | It shows where GPUI needed special handling: drag and drop, diffs, focus, notifications |

Paseo is Apache-2.0, so this code can be reused with its notices kept. Do not copy Zed’s editor, terminal, markdown or ui crates: they are GPL-3.0-or-later, unlike GPUI itself, which is Apache-2.0.

## Target architecture

The daemon becomes one Rust program with a core that knows nothing about WebSockets, SQLite or any AI vendor.

*Diagram: Old and new clients share one protocol; the daemon splits into nine domains (Target architecture: clients, protocol, daemon domains and outside systems)*

GPUI app · new: desktop, iOS and web\
Existing Paseo apps · until each GPUI release\
paseo command · existing, also a test client\
Paseo WebSocket protocol, unchanged\
Rust daemon\
Connections: handshake, sessions, subscriptions, framing and relay encryption\
Agents · Lifecycle, turns, permission · requests, message queue\
Timeline · Ordered history, paging, · gap recovery, rewind\
Providers · Catalog, options, launch, · sessions and resume\
Workspaces · Projects, worktrees, setup · scripts, archive, restore\
Source control · Checkout state, diffs, · pull requests and checks\
Terminals · Shell sessions, who sets the · size, screen replay\
Access · Pairing, device credentials, · daemon permissions\
Orchestration · Agents that direct agents, · their tools, schedules\
Extensions · Built-in plugins, then · third-party ones\
through ports\
Agent programs · Claude, Codex, others\
SQLite and files · records, settings\
Git, code hosts · GitHub, GitLab, Gitea\
Own processes · terminals, Node

Each domain owns its own state and rules, and domains never depend on each other. Work that spans several, such as creating an agent in a new worktree, lives in an application layer above them. Four boundaries matter most:

- **Agents and Timeline are separate.** An agent decides what happens next. The timeline is the append-only record that clients catch up from. Upstream treats the stored timeline as authoritative and the live stream as only for speed.
- **Agents never see vendor details.** Codex, Claude and ACP messages are translated into one event type at the provider edge.
- **Terminals stay in their own process,** so shells survive a daemon restart. Upstream’s worker link uses a Node-only data format, so the Rust daemon needs its own worker and cannot adopt terminals already running in Paseo.

* **Orchestration sits above Agents.** It covers agents that start, message and wait for other agents, the tools and MCP endpoint they use, and schedules. Paseo treats this as a core feature, not an add-on.

The GPUI client gets a matching split: host directory, timeline copy, composer, review, terminal and window layout. Its connection and sync logic lives in a crate with no GPUI in it, so it can be tested without a window. Shared screens contain no platform code, are designed for touch and narrow widths from the first one, and are compiled for desktop, iOS and web on every change.

**Proposed workspace (guess, to settle in Phase 1):** `protocol` for generated messages, `core` with one crate per domain and an application layer above them, `adapters` for each outside system, `daemon` for wiring, `client-core` for sync, `ui` for shared GPUI views, and one thin app crate per platform.

## Ports and adapters

A port is worth having only where two or more real implementations exist, or where tests need a stand-in for the outside world.

| Port | Adapters | First needed |
| --- | --- | --- |
| Agent provider | Codex app server, Claude Agent SDK through a Node helper, OpenCode web server, ACP (Antigravity first), plugin-supplied, scripted replay for tests | Phase 1 |
| Client connection | Direct WebSocket, local socket, encrypted relay | Phase 1 |
| Agent and workspace storage | SQLite, in-memory for tests | Phase 1 |
| Process launch, clock and ids | Operating system, controlled versions for tests | Phase 1 |
| Code host (forge) | GitHub, GitLab, Gitea | Phase 3 |
| Terminal host | Separate worker process, in-memory for tests | Phase 3 |
| Daemon, as the client sees it | Rust daemon, TypeScript daemon, recorded session | Phase 4 |
| Device services: files, clipboard, notifications, secure storage | macOS, Linux, iOS, browser | Phase 4 |
| Plugin host | Node process | Phase 3.5 |
| JavaScript engine for plugin screens | QuickJS-ng in the native apps, the browser’s own engine on the web | Phase 7 |

These stay plain Rust with no port, because each has one correct behavior: agent state rules, timeline ordering, permission decisions, option merging, diff layout and workspace ownership.

### Provider contract

The Rust provider port should follow upstream’s existing split: a client that lists models and opens or resumes sessions, and a session that runs turns and emits events. Three rules from upstream need to be in the contract from the start:

- Option, model and mode changes never overlap on one agent.
- A provider’s refusal of a change leaves the stored options untouched.
- Optional abilities, such as steering a running turn, are declared rather than discovered by failure.

The official ACP crate (5.10.0) supports the client role. Antigravity uses that adapter first; Copilot, Cursor and other ACP agents can share it later.

### Provider rules

The port connects to each provider the way Paseo 0.22.4 does. The one exception is anything that breaks a vendor’s terms. Better routes are filed as issues and wait until the port has passed its comparison tests.

| Provider | Route in the port | What the vendor says | Sign-in |
| --- | --- | --- | --- |
| Claude | The official Agent SDK in a small Node helper, which runs the installed claude program | [Documented](https://code.claude.com/docs/en/agent-sdk/overview) for embedding Claude Code’s agent in another application | The user signs in to the claude program itself, or uses an API key. See the note below |
| Codex | codex app-server over standard input and output, with the experimental switch on, as in Paseo | [Documented](https://learn.chatgpt.com/docs/app-server) for building Codex into another product. Some methods are marked experimental | The user signs in with the codex program. OpenAI also has a [separate sign-in](https://developers.openai.com/siwc/token-sharing-open-source) that lets open-source and locally hosted apps use a person’s ChatGPT plan, and [names T3 and OpenCode](https://help.openai.com/en/articles/20001542-using-your-chatgpt-plan-in-other-apps-and-sites) as supported. How it treats apps that rely on the codex program’s own sign-in was not stated in the pages read |
| OpenCode | opencode serve, OpenCode’s own local web server | Part of the opencode program. Its [ACP server](https://opencode.ai/docs/acp) is a later option | opencode auth login. The model vendor’s own terms still apply |
| Antigravity | agy acp | [Documented](https://antigravity.google/docs/cli/acp/). Google’s [FAQ](https://antigravity.google/docs/faq/) permits a third-party interface over ACP with the unmodified program | Google sign-in through agy. Using its tokens directly in other software is forbidden and can lead to suspension |

Claude sign-in needs care. Anthropic’s [legal page](https://code.claude.com/docs/en/legal-and-compliance) does not let developers offer Claude.ai login in their own apps or route requests through users’ plan credentials. It also says this does not stop a person signing in to the unmodified program with their own subscription. A person running it on their own machine appears to fit that second statement, but this is a reading, not legal advice. An API key avoids the question. Check again before giving the app to anyone else.

Two rules hold for every provider:

- Start the vendor’s unmodified program and let it handle sign-in. Never read, store or reuse its tokens.
- When Paseo’s way breaks a vendor’s terms, leave the feature out and record it in the scope list.

The known exception is the usage meters. Paseo’s Claude and Codex meters reuse saved sign-in tokens to call web addresses, so the port leaves those calls out. It still shows the usage figures that the programs send during a session. The other built-in meters come in Phase 7, and need a check before that.

#### Improvements for after the port

- [Issue 1](https://github.com/kentwaitfor/paseo-rust-gpui/issues/1): drive Claude from Rust without the Node helper.
- [Issue 2](https://github.com/kentwaitfor/paseo-rust-gpui/issues/2): drive OpenCode over ACP, sharing one adapter with Antigravity.
- [Issue 3](https://github.com/kentwaitfor/paseo-rust-gpui/issues/3): show Claude and Codex usage limits without reusing sign-in tokens.
- [Issue 4](https://github.com/kentwaitfor/paseo-rust-gpui/issues/4): rely less on Codex’s experimental methods and on the Claude and Antigravity transcript files.

## Method

Replace whole processes at the protocol boundary, translate behavior before improving it, and keep the original’s tests as the judge.

**From GitHub’s Copilot runtime port.** They moved about 430,000 lines of TypeScript in 128 pull requests, starting with pure code and ending with session orchestration. Existing end-to-end tests were the judge, and agents could not change them. Their [account](https://blog.github.com/ai-and-ml/generative-ai/migrating-the-github-copilot-runtime-to-rust-using-copilot/) says most regressions came from missing end-to-end coverage.

**Where this plan differs.** GitHub swapped Rust into the running TypeScript program piece by piece, then deleted the old code. That suits a team that owns the original. Here upstream changes daily and belongs to others, so the swap happens between processes instead.

**From the Discord article.** It is [commentary on an unfinished rewrite](https://www.andrealosavio.com/en/blog/discord-rust-client-rewrite), with no method or test detail. Two points stand out: Discord builds the new client beside the old one, as here, but it uses GPUI on desktop only, with native interfaces on mobile. This plan goes further by using GPUI on iOS and web too.

**Working rules**

1. Generate Rust message types from upstream’s schemas. A trial export to JSON Schema worked for all 610 session messages. About 14 spots use features JSON Schema cannot express and need handwritten types.
2. Unknown fields are ignored and unknown list items are skipped, as upstream requires. Rust’s default of rejecting unknown variants would break this.
3. Split large files along the domain lines above, but keep each rule’s behavior identical. Improvements come in a later, separate change.
4. Agents porting code may not edit the captured baselines or the comparison tests.
5. The Rust daemon uses its own data folder and imports from Paseo’s. Two daemons never share one folder. The GPUI client keeps Paseo’s test IDs as element names, so the existing interface tests can be reused.

**Encoding rules, to settle before types are generated**

- **Text.** JavaScript can send half of an emoji in a streamed chunk. Rust’s standard JSON library, `serde_json`, rejected one in a quick test, so streamed text needs its own type.
- **Numbers.** JavaScript writes 42 where Rust writes 42.0 for the same decimal value, also tested. Each number field must be marked whole or decimal.
- **Absence.** Missing, null and empty are three different values, and JavaScript’s `||` treats an empty string as missing.

**Rules for agents writing port code**

- One slice per task and one worktree per agent.
- Two separate reviews: one against the TypeScript, one looking for restart, ordering and cancellation faults.
- Automated checks reject stubs, skipped tests and a falling number of assertions.

Anthropic’s [Rust port of its Messages API](https://www.anthropic.com/research/migrating-api-to-rust) shows why recordings of real use matter. It passed about 98% of its tests while only about a quarter of production inputs matched. This project has no production traffic to replay, so its evidence will be weaker.

The checks named in the phase table are defined in the [comparison test design](test-design.md).

## Phases

Phase 3 is the first point where the Rust daemon can be used every day, using Paseo’s existing apps until each GPUI client is released.

*Diagram: Daemon and GPUI client can be built in parallel after Phase 0 (Phase order: two tracks after a shared baseline)*

Daemon track\
Client track\
0 Baseline · captures, · tests and · early trials\
1 First agents · Codex and Claude, · end to end\
2 Providers · OpenCode, ACP, · agent tools\
3 Daily daemon · Git, terminals, · files, relay, schedules\
3.5 More of the daemon · connected hosts, · plugins\
7 Breadth · voice, · other providers\
4 GPUI client, all targets · desktop, iOS and web from screen one; · the desktop app is released first\
5 iOS release · VoiceOver, keys, · file pickers\
6 Web release · screen readers, · plain HTTP\
Shaded: first versions for daily use.

| Phase | Delivers | How it is checked | Done when |
| --- | --- | --- | --- |
| 0. Baseline and trials | First, recorded sessions from the published 0.22.4 daemon, before any Rust is written. Then the scope list, the process contract, screenshots, a speed and memory baseline, and generated Rust message types. Trials: Claude through the Node helper, Antigravity over ACP, the terminal engine on Linux arm64, a long streaming chat, input methods, and GPUI on a real iPhone and in browsers. | Check: wire-schema. Rust reads and writes back every recorded message with the same meaning. The original is compared with itself first, to find noise. | Ten runs of the original against itself show no unexplained difference, the maintainer has approved the scope list, and each trial has a written result |
| 1. First agents end to end | Rust daemon with handshake, an equivalent of Paseo’s development-only mock provider, which the browser tests rely on, Codex, and Claude through the Node helper; create, stream, approve, interrupt, stop; saved to SQLite | Checks: daemon-replay, and provider-tape for Codex and Claude. The unmodified `paseo` command and web app connect to it. The same scripted session runs on both daemons and the messages are compared. | A Codex task and a Claude task, each started from the existing app, finish on the Rust daemon, survive a reconnect mid-turn with no lost or repeated text, and continue after a restart |
| 2. Provider orchestration | OpenCode through its web server and Antigravity over ACP; model lists, options, resume, rewind, subagents, queued messages and history import. Then agents that start, message and wait for other agents, through Paseo’s agent tools. | Check: provider-tape. One contract suite runs on every provider using recorded sessions, so it costs nothing. A small live run per provider precedes each release. | Claude, Codex, OpenCode and Antigravity pass the contract suite, each resumes a session the TypeScript daemon created, and one agent can hand work to another on a different provider and get the result |
| 3. Daily-use daemon | Projects, worktrees, Git and diffs, pull requests, files, terminals, pairing, permissions, relay, push messages to phones with Paseo’s app; schedules; serves the existing web app; imports existing data | Checks: daemon-suite, daemon-random, cli-output, terminal-screen, saved-data, relay-vectors, speed-budget. Upstream’s browser tests and command tests run against the Rust daemon. Kill, restart and slow-client cases are run on purpose. | Every test marked for Phases 1 to 3 passes, and the maintainer uses it as the main daemon for two weeks with no lost work, on macOS arm64 and both Linux targets |
| 3.5. More of the daemon | In this order: connected hosts, reached directly; the Node host for plugins, first with the permitted built-in ones and network tunnels, then with third-party ones, and their screens in Paseo’s own apps; tools with which agents use the browser of Paseo’s desktop app | Checks: daemon-suite, plugin-host. Upstream’s example plugins and a sample of community plugins run unmodified on both daemons. | Every test marked for Phase 3.5 passes |
| 4. GPUI client on all targets, desktop release | Shared screens running on macOS arm64, Linux arm64 and x86-64, iOS and web: first hosts, workspace list, chat, composer and approvals, then diffs, terminals and settings. The desktop app also starts its own daemon, has the in-app browser, where the user can pick an element and comment on it for the agent, and is released first. | Checks: desktop-ui, speed-budget, and the chat flows of ios-ui and web-ui. Every shared screen builds for all three targets on each change. The same scripted actions run in the original and the port, comparing results, protocol traffic and layout. Keyboard, input methods and screen readers are checked by hand. | The maintainer approves the chat screens before the rest are built, can then do a full day’s work without the Electron app, and can start, follow and approve a task from the iOS and web builds |
| 5. iOS release | VoiceOver, hardware keyboard shortcuts, file pickers, push notifications, QR pairing, and any patches needed to GPUI’s iOS backend | Check: ios-ui. Release criteria on a real iPhone: VoiceOver, hardware keyboard shortcuts, Japanese input, smooth 120 Hz scrolling of a long chat, a working terminal, waking from background, push notifications. | It meets the criteria over the relay, installs through TestFlight, and replaces the Expo app in the maintainer’s daily use |
| 6. Web release | GPUI web build served by the daemon; a bridge from GPUI’s accessibility tree to the browser; a single-threaded WebGL2 build, for daemons opened over plain HTTP | Check: web-ui. Release criteria in current Chrome, Safari and Firefox: accessibility first, since a trial build exposed only one unnamed text field to screen readers; then text input, copy and paste, file choice, start time and download size. | It meets the criteria over both HTTPS and plain HTTP, and the daemon serves it in place of the current web app |
| 7. Breadth | Plugin screens in the GPUI apps on macOS, Linux and the web; voice, the screens for schedules, Hub, outside MCP access, remaining providers; updates that the daemon installs itself, and usage of accounts | Check: plugin-host, now with the GPUI apps. | The chosen plugins look and behave the same, and unsupported ones fail with a clear message |

Phase 3.5 is planned. Once Phase 3’s work is finished, the maintainer decides whether it starts. How connected hosts sign in to each other is a design that the maintainer approves before it is built.

iOS and web builds run from the first screen in Phase 4; Phases 5 and 6 are the work to release them. iOS is released before web because its GPUI backend is further along (guess). Phase 4 can begin right after Phase 0, because it can be developed against the existing daemon. With one person directing the work, Phases 1 and 2 should still come first **(guess)**, since provider orchestration is the stated priority.

No dates are given. Phase 1 will supply the first real measure of pace.

### Scope list and process contract

Two Phase 0 documents keep later phases honest.

- **Scope list.** Every upstream browser, command and daemon end-to-end test is marked with a phase, or left out with a reason. The maintainer approves it, and agents writing port code cannot edit it.
- **Process contract.** This is what other programs expect of the daemon besides messages: how it starts and stops, `paseo.pid`, the owner socket, `/api/status` and environment variables.

## Keeping up with upstream

Every two to four weeks, sort upstream’s changes into port now, defer or not applicable. Protocol, security and provider changes come first. A generated table links each upstream file to its Rust location and its evidence.

Test the Rust daemon against both the 0.22.4 apps and the latest released ones, because App Store updates arrive on their own schedule.

**Stop and rethink if:**

- One catch-up takes more effort than new porting in the same period. Cut scope.
- Phase 0 cannot get the original to match itself. No later comparison would mean anything.
- The Phase 4 chat screens are no better than upstream’s own GPUI client in speed, memory or ease of change. The Rust daemon would still be useful on its own.

## Risks and guesses

The largest risk is scope: the interface alone is about 457,000 lines, and upstream adds to it daily.

| Risk | What limits it |
| --- | --- |
| The port never catches upstream | Fixed baseline and scope (decisions 2 and 3), the stop conditions above, and a Phase 3 that is useful even if the GPUI client is late |
| Vendors change their agent programs or their terms without notice | One contract suite per provider, a small scheduled live run, and a check of each vendor’s terms before every release |
| GPUI is not ready for iOS or web | Trials in Phase 0 and builds on every change show problems early. Paseo’s own apps keep working with the Rust daemon until the criteria in Phases 5 and 6 are met |
| Rich text costs more than expected in GPUI: markdown, maths, diagrams, code editing, selection | Trial it in Phase 0; reuse upstream’s markdown and terminal code where it fits |
| GPUI itself changes under the project | Pin one version and upgrade it as its own change |
| Bugs are blamed on upstream’s apps when users mix them with this daemon | Report a distinct daemon name and version, and keep the project clearly unofficial |

**Not yet verified**

- Upstream’s in-process test setup needs an adapter before its daemon tests can launch a Rust program. The effort is a guess; the command and browser tests look easier, because they talk to a running daemon.
- Claude passed a live run from Rust through the Node helper. Antigravity and Codex connected, but neither has completed a live run yet.
- Upstream’s GPUI client has been exercised on x64 Linux and Apple silicon only. Linux arm64 is untested there, and GPUI’s own automated checks cover only x86-64 Linux, so Phase 0 includes a build test.
- Reading existing Paseo data from Rust looks practical, because agents, workspaces and timelines are in SQLite. It has not been tried.

## Sources

- [Paseo source](https://github.com/getpaseo/paseo) at commit `ed8ff29`: architecture, provider, protocol, data model, terminal worker, relay, plugin and testing docs, plus `packages/app/gpui/README.md`. Line and commit counts were measured from a clone.
- [GitHub: migrating the Copilot runtime to Rust](https://blog.github.com/ai-and-ml/generative-ai/migrating-the-github-copilot-runtime-to-rust-using-copilot/)
- [Andrea Losavio: Discord’s Rust client](https://www.andrealosavio.com/en/blog/discord-rust-client-rewrite)
- [This Month in GPUI, November 2026](https://zed.dev/blog/this-month-in-gpui-2026-11): iOS backend described as experimental
- [Agent Client Protocol crate](https://docs.rs/crate/agent-client-protocol/)

* [Anthropic: migrating the Messages API to Rust](https://www.anthropic.com/research/migrating-api-to-rust)

The iOS, web and Linux arm64 findings come from a trial app built with GPUI 0.3.0. See [findings.md](findings.md).
