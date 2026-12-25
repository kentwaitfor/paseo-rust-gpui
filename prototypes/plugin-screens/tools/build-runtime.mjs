// Puts everything that plugins share into one script for the engine.
//
//   node tools/build-runtime.mjs [folder with esbuild]
//
// Paseo's server brings esbuild, so an install of `parity` has it.

import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = fileURLToPath(new URL("..", import.meta.url));
const from = path.resolve(process.argv[2] ?? path.join(here, "../../parity"));
const { build } = createRequire(path.join(from, "nothing.js"))("esbuild");
const { metafile } = await build({
  absWorkingDir: here,
  entryPoints: ["js/index.js"],
  outfile: "js/dist/runtime.js",
  bundle: true,
  format: "iife",
  platform: "neutral",
  mainFields: ["module", "main"],
  conditions: ["default"],
  target: "es2022",
  minify: true,
  keepNames: true,
  define: { "process.env.NODE_ENV": '"production"' },
  legalComments: "none",
  metafile: true,
});
const [output] = Object.values(metafile.outputs);
const sizes = {};
for (const [file, { bytesInOutput }] of Object.entries(output.inputs)) {
  const name = /node_modules\/((?:@[^/]+\/)?[^/]+)/.exec(file)?.[1] ?? "own";
  sizes[name] = (sizes[name] ?? 0) + bytesInOutput;
}
console.log(`${output.bytes} bytes`);
for (const [name, size] of Object.entries(sizes).sort((a, b) => b[1] - a[1])) console.log(`${String(size).padStart(8)} ${name}`);
