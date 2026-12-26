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
