# Show plugin screens in the GPUI apps

Status: accepted

## The question

A Paseo plugin is written in TypeScript and can have two parts. One runs in the daemon, in Node. The other draws on the
screen, with React and the components of React Native. Decision 6 in [the plan](../port-plan.md) keeps the first part and
leaves the second one out of every GPUI app.

The maintainer wants the port to work with what plugins can do in the original. Most plugins have a screen part: 25 of
Paseo's 33 examples, and 189 of 199 plugins picked at random from
[Paseo's public registry](https://github.com/getpaseo/plugins). So the question is how code written for React Native can
show something in an app that draws with GPUI.

## The decision

The apps run the unchanged screen part of a plugin in a JavaScript engine, and GPUI draws what it describes. A small React
renderer of our own stands behind the module name `react-native`. It draws nothing and only tells Rust what changed. This
replaces decision 6 for screens. The daemon part stays as planned: built-in plugins in Phase 3, others in Phase 7.

- **Where and when.** Screens of third-party plugins come in Phase 7, on macOS and Linux first and then on the web. Phase 4
  leaves room for them in the sidebar, chat, composer, settings and workspace.
- **Which plugins.** The port supports those that keep to
  [Paseo's rules for all platforms](https://github.com/getpaseo/paseo/blob/v0.22.4/public-docs/reference/plugins.md#cross-platform-rules),
  so that they also work on phones. One that reaches into the browser's page loses that feature, and what is missing is
  named in the log and marked on the screen.
- **The engine has a port with two adapters.** QuickJS-ng, through `rquickjs`, runs plugins in the native apps. The web app
  uses the browser's own engine, in a worker.
- **The renderer is ours, and borrows from Paseo's fork of `react-native-gpui`.** Useful parts of the fork are adapted to the
  published GPUI 0.3.0 under its MIT license, and are named in `THIRD_PARTY_NOTICES.md`.
- **Each plugin has an engine and a thread of its own**, with a limit on memory and on the time it may block. A stuck plugin
  is stopped, and the app goes on.
- **Paseo's own components are the port's own.** When a plugin asks for a settings row or a dialog, it gets the GPUI one.
- **Plugins stay trusted code.** The limits guard against faults. They are not a sandbox, because the daemon part of a plugin
  can do all that its user can do.

Not decided here: plugin screens on the iPhone, which the maintainer decides before Phase 5, and web pages inside plugins
(`HtmlFrame` and `DocumentFrame`), which need a web view and come last.

## Other options

- **Paseo's fork of [react-native-gpui](https://github.com/getpaseo/react-native-gpui)**, MIT. It runs all of React Native
  on GPUI, so it covers far more than our renderer will, and others maintain it. But it supports neither iOS nor the web, uses
  a GPUI fork instead of the published 0.3.0, and is about 90,000 lines of Rust and 34,000 of C++.
- **A web view for each plugin screen.** It would suit plugins that use the browser's page best, and `HtmlFrame` needs one
  anyway. But a web view lies on top of everything that GPUI draws, and a sidebar row, a badge or a chat row would each need
  its own.
- **Other engines.** Hermes runs plugins in Paseo's phone apps and is the first one to try if QuickJS-ng is too slow.
  JavaScriptCore is part of Apple's systems, but its way to stop a stuck script is not public, and Linux would need another
  engine. V8 is the fastest and by far the largest. Only QuickJS-ng was tried.
- **No plugin screens**, as decision 6 said. It costs nothing, but nearly all public plugins would lose a part.

## What this costs and brings

- Authors keep writing TypeScript for Paseo's API, and one plugin serves the original and the port.
- **Not every plugin will work.** By reading the code of the 189, and not by running it: 117 use only React Native and Paseo's
  components, 55 also touch the browser's page, and 17 show a web page.
- **Paseo's components for plugins have to be built and kept up**, about 30 of them. The agent chat and the two that show web
  pages are the largest. Each change of Paseo's plugin API is work for us.
- **GPUI 0.3.0 sets limits.** It has no letter spacing, no transforms for boxes, no selectable text, and one border color for
  each box.
- QuickJS-ng has no `Intl`, for dates and numbers in other languages. FormatJS adds 0.3 s and 20 MB to each plugin for English
  alone, so Rust should do that work. This has not been tried.
- A plugin that is always busy but pauses often is not stopped. It takes up one processor core.
- New libraries, all under MIT or Apache-2.0: `rquickjs`, `react`, `react-reconciler`, `@tanstack/react-query`, `zod`, parts of
  `react-native-web`, and Paseo's plugin and client packages.

## How to check it

- The check `plugin-host` runs Paseo's example plugins and a sample from the registry, unchanged, on the original and the port,
  and compares their screens and what they do.
- The limits of the trial below stay limits, and are measured before each release that has plugin screens.
- `rquickjs` is named only in the crate that holds its adapter.

### What the trial showed

[The prototype](https://github.com/kentwaitfor/paseo-rust-gpui/tree/claude/project-thread-7hyg1s/prototypes/plugin-screens)
ran three of Paseo's examples and `skills` 0.4.0 from the registry, all unchanged. These are the results of three runs on a Mac
with an M4 Max and 60 Hz screens, while other builds were running:

| | Limit | Result |
| --- | --- | --- |
| Click until the new frame is drawn | 50 ms | 9 to 11 ms in the middle, 95% within 17 ms |
| Fast typing and pasting | Nothing lost | Nothing lost |
| Chat while text streams in | As smooth as without the plugin | Both at 60 frames a second |
| Endless loop | Stopped within 2 s | Stopped after 1.0 s, and the window kept working |
| Size of the program | Less than 10 MB more | 3.0 MB more |
| Memory for each plugin | None set | 4.7 to 6.1 MB |

On Linux, the text of the plugins was within 1 pixel of Paseo 0.22.4.

Not tried: the web, iOS, 120 Hz screens, slower Macs, long sessions, and the look on macOS.
