# Plugin screens

**This is an experiment. It is not part of the port, and not part of its plan.** The speed figures below come from a Linux
machine without a graphics card, so they say little about a Mac.

A prototype. It runs the client bundle of a Paseo plugin, unchanged, in a small JavaScript engine, and draws its screens
with GPUI. Nothing in the port depends on it.

- `js` stands in for the original app: React, a renderer that only writes down what changes (`renderer.js`), the module
  that a plugin gets as `react-native`, and Paseo's own components (`paseo.js`).
- `src/engine.rs` runs one plugin on a thread of its own, with a memory limit and a time limit.
- `src/tree.rs` and `src/style.rs` keep what the plugin wants to show, `src/plugin.rs` keeps what outlives a frame, and
  `src/view.rs` and `src/words.rs` draw it.
- `src/desk.rs` and `src/chat.rs` are a small stand-in for the app around a plugin.

Anything that is missing says its name in the log, and leaves a mark on the screen where it would be drawn.

## Measure

```sh
node tools/measure.mjs
```

It gets everything, builds it and measures it. It needs Node 24, git, Rust with a C compiler (on a Mac, Xcode's command
line tools), and a screen for a few windows.
They open for about two minutes. It does not take over the mouse or the keyboard, but it replaces what is on the clipboard.

The four plugins are fetched at fixed versions and are not in this repository: `composer-controls`, `modal-ui` and
`timeline-items` from Paseo 0.22.4, and [`skills` 0.4.0](https://github.com/gpambrozio/paseo-plugins/tree/skills/v0.4.0).

What it said on Linux without a graphics card, in the middle of all tries:

| | The app itself | With a plugin |
| --- | --- | --- |
| A click, until the new frame is drawn | 9.6 ms | 10.8 ms |
| Layout and drawing of a frame while a chat grows | 0.35 ms | 0.31 ms (95 % below 1.75 ms, against 0.53 ms) |
| Size of the program | 30.7 MB | 33.9 MB |
| Memory for each plugin | | 6 to 9 MB |
| Start of a plugin | | 36 to 40 ms |

## Compare with the original

Do what `tools/measure.mjs` does first. Then, on Linux with Xvfb and ImageMagick:

```sh
node tools/original.ts plugins/skills/skills pictures/original steps/skills.mjs
export FONT="DejaVu Sans"
xvfb-run -s "-screen 0 1200x900x24" cargo run --release --bin play -- bundles/skills.js composer pictures/port \
  steps/skills-answers.json wait:500 shot:pill click:Skills away shot:popover
node tools/compare.mjs pictures/original pictures/port 320,74,780,592
```

## What is different from the original

- Text can't be selected, also where a plugin allows it. GPUI has no element for it.
- A dialog fades in, but goes away at once.
- A list has no bar that shows how far it is scrolled.
- What is inside a box with round corners is cut off at straight edges.
- A box whose four borders have different colors gets a box for each side. They overlap in the corners instead of meeting
  at a slant, and do not follow round corners. It costs up to four elements for each such box.
- A text with several sizes gets an element for each word. Each may be up to a pixel wider, and such a text can't end in
  three dots.
- `letterSpacing` and `transform` do nothing, and say so in the log.
- There is no `Intl`.

## Not built yet

Of Paseo's components for plugins:

| Component | Size |
| --- | --- |
| `Loading`, `ProjectIcon`, `ProviderIcon`, `ExternalLink`, `Shortcut`, `SidebarSeparator` | small |
| `ComposerPill` as a component, `WorkspaceRowBadge`, `SidebarFooterIcon`, `StreamedText` | small |
| `SettingsSection`, `SettingsCard`, `SettingsRow`, `SettingsGroup`, `SettingsSwitch`, `SettingsSelect`, `SettingsInput`, `SettingsAction` | medium |
| `Combobox`, and the menus of buttons with their pages | medium |
| `Markdown`, drawn by the port's own code for Markdown | medium |
| `AgentChat`, drawn by the port's own chat | large |
| `HtmlFrame`, `DocumentFrame` | large. They need a web page inside the window, which GPUI does not have |

Of React Native: `Image`, `Switch`, `SectionList`, `Animated`, `Linking`, `Dimensions`, `useWindowDimensions`,
`Appearance`, `Keyboard`, `PanResponder`, and measuring with a `ref`. A plugin that uses one of them gets
a mark with its name on the screen.

Of the plugin API: subscriptions to the plugin's server, files, terminals, settings, header buttons and most of
`client.paseo`.
