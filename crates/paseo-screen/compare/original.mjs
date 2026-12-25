// The original terminal: Paseo's own setup of xterm.js and its own save, from the published server.
// Needs `npm ci` in `parity`.

import { existsSync, readFileSync } from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

const PARITY = path.resolve(import.meta.dirname, "../../../parity");
const SERVER = path.join(PARITY, "node_modules/@getpaseo/server");
if (!existsSync(SERVER)) throw new Error("Run npm ci in parity first.");
export const VERSION = JSON.parse(readFileSync(path.join(SERVER, "package.json"), "utf8")).version;

const load = (name) => import(pathToFileURL(path.join(SERVER, "dist/server/terminal", name)).href);
const { createHeadlessTerminal } = await load("headless-terminal.js");
const { createTerminalSerializer } = await load("terminal-serializer.js");

export const createTerminal = ({ columns, rows, history }) =>
  createHeadlessTerminal({ cols: columns, rows, scrollback: history });

/** Runs one case and tells what `examples/outcomes.rs` tells about the port, without the replies. */
export async function run({ steps, ...sizes }) {
  const terminal = createTerminal(sizes);
  const save = createTerminalSerializer(terminal);
  for (const step of steps) {
    if (typeof step === "string") await new Promise((done) => terminal.write(step, done));
    else terminal.resize(...step);
  }
  const buffer = terminal.buffer.active;
  const lines = Array.from({ length: buffer.length }, (_, index) => {
    const line = buffer.getLine(index);
    return [line.isWrapped, line.translateToString(true)];
  });
  const outcome = { output: save().toString("utf8"), lines };
  terminal.dispose();
  return outcome;
}
