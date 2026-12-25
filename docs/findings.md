# Findings from the trials

Short trials ran in December 2026, before the port's own code. They were throwaway programs and are not in this
repository. This page keeps what the port should know.

## AI providers

| Provider | Route tried from Rust | Tested against | Live run with an account |
| --- | --- | --- | --- |
| Claude | Official Agent SDK 0.3.354 in a Node helper | The real program, with a scripted model | Passed |
| OpenCode 2 | `opencode serve`: HTTP and an event stream | The real program, with a scripted model | Passed |
| Codex | `codex app-server`: JSON messages over its input and output | The real program, with a scripted model | Connected only |
| Antigravity | `agy acp`, with the official Rust ACP library 5.10.0 | A scripted stand-in | Connected only |

Permissions, interrupting and resuming worked with all four against the scripted side.

**Design**

- One provider port fits all four. Nothing about a vendor has to show in it.
- The core has to own the state of a turn, and give each prompt exactly one end, also when an interrupt races with
  completion or a process dies.
- Stop the process group, not only the process. On macOS also look up the program's descendants first, because Codex
  runs commands in groups of their own, and they outlive it. After a crash of the provider they can't be found this
  way. The port needs a mark that survives, such as `PASEO_AGENT_ID` in the command's environment.
- Half of a surrogate pair, which JavaScript allows, breaks Rust's JSON parser. The ACP library silently drops the
  whole message, so such agents need a repair step in front of it.

**Claude**

- Paseo removes `CLAUDE_CODE_ENTRYPOINT`, the marker that says the SDK started `claude`. The port should not.
- Paseo calls `cancelAsyncMessage`, which the SDK does not declare, to withdraw queued prompts. One prompt at a time
  avoids it.

**Codex**

- Paseo introduces itself with one of Codex's own names. OpenAI's guide says this field identifies your client, so the
  port should send its own.
- Set `approvalsReviewer: "user"`. Some accounts otherwise let a model decide.
- Its approval reply has no field for the user's reason.

**OpenCode**

- By default it ran a shell command without asking. Open and resume every session with rules that ask before shell
  commands and edits. Whether such rules weaken a `deny` in the user's settings is untested.
- A refusal without a message ends the turn, so always send one.
- OpenCode 1 has a different interface, which was not tried.

**Antigravity**

- `agy` sends a used-up quota as ordinary reply text and ends the turn normally. The port has to mark that turn as
  failed. Matching the wording is fragile, so keep it in the adapter.
- With ACP, take the end of a turn from the library's ordered callback. It promises no order for awaited replies.
- Paseo also handles turns that end while a command still runs, and history order before version 1.5.15.

Not tried with any of them: subagent timelines, tool servers, images, model choice and prompts sent during a turn.

## Terminal engine

Paseo's Rust crate `paseo-ghostty-vt` draws a terminal and can be reused for the client. It answers no queries and
cannot save a terminal, so the daemon needs a second piece on the same library, libghostty-vt 1.1.0. A trial of that
piece was compared in 71 scenarios with the engine of Paseo's newer main (`ed8ff29cf`), which is libghostty-vt too.

**Paseo 0.22.4, the version that the port matches, does not use Ghostty.** Its daemon runs xterm.js (`@xterm/headless`
6.1.0-beta.334 with `@xterm/addon-serialize` 0.14.0), and its app draws with xterm.js.

A record [proposes rio-vt](adr/2026-12-25-use-rio-vt-as-the-terminal-engine.md) in place of this library.

Against Paseo's newer main:

| Platform | Result |
| --- | --- |
| Linux x86-64 | 71 of 71 match |
| Linux arm64, emulated | 71 of 71 match. Not run on real hardware |
| macOS arm64 | 70 match. One keeps 133 fewer lines of old history |

Against 0.22.4, 52 of the 71 scenarios are the same on macOS arm64. This does not count colors 0 to 15 that are only
written in another code, and the raw text that the daemon reports for an empty screen. Another 6 differ only in blanks at
the end of the last lines that are kept when a terminal exits. The other 13 differ in these ways:

- **Answers to queries.** 0.22.4 does not answer queries about modes, settings and secondary device attributes, and
  writes the extended cursor position in another form. The port sends the answers itself, so it can match this.
- **Emoji with a skin tone in vim.** Vim sends the two parts separately. xterm.js joins them. Ghostty leaves two more
  blanks, which moves the rest of the line.
- **Resizing** wraps long lines differently, and keeps 56 lines of history instead of 53 in the scenario.
- **The control character U+0085** starts a new line in xterm.js only.
- **Long history.** xterm.js keeps exactly 10,000 lines, Ghostty 9,833 on a Mac.
- 0.22.4 loses some bold text when a client reconnects. Ghostty keeps it.

