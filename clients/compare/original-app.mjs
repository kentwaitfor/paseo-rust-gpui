// Parts of the original app. Nobody publishes it as a package, so they are built from its source.

import { mkdtempSync, rmSync } from "node:fs";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";

const require = createRequire(new URL("../../parity/package.json", import.meta.url));

/** As much of zustand, which holds the state of the app, as the original uses here. */
const STORE = `
  const make = (init) => {
    let state;
    const listeners = new Set();
    const api = {
      getState: () => state,
      setState(change, replaces) {
        const next = typeof change === "function" ? change(state) : change;
        if (Object.is(next, state)) return;
        const before = state;
        state = replaces || typeof next !== "object" ? next : { ...state, ...next };
        for (const listener of [...listeners]) listener(state, before);
      },
      subscribe(listener) {
        listeners.add(listener);
        return () => listeners.delete(listener);
      },
    };
    state = init(api.setState, api.getState, api);
    return Object.assign(() => state, api);
  };
  export const create = (init) => (init ? make(init) : make);
  export const createStore = create;
  export const useStore = (store, select) => select(store.getState());
  export const useStoreWithEqualityFn = useStore;
  export const persist = (init) => init;
  export const subscribeWithSelector = persist;
  export const createJSONStorage = () => undefined;
  export const useShallow = (select) => select;
  export const shallow = Object.is;
`;

/** In place of what is left out. It takes any use. */
const NOTHING = {
  contents: `const nothing = new Proxy(function () {}, {
    get: (_, name) => (name === "__esModule" ? false : name === Symbol.toPrimitive ? () => "" : nothing),
    apply: () => nothing, construct: () => nothing, getPrototypeOf: () => nothing,
  }); module.exports = nothing;`,
  loader: "js",
};

/**
 * Builds these parts of the app from its source. What has to do with a screen or a disk is left out, unless `standIns`
 * has code for it, by the name of the package, or by the name in `@/` for a file of the app. `screens` names the files
 * that draw something and are wanted anyway.
 */
export async function buildApp(source, exports, standIns = {}, screens = []) {
  const app = path.resolve(source, "packages/app/src");
  const plugin = {
    name: "paseo",
    setup(build) {
      // Parts in Swift and Kotlin.
      build.onResolve({ filter: /^\.\.\/.*\/modules\// }, ({ path: name }) => ({ path: name, namespace: "nothing" }));
      build.onResolve({ filter: /^[^./]/ }, ({ path: name, kind }) => {
        if (kind === "entry-point") return;
        if (Object.hasOwn(standIns, name)) return { path: name, namespace: "stand-in" };
        if (name.startsWith("@/")) return build.resolve(`./${name.slice(2)}`, { resolveDir: app, kind });
        if (name.startsWith("zustand")) return { path: name, namespace: "store" };
        if (!/^(@getpaseo\/|fast-deep-equal(\/es6)?$|zod$)/.test(name)) return { path: name, namespace: "nothing" };
        return { path: pathToFileURL(require.resolve(name)).href, external: true };
      });
      build.onLoad({ filter: /.*/, namespace: "store" }, () => ({ contents: STORE }));
      build.onLoad({ filter: /.*/, namespace: "stand-in" }, ({ path: name }) => ({ contents: standIns[name], resolveDir: app }));
      build.onLoad({ filter: /.*/, namespace: "nothing" }, () => NOTHING);
      build.onLoad({ filter: /\.tsx$/ }, ({ path: file }) => (screens.includes(path.basename(file)) ? undefined : NOTHING));
    },
  };
  const folder = mkdtempSync(path.join(os.tmpdir(), "paseo-app-"));
  const outfile = path.join(folder, "app.mjs");
  await require("esbuild").build({
    stdin: {
      contents: exports,
      resolveDir: app,
    },
    bundle: true, format: "esm", platform: "node", outfile, plugins: [plugin], logLevel: "error",
    jsx: "automatic", define: { __DEV__: "false" }, resolveExtensions: [".ts", ".tsx", ".js", ".json", ".web.ts", ".web.tsx"],
  });
  try {
    return await import(pathToFileURL(outfile));
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}
