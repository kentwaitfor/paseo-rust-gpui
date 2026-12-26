# Package the desktop app with its daemon and Node

Status: proposed

## The question

Paseo's desktop app is one download. It brings its daemon, the Node that the daemon runs in, the command `paseo` and a
browser. Nobody has to install anything else before the first agent runs, except the agent's own program.

The port has an app and a daemon in Rust, but no package. Before the first release somebody has to know what a package
holds, which kinds there are, and what they are called. These facts limit the answer:

- Claude runs through Anthropic's Agent SDK, which needs Node. The built-in plugins will need it too.
- The port has to work beside Paseo on the same machine. It has a data folder and a port of its own for that.
- [The browser is a separate download](2026-12-26-show-web-pages-with-chromium-on-desktops.md), and never runs without
  its sandbox. Newer Ubuntu allows a sandbox only to programs that a file of the system names.
- Paseo's command is a program for Node. It starts Paseo's own daemon when it is asked to start one.
- Anthropic's SDK says "All rights reserved", and points to [Anthropic's
  terms](https://code.claude.com/docs/en/legal-and-compliance). Nothing in them clearly lets us pass it on in a
  package of ours, and nothing clearly forbids it.

## The decision

The desktop app is a package with everything that it needs to start, except the browser and Anthropic's SDK.

- **A name of its own.** The app is called "Paseo RS" and its package `paseo-rs`, with an icon of its own. So it can
  be installed beside Paseo, and nobody takes it for Paseo's.
- **What is inside:** the app, the daemon, the daemon's helper for Claude, Node, the command `paseo-rs`, and the
  licenses of all of it. On a Mac, programs are in `Contents/MacOS` and everything else is in `Contents/Resources`.
- **Kinds:** a disk image for Macs with Apple's chips, and a `.deb` and a `.tar.gz` for Linux on x86-64 and arm64. An
  `.rpm` is next. An AppImage comes last.
- **The command `paseo-rs`** is Paseo's own command, made into a few files without what it does not use. It gets our
  data folder and port. Starting a daemon goes to ours, and never to Paseo's.
- **Anthropic's SDK is loaded from npm** when Claude is used for the first time, in a fixed version with a known
  checksum. The app says what it loads and from where. If Anthropic says that we may pass it on, it goes into the
  package.
- **The packages are made by a script of this repository**, with the tools that macOS and Debian bring. It is the same
  script on GitHub and on one's own machine.

## Other options

- **The name "Paseo".** Links, folders and pictures would match the original. But both apps would want the same place
  in the system, and a person could not tell whose app they have.
- **Asking people to install Node.** The package would be about 30 MB smaller to download, and Node would get its
  fixes from elsewhere. But Claude would fail on a fresh machine, which does not happen with Paseo, and we could not
  know the version.
- **The SDK in the package**, as Paseo does it. Claude would work without npm and without waiting. The maintainer
  would have to be sure that the terms allow it.
- **All of Paseo's kinds at once.** People on Fedora and those who like AppImages would not have to wait. Each kind
  has to be tried on real systems, though. An AppImage also can't install the file that the browser's sandbox needs on
  newer Ubuntu.
- **`cargo-packager`**, which makes disk images, `.deb` files and AppImages. It would save code of our own. But it is
  a new tool to follow, and nobody has tried it here with an app that has other programs and a second app inside.
- **A command of our own in Rust.** It would need no Node and start faster. It is about 21,000 lines of Paseo's to
  write again, and the plan keeps Paseo's command.

## What this costs and brings

- A fresh machine needs one download, as with Paseo. It is about 70 to 120 MB **(guess, until a package is made)**,
  and Paseo's is 151 to 204 MB for the same systems.
- The first use of Claude needs the network and npm's servers. Without them, Claude says so, and the other agents
  work.
- **Node becomes our work.** Its security fixes reach people only with a new package of ours.
- Paseo's command, as one bundle, is about 4.4 MB, measured with 0.22.4 on macOS. All 314 packages that it asks for
  are 663 MB, and 340 MB of that are a copy of Claude Code. That the bundle works the same is **not tried yet**.
- Linux on arm64 is more than Paseo offers.
- People with Fedora or an AppImage have to use the `.tar.gz` at first. Each kind that is missing gets an issue.
- The script has to be kept working on two systems.

This record leaves open how the packages are signed, how the browser gets its file on Ubuntu, and how the app updates
itself.

## How to check it

- A test starts the app from each package on a machine without Node, and waits until its daemon is ready.
- A test runs `paseo-rs daemon start` in a made-up home folder, and the daemon that runs then is ours.
- The script fails if a package holds anything of Anthropic's, or if a program or library in it has no license in its
  list.
- Paseo and the port are installed on the same system, and each starts its own daemon.
