# Chromium in a GPUI window: a trial

This is not a part of the app. It tries what
[the decision to use Chromium for web pages on desktops](../../docs/adr) needs to know first.

| Folder   | What it is                                                                                       |
| -------- | ------------------------------------------------------------------------------------------------ |
| `link`   | The messages between a window and the program that runs the browser. Needs neither of the two     |
| `host`   | The program that runs Chromium through CEF, without a window of its own                          |
| `window` | A GPUI window that starts `host`, shows its page and passes on the pointer, the keys and the text |
| `try`    | A page, and a script that uses it in the window with a real pointer and real keys                |

`CEF_PATH` names the folder that CEF is kept in. It is downloaded there if it is missing (333 MB on Linux). `host` needs
the files of CEF's `Release` and `Resources` folders beside it.

The sandbox is always on. Ubuntu 24.04 allows it only for programs that a file in `/etc/apparmor.d` names.
The program loads only pages from this machine: it finds no other host names.

## What it showed on Linux

Measured on a virtual machine with Ubuntu 24.04, 8 cores and no graphics card, so Chromium and GPUI both drew with the
processor. `try/try.mjs` checks all of this and prints the numbers.

| | |
| --- | --- |
| A page on X11 and on Wayland, at scale 1 and 2 | Seen, and each pixel of the page is one of the screen |
| Clicks, keys, the wheel, a list, the shape of the pointer, a new size of the window | Work |
| Japanese with fcitx5 and Mozc | Works on X11. Not tried on Wayland |
| Picking an element with Paseo's script | The same result as in another Chromium, give or take one point |
| From a key to the picture in the window | 26 ms on X11 and 16 ms on Wayland. At scale 2: 29 and 39 ms, at most 56 |
| A page that moves, 1200 by 800 | 60 pictures a second |
| The same at scale 2 | Chromium gives 60. The window shows 27 to 33, because GPUI draws without a graphics card |
| Use of the processor for the copies at scale 2 | About 7% of a core in Chromium, and 1.1 ms for each picture in the window |
| Memory | About 285 MB for Chromium at scale 1 and 310 MB at scale 2, shared parts counted once |
| Killing the page or the browser | The window goes on, says so, and Reload brings the page back |
| Sandbox | On. `chrome://sandbox` says "You are adequately sandboxed" |
| CEF 156.0.35 in place of 156.0.31, without building again | Works |
| Size on disk, without debugging symbols | 368 MB, 50 MB of them languages |
| H.264 and AAC | Missing. VP8, VP9, AV1, MP3 and Opus are there |

## What to know for later

- Where the system does not allow the sandbox, Chromium ends at once with "No usable sandbox".
- `host` gets no `DISPLAY`. With one, the program that draws ran outside the sandbox and still had no WebGL.
- Without a graphics card there is no WebGL, unless `enable-unsafe-swiftshader` is set. A machine with a card was not
  tried.
- `ime_set_composition` and `ime_commit_text` do nothing without a range to replace. `u32::MAX` twice means none.
- On Wayland a window knows its scale only after it was shown, so the page may still be opening when it changes.
- fcitx5 on X11 shows the letters in a window of its own unless `UseOnTheSpot` is set. That window needs to know where the
  caret is, and Chromium tells it only while something is being written.
- `disable-background-networking` and `disable-component-update` are not enough: Chromium still asked for the time, for
  updates and for `google.com/async/folae`. The trial blocks all host names. These stopped them:
  `disable-features=NetworkTimeServiceQuerying,AimServerEligibilityEnabled,AimEnabled`, `disable-extensions`,
  `disable-default-apps`, and another address in `google-base-url` and in `component-updater=url-source=`.
- GPUI draws a window behind others about 20 times a second.