What the trial found about the library:

- **History length differs on a Mac.** The library drops old lines a block at a time, and rounds blocks up to memory
  pages, which are 16 KB there and 4 KB on x86-64 Linux.
- **A crash is not contained.** A fault in the native library ends its process, so terminals must stay in worker
  processes.
- **Paseo's newer main loses input modes when a chunk of output ends in a lone ESC.** A client that
  reconnects may then be told that application cursor keys are still on.
- Paseo's newer main drops the library's answers to OSC 4, OSC 21 and XTVERSION, and always ends color replies with ST.
- libghostty-vt is MIT and bundles highway, simdutf, uucode, wuffs and translate-c. All of them need a notice when
  the port ships them.
- If the native library fails somewhere, its WebAssembly build is what the daemon of Paseo's newer main runs.
  Hosting that from Rust was not tried.

## GPUI 0.3.0

One small app with a chat, a message box and a terminal ran on every target.

| Target | Result | Time between frames while a long reply streams |
| --- | --- | --- |
| Linux x86-64, X11, no graphics card | Works, except for the input method fault below | Median 16.0 ms, 95% within 16.1 ms |
| Chromium, WebGL2, no graphics card | Works, without a screen reader | Median 20.2 ms, 95% within 28.6 ms |
| macOS, 60 Hz | Works, with VoiceOver and Japanese input | Median 16.7 ms, 95% within 16.8 ms |
| iPhone 15, 60 Hz | Works, with Japanese input. VoiceOver not checked | Median 16.6 ms, 95% within 16.9 ms |

Wayland, arm64 Linux, WebGPU, Safari, Firefox and a hardware keyboard on iOS were not tried.

- **X11 input methods can stay off until restart.** It happened in 2 of 3 launches with fcitx5. `X11Client::enable_ime`
  runs on focus, before the connection to the input method is ready. The server refuses, and GPUI drops the connection.
- **iOS has no accessibility tree,** so VoiceOver would find nothing. `accesskit_ios` 0.1.2 uses the same `accesskit` as GPUI
  0.3.0, so connecting it is the first thing to try. It means patching GPUI. The source also shows no hardware keyboard
  handling and no file pickers there.
- **The web has no accessibility tree either.**
- **VoiceOver on macOS** reads a message only if it is a `Label` with its text as `aria_value`.
- The web draws empty boxes for Chinese, Japanese and Korean unless `CanvasFontFallback::EmojiAndCjk` is set.
- The web build was 20 MB, or about 4.7 MB with Brotli, before `wasm-opt`.
- A terminal must place each non-ASCII cell by column, or wide characters push the rest of the row off the grid.
- A terminal must call `window.invalidate_character_coordinates()` when its cursor moves, or the input method's window
  opens in the wrong place.
- UIKit and browsers send Backspace only when there is text before the caret, so a terminal has to offer a placeholder.

## The original daemon and app

- Paseo 0.22.4 sends `AgentMode.permissionTier`, which its own schema leaves out. The Rust types add it.
- On macOS `/bin/sh` draws its prompt again after a resize, and project details arrive in an earlier message than on
  Linux. That is why each system has its own recordings.
- The desktop app saves its agents between starts. In a test, two agents waiting for an answer were drawn from that
  copy as running for over 30 seconds.
- The desktop app opens a new workspace for the addresses `/schedules` and `/settings/<section>`.

### Speed and memory to match

The original on an Apple M2 Pro with 16 GB, seven repeats, using the mock provider. `parity/speed` has the rest.

| Daemon | Middle value | Range |
| --- | --- | --- |
| Start until it accepts a connection | 1,659 ms | 1,632 to 1,665 |
| Memory when idle | 366 MB | 366 to 367 |
| Memory after eight long answers and a large terminal output | 394 MB | 393 to 397 |
| Reply to a workspace list request | 0.22 ms | 0.21 to 0.24 |
| First text after sending a message | 26 ms | 26 to 27 |
| Processor time for eight long answers at once | 2,250 ms | 2,190 to 2,300 |
| 200,000 lines of terminal output | 340 ms | 336 to 349 |

| Desktop app | Middle value | Range |
| --- | --- | --- |
| First paint | 752 ms | 738 to 772 |
| Workspace list shown | 1,057 ms | 976 to 1,090 |
| Memory when idle | 355 MB | 306 to 366 |
| Memory after a 1,500-word reply | 532 MB | 520 to 546 |
| Time between frames during that reply, 95% within | 17.4 ms | 17.2 to 17.6 |

The daemon's memory adds up two processes, so memory they share is counted twice. The app's counts it once. Other
programs were using part of the processor when the app was measured, so measure again if the port comes close.
