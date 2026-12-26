# Show web pages with Chromium on desktops

Status: accepted

## The question

Paseo's desktop app has a browser pane. People open their web app beside the chat, pick an element, write what should change,
and the agent gets the element's selector, styles, place in the page, React source and picture. Agents can also use the pane
themselves: they open, read, click, fill, scroll and take pictures. Tabs keep separate profiles, and pages of another host
come through a proxy. The same app shows HTML files as pages.

All of this uses the Chromium that Electron brings. GPUI draws no web pages, and it has no public way to show another
program's pictures on Linux without copying them. On Wayland, a program can't put another program's window inside its own. So the port
has to choose an engine, and a way to bring its pages into a GPUI window.

The plan leaves the in-app browser for later. The maintainer wants it in Phase 4, beside the other desktop work.

## The decision

The desktop apps for Linux and macOS show the browser pane with Chromium, through the [Chromium Embedded
Framework](https://chromiumembedded.github.io/cef/) (CEF). Its pages are drawn off screen, and GPUI shows the pictures. The
previews of HTML files on Linux and macOS use Chromium too, and until then show the file's source with a notice. The
maintainer decided this, so that a desktop has one engine for all web pages. Only the iPhone uses the WebKit of the system.
The web app keeps its sandboxed frame.

- **A program of its own.** CEF runs in a separate program, the browser host. The app talks to it over a pipe and gets the
  pictures through shared memory. A crash of the browser then does not end the app. It also keeps CEF's demands on the main
  program of a Mac away from GPUI.
- **The library is [`cef`](https://crates.io/crates/cef)**, by the Tauri project, under Apache-2.0 or MIT. The trial starts
  with 156.7.0, for Chromium 156. Only the browser host uses it, from a workspace of its own, so other builds need neither
  CEF nor CMake.
- **Chromium's sandbox stays on.** Where a system does not allow it, the pane says so and stays closed. It never runs without
  it.
- **The browser is a separate download**, offered when somebody opens the pane or a preview for the first time. The app
  checks its signature. So the app stays small, and a new Chromium does not need a new app.
- **Updates follow CEF's extended channel.** It gets security fixes in between, and moves to a new Chromium about every 8
  weeks. A scheduled check looks for a new build each day. A build with security fixes reaches users within 7 days.
- **What the pane does is Paseo's.** Its scripts for picking elements and for reading pages are taken over with a notice.
  Agents control pages through Chromium's DevTools protocol, as they do in Paseo.

### Plan

1. **A trial on Linux and on a Mac.** One page in a GPUI window, with the limits listed below. The maintainer sees the
   results before anything else is built.
2. **The browser host and its protocol**, with tests that need no window.
3. **The pane**, in crates of its own: address bar and tabs, then profiles, picking elements and comments, control by agents,
   and the proxy to other hosts. Each part is a pull request.
4. **The preview of HTML files on Linux and macOS**, with the rules that the web app already has.
5. **The download, its signature and the scheduled check**, before the first release with the pane.

## Other options

- **WebKitGTK, drawn off screen**, from the Linux distribution. It is LGPL, adds nothing to our download, gets its security
  fixes from the distribution, and is packaged by Ubuntu, Debian, Fedora, Arch and others.
  [zgx](https://github.com/zeronsh/zgx/pull/1150) shows that it works on X11 and Wayland. Picking elements would work,
  because it only needs scripts in the page. It is the better choice for a preview alone. But pages look as in Safari and not
  as in Paseo, control by agents would have to be written again, and Mac and Linux would need different code. It also depends
  on GTK 3, which WebKit will drop one day.
- **WPE WebKit**, made for drawing off screen. Its new interface needs version 2.54, which Ubuntu 24.04 does not have. We
  would have to build and ship WebKit ourselves, about 30 MB packed, and still have the differences from Chromium.
- **The web view of the system on the Mac**, for the pane or only for the preview. It costs nothing to ship. But a person
  would see pages in one engine on the Mac and in another on Linux, and we would keep two ways to show them.
- **`wry`**, which wraps the web views of the systems. On Linux it needs X11.
- **Servo.** It is written in Rust, under MPL-2.0, and has a library for this. But it still supports less of the web.
- **The Chrome that a person has installed**, controlled from outside. Nothing to ship, but it is not there for everybody,
  and the pane would depend on a program that we do not choose.
- **CEF inside the app** instead of beside it. It saves the pipe, and on a Mac its own view could be used as it is. But a fault in it ends the app, the app could not start
  without it unless it is loaded by hand, and on a Mac GPUI's application object would have to follow CEF's rules.

## What this costs and brings

- Pages look and behave as in Paseo and in Chrome, and one engine serves Linux and macOS. CEF also exists for Windows.
- **Size.** These are CEF's own archives for 156.0.35. They also hold parts that users do not need:

  | System | Archive |
  | --- | --- |
  | Linux x86-64 | 262 MB |
  | Linux arm64 | 320 MB |
  | macOS arm64 | 106 MB |

  Another GPUI app measured what it ships on Linux: [157 MB to download and 376 MB on
  disk](https://github.com/usezoes/zoes/pull/735). Paseo 0.22.4 itself is a download of 151 MB for Debian and 205 MB for a
  Mac.
- **Memory.** The same app measured about 330 MB more for an open page, and nothing while none is open.
- **Security becomes our work.** Chromium gets fixes every week or two, and nobody but us brings them to users. If the
  project stops doing it, the pane has to be switched off.
- **Each picture is copied in memory**, because GPUI 0.3.0 only takes video pictures directly, and only on Apple's systems.
  The app above used 41% of one processor core in all, Chromium included, for a page that moves at 60 pictures a second.
  After it changed GPUI to avoid the copies, it was 24%. On a Mac there may be a way without copies: GPUI's `NativeView`
  shows a view of the system beneath what GPUI draws, and such a view can show a picture that the browser host shares. The
  trial tries it.
- **Off screen, the app does what a window would do**: keys and input methods, the clipboard, menus, file choosers,
  downloads, dialogs and the shape of the pointer.
- **Ubuntu 23.10 and later block Chromium's sandbox** unless a system file allows it. Our package for Debian and Ubuntu can
  install that file. An AppImage cannot.
- **Licenses.** CEF is under the BSD license. Chromium contains many more, and CEF ships the list, which has to come along.
- **Video.** CEF's builds leave out H.264 and AAC **(guess, to be checked in the trial)**. Paseo plays them.
- **New packages: 30** that the clients do not have yet, all in the browser host's own lock file. On Linux only `cef` and
  `cef-dll-sys` end up in the program, and on a Mac also `libloading`, `objc2` and small helpers. The rest downloads CEF
  while building.

## How to check it

- Paseo's seven desktop tests of the browser are the measure: tabs, profiles, focus, filling in forms, permissions, dragging
  tabs and the proxy. The same steps run in the original and the port.
- `cef` is named only in the workspace of the browser host.
- A test starts the browser host without a sandbox and expects it to refuse.
- The scheduled check fails when the shipped Chromium is behind CEF's extended channel for more than 7 days.

### What the trial has to show

| | Limit |
| --- | --- |
| The page is seen on Wayland, on X11 and on a Mac, also at scale 2 | All three |
| A click, a key and the wheel reach the right place, and Japanese can be typed | All of them |
| Typing until the letter is seen | 50 ms |
| A page that moves, 1200 by 800 at scale 2 | 60 pictures a second, with less than half a core for the copies |
| The same page on a Mac, through `NativeView` | Shown without copies, with a menu over it |
| A crash of the browser | The app goes on and offers to load the page again |
| The sandbox on Ubuntu 24.04 | On, and the file that this needs is known |
| Picking an element with Paseo's script | The same result as in Paseo |
| A newer CEF of the same version without building again | Works |
| Size of the download and on disk | Measured |

The trial downloads CEF once for each machine, 262 MB for Linux and 106 MB for a Mac, or a newer build of about the same
size. It needs CMake and a C++ compiler to build. Nothing of it goes into the app or into a release.
