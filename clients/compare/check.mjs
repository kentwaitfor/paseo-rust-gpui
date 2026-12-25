// Compares the Rust client with the original: new random stories against the original client, what
// keys and the mouse send in a terminal, and real connections to the original daemon. The recorded stories are part of the client's own tests.
//
//   node check.mjs [--seed 1]

import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { parseArgs } from "node:util";

const { values } = parseArgs({ options: { seed: { type: "string", default: "2" } } });
const clients = path.resolve(import.meta.dirname, "..");
const folder = mkdtempSync(path.join(os.tmpdir(), "paseo-client-stories-"));
const stories = path.join(folder, "stories.jsonl");
const terminal = path.join(folder, "terminal.jsonl");

const run = (command, ...args) => {
  const env = { ...process.env, PASEO_STORIES: stories, PASEO_TERMINAL: terminal };
  const { status, error } = spawnSync(command, args, { cwd: clients, stdio: "inherit", env });
  if (status !== 0) throw error ?? new Error(`${command} ended with ${status}`);
};
try {
  for (const about of [[], ["--lists"], ["--files"]]) {
    run("node", "compare/record.mjs", stories, "--stories", "2000", "--seed", values.seed, ...about);
    run("cargo", "test", "--locked", "-p", "paseo-client", "--test", "connection", "new_stories", "--", "--ignored");
  }
  run("node", "compare/record-terminal.mjs", terminal, "--seed", values.seed);
  run("cargo", "test", "--locked", "-p", "paseo-terminal", "--test", "original", "--", "--ignored");
  run("cargo", "test", "--locked", "-p", "paseo-network", "--test", "original", "--", "--ignored");
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
} finally {
  rmSync(folder, { recursive: true, force: true });
}
