// Loads code of the original app that is in no package, from a clone of https://github.com/getpaseo/paseo
// at the tag v0.22.4.

import { createRequire, registerHooks } from "node:module";
import { existsSync } from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

/** Gives a function that loads a file below `packages/app/src` of the clone. */
export function appOf(clone) {
  const app = path.join(path.resolve(clone), "packages/app/src");
  const parityURL = new URL("../../parity/package.json", import.meta.url).href;
  const parity = createRequire(parityURL);
  const protocol = createRequire(parity.resolve("@getpaseo/protocol/daemon-endpoints"));
  const zod = pathToFileURL(protocol.resolve("zod")).href;
  const invariant = "data:text/javascript,export default (truth, text) => { if (!truth) throw new Error(text); }";
  // Names the empty tab of a new pane. The real one comes with the whole chat.
  const names = "data:text/javascript,let count = 0; export const generateMessageId = () => `new_${++count}`;";
  registerHooks({
    resolve(name, context, next) {
      if (name.startsWith("@getpaseo/protocol/")) return next(name, { ...context, parentURL: parityURL });
      if (name === "zod") return { url: zod, shortCircuit: true };
      if (name === "tiny-invariant") return { url: invariant, shortCircuit: true };
      if (name === "@/types/stream") return { url: names, shortCircuit: true };
      const from = name.startsWith("@/") ? path.join(app, name.slice(2)) : name.startsWith(".") && path.resolve(path.dirname(new URL(context.parentURL).pathname), name);
      const file = from && ["", ".ts", ".tsx", "/index.ts"].map((end) => from + end).find((file) => path.extname(file) && existsSync(file));
      return file ? { url: pathToFileURL(file).href, shortCircuit: true } : next(name, context);
    },
  });
  return (file) => import(pathToFileURL(path.join(app, file)).href);
}
