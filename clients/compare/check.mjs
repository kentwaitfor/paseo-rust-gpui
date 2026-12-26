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

const run = (command, cwd, ...args) => {
  const env = { ...process.env, PASEO_STORIES: stories, PASEO_TERMINAL: terminal };
  const { status, error } = spawnSync(command, args, { cwd, stdio: "inherit", env });
  if (status !== 0) throw error ?? new Error(`${command} ended with ${status}`);
};
/** Builds the tests as `cargo test --workspace` does, so that nothing is compiled twice. Gives a way to run each. */
const build = () => {
  const args = ["test", "--locked", "--workspace", "--test", "connection", "--test", "original", "--no-run"];
  const { status, stdout, error } = spawnSync("cargo", [...args, "--message-format", "json-render-diagnostics"], {
    cwd: clients,
    encoding: "utf8",
    maxBuffer: 2 ** 28,
    stdio: ["ignore", "pipe", "inherit"],
  });
  if (status !== 0) throw error ?? new Error(`cargo ended with ${status}`);
  const built = stdout.split("\n").filter(Boolean).map((line) => JSON.parse(line)).filter((line) => line.executable);
  return (crate, name, ...options) => {
    const folder = path.join(clients, crate);
    const found = built.find((line) => path.dirname(line.manifest_path) === folder && line.target.name === name);
    if (!found) throw new Error(`${crate} has no test named ${name}`);
    run(found.executable, folder, ...options, "--ignored");
  };
};
try {
  const test = build();
  for (const about of [[], ["--lists"], ["--files"]]) {
    run("node", clients, "compare/record.mjs", stories, "--stories", "2000", "--seed", values.seed, ...about);
    test("paseo-client", "connection", "new_stories");
  }
  run("node", clients, "compare/record-terminal.mjs", terminal, "--seed", values.seed);
  test("paseo-terminal", "original");
  test("paseo-network", "original");
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
} finally {
  rmSync(folder, { recursive: true, force: true });
}
