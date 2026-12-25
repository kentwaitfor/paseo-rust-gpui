// Runs the original daemon for a test, with a home of its own. It says where it listens, restarts
// on the line "restart", and ends when nobody listens to it any more.
//
//   node daemon.ts [password]
//
// PASEO_CORS_ORIGINS names a page that may connect from a browser.
//
// Its providers "echo" and "patient" are stand-ins that say what they are told, "importing" is one with a
// made-up session, and Paseo's own test providers stay. The real ones are off, or a question for the providers would start their programs, and
// nobody's account may be used.
//
// On a Mac, it runs in the sandbox of the daemon tests, and not at all without it.

import { spawnSync } from "node:child_process";
import { mkdir, mkdtemp, readFile, realpath, rm, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import { Daemon, originalDaemon } from "../../parity/src/daemon.ts";
import { isInSandbox } from "../../parity/src/sandbox.ts";

if (process.platform === "darwin" && !isInSandbox()) {
  if (process.env.PASEO_COMPARE_SANDBOX) throw new Error("The sandbox does not work, so the original does not start");
  const sandbox = path.join(import.meta.dirname, "../../parity/daemon-tests/sandbox.mjs");
  const args = [sandbox, process.execPath, import.meta.filename, ...process.argv.slice(2)];
  const env = { ...process.env, PASEO_COMPARE_SANDBOX: "1" };
  process.exit(spawnSync(process.execPath, args, { stdio: "inherit", env }).status ?? 1);
}

const home = await mkdtemp(path.join(await realpath(os.tmpdir()), "paseo-client-test-"));
const standIn = path.join(import.meta.dirname, "../../parity/daemon-tests/stand-ins/acp-echo-fixture.cjs");
const echo = { extends: "acp", label: "Echo", command: [process.execPath, standIn, path.join(home, "echo-pids")] };
const agent = path.join(import.meta.dirname, "patient-agent.cjs");
const patient = { extends: "acp", label: "Patient", command: [process.execPath, agent] };
const importing = {
  extends: "acp",
  label: "Importing",
  command: [process.execPath, path.join(import.meta.dirname, "importing-agent.cjs"), path.join(home, "sessions.json")],
};
const session = { sessionId: "one", cwd: home, title: "Sort", updatedAt: "2026-01-01T00:00:00.000Z", prompts: ["Sort it", "Again"] };
await writeFile(path.join(home, "sessions.json"), JSON.stringify([session]));
const real = ["claude", "codex", "copilot", "opencode", "pi", "omp", "antigravity", "mistral-vibe", "muse"];
const off = Object.fromEntries(real.map((id) => [id, { enabled: false }]));
const providers = { ...off, echo, patient, importing };
await mkdir(path.join(home, ".paseo"));
await writeFile(path.join(home, ".paseo/config.json"), JSON.stringify({ version: 1, agents: { providers } }));
const password = process.argv[2];
const origins = process.env.PASEO_CORS_ORIGINS;
const daemon = await Daemon.start(originalDaemon(), {
  userHome: home,
  logFile: path.join(home, "daemon.log"),
  // Many start at once, which takes long on a busy machine.
  startLimitMs: 90_000,
  env: { ...(password && { PASEO_PASSWORD: password }), ...(origins && { PASEO_CORS_ORIGINS: origins }) },
}).catch(async (error) => {
  const log = await readFile(path.join(home, "daemon.log"), "utf8").catch(() => "");
  console.error(log.slice(-4_000));
  await rm(home, { recursive: true, force: true });
  throw error;
});
try {
  console.log(daemon.url);
  for await (const line of createInterface({ input: process.stdin })) {
    if (line === "restart") await daemon.restart();
    if (line === "stop") await daemon.stop();
    console.log(daemon.url);
  }
} finally {
  await daemon.stop();
  await rm(home, { recursive: true, force: true });
}
