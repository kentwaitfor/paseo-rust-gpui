#!/usr/bin/env node
// Starts the daemon of a package as on a machine without Node, and asks Claude's helper in it for the SDK. It needs no
// screen and no account: the home folder is made up, and every provider is turned off.
//
//   node scripts/try-package.mjs <the .app, or the folder with paseo-daemon>

import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { pathToFileURL } from "node:url";

import { PROVIDERS_OFF, refuseRealOnes } from "../parity/src/programs.ts";

const START_LIMIT = 60_000;

const given = process.argv[2];
if (!given) {
  console.error("Usage: node scripts/try-package.mjs <the .app, or the folder with paseo-daemon>");
  process.exit(1);
}
const contents = path.join(path.resolve(given), "Contents");
const [programs, resources] = existsSync(contents)
  ? [path.join(contents, "MacOS"), path.join(contents, "Resources")]
  : [path.resolve(given), path.resolve(given)];

const freePort = () =>
  new Promise((resolve) => {
    const server = net.createServer().listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      server.close(() => resolve(port));
    });
  });

async function ready(address, daemon) {
  for (const end = Date.now() + START_LIMIT; Date.now() < end; await sleep(200)) {
    if (daemon.exitCode !== null) break;
    const answer = await fetch(`http://${address}/api/health`).catch(() => undefined);
    if (answer?.ok) return;
  }
  throw new Error("The daemon did not become ready.");
}

// The path of a socket has to be short, and that of the temporary folder of macOS is not.
const folder = mkdtempSync(path.join(realpathSync("/tmp"), "paseo-package-"));
const home = path.join(folder, "home");
const data = path.join(home, ".paseo-rs");
mkdirSync(data, { recursive: true });
writeFileSync(path.join(data, "config.json"), JSON.stringify({ version: 1, agents: { providers: PROVIDERS_OFF } }));
const address = `127.0.0.1:${await freePort()}`;
const env = {
  HOME: home,
  PASEO_HOME: data,
  PASEO_LISTEN: address,
  PASEO_RELAY_ENABLED: "0",
  PATH: "/usr/bin:/bin:/usr/sbin:/sbin",
  SHELL: "/bin/sh",
  TMPDIR: os.tmpdir(),
};
let said = "";
try {
  refuseRealOnes(env);
  const daemon = spawn(path.join(programs, "paseo-daemon"), { env, stdio: ["ignore", "pipe", "pipe"] });
  for (const stream of [daemon.stdout, daemon.stderr]) stream.on("data", (text) => (said += text));
  const ended = new Promise((resolve, reject) => daemon.once("exit", resolve).once("error", reject));
  try {
    await Promise.race([ready(address, daemon), ended]);
    if (daemon.exitCode !== null) throw new Error(`The daemon ended with ${daemon.exitCode}.`);
    const sdk = pathToFileURL(path.join(resources, "claude-helper/node_modules/@anthropic-ai/claude-agent-sdk/sdk.mjs"));
    const code = `const { query } = await import(${JSON.stringify(sdk.href)}); process.stdout.write(typeof query);`;
    const own = path.join(programs, "node");
    const found = execFileSync(own, ["--input-type=module", "-e", code], { env, encoding: "utf8" });
    if (found !== "function") throw new Error("The package's Node does not find Anthropic's SDK.");
  } finally {
    daemon.kill("SIGTERM");
    await ended.catch(() => {});
  }
  if (daemon.exitCode !== 0) throw new Error(`The daemon did not end well: ${daemon.exitCode ?? daemon.signalCode}.`);
  console.log("The daemon of the package started and ended, and its Node finds Anthropic's SDK.");
} catch (error) {
  console.error(`${error.message}\n${said.slice(-2000)}`);
  process.exitCode = 1;
} finally {
  rmSync(folder, { recursive: true, force: true });
}
