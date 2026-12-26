# Trial: a page of Chromium in a GPUI window on macOS

`host` is the program with CEF. It draws a page off screen, copies each picture on the graphics chip into one of its own
(`IOSurface`), and sends that to the window through a Mach port (`surfaces`). `app` shows it with GPUI's `NativeView`, lays
one of the clients' menus over it, plays its own input and checks what the page heard. `host` also has `probe`, which does
the same without a window.

It is a trial. Nothing of it goes into the app.

## Running it

1. Unpack CEF 156.0.35 for macOS arm64, minimal, into `cef`. The library expects 156.0.31 and refuses a newer one, so
   `cef/archive.json` has to name that version.
2. Set `CEF_PATH` to that folder and `CARGO_TARGET_DIR` to `target` in this one. Build `host` and `app` with `--release`.
   This needs CMake and Ninja.
3. Run `python3 bundle.py`. If this folder is on an external disk, copy `BrowserHost.app` to the internal one: from an
   external disk, the graphics process hung while opening a file, and no picture came. The reason is not known.
4. `browser-window-trial <host program> <file address of the page> <folder for data> <folder for pictures>`

## What it showed

Measured on an M-series Mac with macOS 27, on a screen with scale 1. The page was drawn at scale 2.

| | |
| --- | --- |
| A page with one of our menus over it | Works |
| Clicks, keys and Delete | Reach the right place |
| The wheel and the shape of the pointer | Work. The view was handed the moves directly, because moves made by hand reach no tracking area |
| Text of an input method | Works when its calls are played. A real input method was not tried |
| From a key to the picture in the window | 5 to 15 ms, without the time of the screen |
| A page that moves, 1000 by 700 at scale 2 | 63 pictures a second |
| The copy of a picture of 2400 by 1600 pixels | 0.8 ms, on the graphics chip |
| Use of the processor for that | About 10% of one core for all of Chromium, 1% for the window |
| Memory | About 635 MB for all of Chromium, added up, so shared parts count more than once |
| Killing the browser | The window goes on and keeps the last picture |
| Sandbox | On for all helper programs, as the system reports. The host itself has none, as in Chrome |
| Size on disk | 328 MB |
| H.264 and AAC | Missing. VP9, AV1 and MP3 are there |

## What to know for later

- Chromium keeps the key for its cookies in the keychain. The trial always starts it with `use-mock-keychain`.
- It tried to reach update servers although background networking and component updates were off. The trial blocks all host
  names.
- CEF lends its picture only during the callback, so one copy is always needed.
- The page must be made after `on_context_initialized`.
- A key release without its character counts as another press.

Not tried: a screen with scale 2, a real input method, a real mouse, dragging, picking elements, and offering to load the page again after a crash.
