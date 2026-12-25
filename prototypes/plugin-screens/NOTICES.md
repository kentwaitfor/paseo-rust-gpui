# Notices

`tools/build-runtime.mjs` puts these libraries into `js/dist/runtime.js`. That file is not in the repository.

| Library | License |
| --- | --- |
| react 19.2.3 | MIT |
| react-reconciler 0.33.0 | MIT |
| scheduler 0.27.0 | MIT |
| @tanstack/react-query 5.90.21 | MIT |
| @tanstack/query-core 5.90.20 | MIT |
| zod 4.6.7 | MIT |
| @getpaseo/plugin 0.22.4 | Apache-2.0 |
| i18next 26.3.0 | MIT |
| use-sync-external-store 1.6.0 | MIT |

`tools/icons.mjs` puts the icons of Lucide 1.50.0 (ISC, partly MIT from Feather) into `js/dist/icons.json`. That file is not in
the repository either.

The program also contains rquickjs 0.15.0 (MIT) and the QuickJS-ng engine that it brings (MIT). No code was adapted from
react-native-gpui.

## Written after other projects

Paseo 0.22.4, <https://github.com/getpaseo/paseo>, Copyright (c) 2025-present Mohamed Boudra, Apache-2.0. The full text is in
[LICENSE](../../LICENSE). All of these were written anew, with sizes, colors and texts of the original:

| Files | After |
| --- | --- |
| `js/paseo.js`, `src/desk.rs`, `src/view.rs` | the components that Paseo's app gives to plugins, its composer, toasts and tooltips |
| `js/plugin.js` | the part of Paseo's app that runs the bundle of a plugin |
| `src/chat.rs` | the card of the example plugin `timeline-items`, and Paseo's chat around it |

react-native-web, <https://github.com/necolas/react-native-web>, Copyright (c) Nicolas Gallagher, MIT. The ring of `spinner` in
`src/view.rs` has the shape and the numbers of its `ActivityIndicator`.

> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation
> files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy,
> modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the
> Software is furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
> Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
> WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
> COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE,
> ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
