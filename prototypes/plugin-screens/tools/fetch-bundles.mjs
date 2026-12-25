// Gets the client bundles of plugins from a real Paseo 0.22.4 daemon, so nothing about a plugin is changed.
//
//   node tools/fetch-bundles.mjs <folder with @getpaseo/server and @getpaseo/client> <folder to write to> <plugin folder>...
//
// The daemon gets a temporary home and a free port. It is stopped at the end.

import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { createServer } from "node:net";
import os from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { pathToFileURL } from "node:url";

const [packages, output, ...folders] = process.argv.slice(2);
if (!folders.length) throw new Error("usage: fetch-bundles.mjs <packages> <output> <plugin>...");
const modules = path.resolve(packages, "node_modules");
const require = createRequire(path.join(modules, "nothing.js"));

const home = await mkdtemp(path.join(os.tmpdir(), "paseo-plugins-"));
const plugins = {};
for (const folder of folders) {
  const { id } = JSON.parse(await readFile(path.join(folder, "paseo-plugin.json"), "utf8"));
  plugins[id] = { source: "directory", path: path.resolve(folder), enabled: true };
}
await mkdir(path.join(home, ".paseo"));
await writeFile(path.join(home, ".paseo/config.json"), JSON.stringify({ version: 1, pluginsEnabled: true, plugins }));

const probe = createServer().listen(0, "127.0.0.1");
await once(probe, "listening");
const { port } = probe.address();
probe.close();

const daemon = spawn(process.execPath, ["dist/scripts/supervisor-entrypoint.js"], {
  cwd: path.join(modules, "@getpaseo/server"),
  detached: true,
  stdio: ["ignore", "pipe", "pipe"],
  env: {
    PATH: process.env.PATH, HOME: home, SHELL: "/bin/sh", LANG: "C.UTF-8", TZ: "UTC", NODE_ENV: "development",
    PASEO_NODE_ENV: "development", PASEO_HOME: path.join(home, ".paseo"), PASEO_LISTEN: `127.0.0.1:${port}`,
    PASEO_RELAY_ENABLED: "0", PASEO_DICTATION_ENABLED: "0", PASEO_VOICE_MODE_ENABLED: "0",
    PASEO_DICTATION_STT_PROVIDER: "openai", PASEO_VOICE_TURN_DETECTION_PROVIDER: "openai",
    PASEO_VOICE_STT_PROVIDER: "openai", PASEO_VOICE_TTS_PROVIDER: "openai",
  },
});
let log = "";
for (const stream of [daemon.stdout, daemon.stderr]) stream.on("data", (chunk) => (log += chunk));
let failed = true;
try {
  const { DaemonClient } = await import(pathToFileURL(path.join(modules, "@getpaseo/client/dist/daemon-client.js")));
  const client = new DaemonClient({
    url: `ws://127.0.0.1:${port}/ws`, clientId: "bundles", clientType: "cli",
    webSocketFactory: (url, options) => new (require("ws").WebSocket)(url, options),
  });
  const wanted = new Set(Object.keys(plugins));
  let found = [];
  for (const end = Date.now() + 60_000; Date.now() < end; await delay(500)) {
    try {
      await client.connect();
      found = (await client.getPluginCatalog()).filter(({ id }) => wanted.has(id));
      if (found.length === wanted.size) break;
    } catch {}
    if (daemon.exitCode !== null) break;
  }
  await mkdir(output, { recursive: true });
  for (const { id, clientBundle } of found) {
    await writeFile(path.join(output, `${id}.js`), clientBundle);
    console.log(`${id}: ${clientBundle.length} characters`);
    wanted.delete(id);
  }
  failed = wanted.size > 0;
  if (failed) console.error(`no bundle for ${[...wanted].join(", ")}\n${log.slice(-6000)}`);
  await client.close();
} finally {
  try { process.kill(-daemon.pid, "SIGTERM"); } catch {}
  await Promise.race([once(daemon, "exit"), delay(8000)]);
  try { process.kill(-daemon.pid, "SIGKILL"); } catch {}
  await rm(home, { recursive: true, force: true });
}
process.exit(failed ? 1 : 0);
