# Plugin screens

**This is an experiment. It is not part of the port, and not part of its plan.**

A prototype. It runs the client bundle of a Paseo plugin, unchanged, in a small JavaScript engine, and draws its screen
with GPUI. It is not part of the port, and nothing in the port depends on it.

- `js` stands in for the original app: React, a renderer that only writes down what changes, and the module that a plugin
  gets under the name `react-native`.
- `src/engine.rs` runs one plugin on a thread of its own, with a memory limit and a time limit.
- `src/tree.rs` and `src/style.rs` keep what the plugin wants to show, and `src/view.rs` draws it.

Anything that is missing says its name in the log, and leaves a mark on the screen where it would be drawn.

```sh
npm install --omit=optional --legacy-peer-deps
node tools/build-runtime.mjs <folder with esbuild in node_modules>
node tools/fetch-bundles.mjs <folder with @getpaseo/server and @getpaseo/client in node_modules> bundles <plugin folder>
cargo run --release -- bundles/composer-controls-example.js addWorkspacePanel:composer-tools
```
