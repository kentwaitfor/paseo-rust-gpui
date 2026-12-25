# Use rio-vt as the terminal engine

Status: proposed

## The question

A terminal engine reads the output of a program and keeps the screen, the history and the modes. The port needs one in
two places. The daemon answers the program's queries, and saves the terminal for clients that attach later. A client
draws the terminal from the raw output that the daemon sends it.

Paseo 0.22.4 uses xterm.js in both places, in JavaScript. The port has no JavaScript in its clients, so another engine
is needed at least there. Any other engine behaves differently in some corners, and [the plan](../port-plan.md) asks
for the behavior of 0.22.4. So this is a choice of which differences to live with, and it has to be made before the
terminals of Phase 3 are built.

The plan wanted to reuse Paseo's `paseo-ghostty-vt`. [The trial](../findings.md) compared that library with Paseo's
newer main, which has moved to Ghostty, and not with 0.22.4.

## The decision

The daemon and the GPUI clients both use [rio-vt](https://crates.io/crates/rio-vt) 0.5.32, the terminal core of the Rio
terminal. This replaces the reuse of `paseo-ghostty-vt` in the plan. The main reason is that rio-vt is made to be
embedded in other programs, as xterm.js is, and that it needs no build tools beyond a C++ compiler.

- **Each side has a port.** The daemon's logic and the client's terminal view name what they need from a terminal, in
  their own words. rio-vt sits behind that in an adapter, and none of its types appear outside of it.
- **The version is pinned exactly**, with its default features off. An update is its own pull request and has to pass
  the comparison below.
- **The port follows 0.22.4 where it can do so outside the engine.** It decides which queries are answered and how,
  and writes the saved terminal itself.
- **What remains different is an exception to parity**, listed here and nowhere else:

| Difference from 0.22.4 | Scenarios | Why it is accepted |
| --- | --- | --- |
| Not known yet. The results of the 71 scenarios go here | | |

This record can only be accepted once the table is filled in.

**Ghostty is the fallback.** The port changes to it if differences remain that people would notice daily and that cannot
be fixed without changing rio-vt itself.

## Other options

- **Ghostty (libghostty-vt 1.1.0)**, the fallback, through Paseo's crate for the client and our own piece for the daemon. It is the
  best tested option: 52 of the 71 scenarios are the same as in 0.22.4, 6 differ only in blanks, and 13 really differ,
  most of them in answers to queries that the port could adjust. Paseo itself is moving to it, and its crate already has
  input, selection and search. But the library is written in Zig. Paseo ships a ready-made build for Macs only, so Linux
  would need the Zig compiler or a build that we publish and keep up to date, and the Rust side needs bindgen. It was not tried in a browser.
- **Alacritty (alacritty_terminal 0.26.0)**, Apache-2.0. It is the engine of a widely used terminal. It was not run
  through the scenarios, so nothing is known about how close it comes.
- **xterm.js in a Node helper for the daemon.** That would match 0.22.4 exactly on that side, and the daemon already has
  a Node helper for Claude. But every terminal would depend on Node, and the clients would still need another
  engine, so the two sides would disagree in the corners where engines differ.

## What this costs and brings

- One engine on both sides, as in 0.22.4: a client shows what the daemon saved.
- `cargo build` is enough. A test build without default features worked with stable Rust, and needed no Zig, bindgen or
  ready-made library.
- **It is not Rust all the way down.** rio-vt always uses `simdutf`, which compiles C++, so a build needs a C++ compiler
  and a fault in that part is not contained. A build for the browser leaves it out.
- The licenses are permissive: rio-vt is MIT, and so are its own helper crates and `simdutf`. All other crates that it
  adds offer MIT, Apache-2.0 or a similar license. One, `unicode-ident`, also has data under the Unicode license, and is
  used only while building.
- **We write more ourselves.** rio-vt's own way to save a terminal covers the visible screen, not the history, so the
  daemon needs its own. Turning key presses into bytes is not part of it either, while Paseo's crate has that.
- **It is young.** The crate was first published in July 2026 and changes often. Pinning it and the ports keep a later
  change of engine small, but do not make it free.
- Terminals still run in worker processes of their own, so that a fault ends one worker and not the daemon.

## How to check it

- The check `terminal-screen` runs the 71 scenarios through the engine and compares replies, titles, saved terminals and
  screens with what 0.22.4 gave. Only the differences in the table above may remain.
- `rio_vt` is named only in the two adapters and their tests.
- `Cargo.toml` pins the version with `=` and turns the default features off.
