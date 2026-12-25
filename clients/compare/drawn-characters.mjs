// Writes down how xterm.js draws the characters that it doesn't take from a font, such as lines
// and blocks, for paseo-terminal/src/drawn.rs. The npm package @xterm/addon-webgl holds the source.
//
//   node drawn-characters.mjs <folder of @xterm/addon-webgl 0.20.0-beta.329> > ../paseo-terminal/src/drawn-characters.txt
//
// One line is one character: its code, then its parts. A part starts with a letter for its kind and
// may end with the area to which it is clipped. A number written as a:b:c is a + b * x + c * y,
// where x and y are the distance between the two lines of a double line.

import { createRequire } from "node:module";
import path from "node:path";

const require = createRequire(new URL("../../parity/package.json", import.meta.url));
const { buildSync } = require("esbuild");
const source = path.join(path.resolve(process.argv[2]), "src/customGlyphs/CustomGlyphDefinitions.ts");
const { outputFiles } = buildSync({ entryPoints: [source], bundle: true, format: "esm", write: false });
const code = `data:text/javascript;base64,${Buffer.from(outputFiles[0].contents).toString("base64")}`;
const { customGlyphDefinitions } = await import(code);

const round = (value) => String(+value.toFixed(5));
const NUMBER = /-?(?:\d+\.?\d*|\.\d+)(?:e-?\d+)?/g;

/** The path with its numbers rounded, and with what they gain from x and y. */
function pathOf(data) {
  if (typeof data === "string") return data.trim().replace(NUMBER, (value) => round(+value));
  const [base, x, y] = [data(0, 0), data(1, 0), data(0, 1)].map((text) => text.trim());
  const [xs, ys] = [x.match(NUMBER), y.match(NUMBER)];
  let at = 0;
  return base.replace(NUMBER, (value) => {
    const [byX, byY] = [+xs[at] - +value, +ys[at] - +value];
    at += 1;
    return byX || byY ? `${round(+value)}:${round(byX)}:${round(byY)}` : round(+value);
  });
}

function write(part) {
  const { type, data, strokeWidth, clipPath } = part;
  const shape = (d) => [pathOf(d.d), d.type === 1 ? "line" : "area"];
  const fields = [
    () => ["B", data.map(({ x, y, w, h }) => [x, y, w, h].join()).join(" ")],
    () => ["S", data.map((row) => row.join("")).join(" ")],
    () => ["F", pathOf(data), strokeWidth ?? "area"],
    () => ["P", pathOf(data), strokeWidth ?? "area"],
    () => ["N", ...shape(data)],
    () => ["V", ...shape(data), data.leftPadding ?? 0, data.rightPadding ?? 0],
    () => ["D", data],
  ][type]();
  return fields.join("|") + (clipPath ? `|clip ${clipPath}` : "");
}

const lines = Object.entries(customGlyphDefinitions)
  .filter(([, parts]) => parts)
  .map(([text, parts]) => [text.codePointAt(0), [parts].flat()])
  .sort(([one], [other]) => one - other)
  .map(([code, parts]) => [code.toString(16), ...parts.map(write)].join("\t"));
process.stdout.write(`${lines.join("\n")}\n`);
