# The program that runs Chromium

The browser pane of the app shows its pages with Chromium, on Linux and on the Mac.
[A decision](../docs/adr/2026-12-26-show-web-pages-with-chromium-on-desktops.md) says why. Chromium runs in this program and not in
the app, so a crash of it does not end the app.

`paseo-browser-host` opens no window. It takes messages from its standard input, writes its answers to the standard output,
and puts the pictures of the pages into shared memory. `clients/paseo-browser-link` has the messages. When the app is gone,
its input ends, and it leaves.

## Build and test it

```sh
node browser/build.mjs            # downloads CEF, which is Chromium as a library, and builds the program
node browser/build.mjs --test     # also runs the tests with the real Chromium
```

On a Mac, Chromium uses the clipboard of the system. Tests that copy or paste would replace what you have copied, so there
they only run with `--test --clipboard`.

The program is then in `browser/target/paseo-browser-host`, with everything it needs beside it. The download is about
260 MB on Linux and 106 MB on a Mac, and the script checks it against a known SHA-256. The tests load pages only from
your own machine.

Ubuntu 23.10 and later allow Chromium's sandbox only to programs that a file in `/etc/apparmor.d` names:

```sh
node browser/build.mjs --apparmor | sudo tee /etc/apparmor.d/paseo-browser-host
sudo apparmor_parser --replace /etc/apparmor.d/paseo-browser-host
```

A Mac needs CMake and Ninja for the build. There the program is `paseo-browser-host.app`, because Chromium finds its library
and its helpers only inside of an app bundle. Its signature is good for your own machine only. Keep the app and the folder
for its data off external disks: the system asks before a program may use one, and Chromium's helpers wait for the answer
without end.

## How pictures get to the app

On Linux, the program writes each picture into memory that both sides see. A Mac has a way without the processor: a picture
stays with the graphics chip as a surface. The app opens a port with `clients/paseo-browser-surfaces` and passes its name with
`--surfaces-to`. The program sends a few surfaces through it for each page and draws into those that the app does not show.
The app takes surfaces only from the program that it started. Without `--surfaces-to`, a Mac works like Linux.

## Use it in the app

The app looks for its own copy: on Linux it is `browser/paseo-browser-host` beside the app's program, and on a Mac it is
`Contents/Frameworks/paseo-browser-host.app` in the app's bundle. To use one from another place, name it. This is for Linux:

```sh
PASEO_BROWSER_HOST="$PWD/browser/target/paseo-browser-host/paseo-browser-host" cargo run --manifest-path clients/Cargo.toml -p paseo-app
```

On a Mac, the end of the path is `paseo-browser-host.app/Contents/MacOS/paseo-browser-host`.

Without it, the app works as usual, and a web page says that the browser is missing. Cookies and other data of the pages are in the
folder `browser` of the app's own data.

## What it holds to

- **The sandbox is always on.** Nothing switches it off. Where the system does not allow one, the program says so to the app
  and ends. It refuses Chromium's own switches. On Linux, Chromium itself gives its helper for the network none. No page
  runs in that one, and a test sees to it that no other helper is without.
- **It contacts nobody by itself.** `host/src/quiet.rs` switches off what Chromium asks Google for, and leads the rest to an
  address where nobody listens. So there is no warning about dangerous pages. A test reads Chromium's own log of what it
  asks for. That log also shows an address of Google's name server: Chromium asks the system for a way there, to see
  whether there is IPv6, and sends nothing.
- **It reads no keys of the user.** Cookies are kept without a key from the system's store of passwords.
- **The person decides what a page may do.** As in Paseo, a page may fill the screen and write to the clipboard after a
  press. It may show a message and open tabs and windows at any time. All else is refused, and Chromium tells pages so at
  once: the camera, the microphone, the place, notifications, reading the clipboard, motion sensors, keeping the screen
  on, and what `host/src/refused.rs` lists besides. A few of these have no setting. For them the program keeps a page
  open that nobody sees. Files that a page reads or saves are chosen in the system's dialog, one by one. The app shows
  all of these windows, because the program has none.
- **Pages have no `showOpenFilePicker` and its like.** Chromium crashes when a page wants to change a file that it got
  this way, because it has no window here to ask in.
- **It opens no port.** The tools for developers are a page of Chromium's own. The program carries what they and the page say
  to each other.

On Linux, Chromium has a clipboard of its own. The app puts there what is on the system's clipboard right before
somebody pastes, so a page never knows more of it. On a Mac, Chromium uses the clipboard of the system.

It plays no H.264 and no AAC, because CEF's own builds leave them out.

## A new version of Chromium

Change the version and both sums at the top of `build.mjs`, and run the tests. CEF keeps its versions compatible within one
number of Chromium, so only a new number, such as 157, needs a new version of the `cef` crate.
