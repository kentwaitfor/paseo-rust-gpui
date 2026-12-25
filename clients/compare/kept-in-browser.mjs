// Checks in real browsers what the client keeps there: the rules for several tabs, and that a chat
// shows before the daemon answers. Needs `npm ci` in parity, Playwright's browsers, and
// wasm-bindgen-cli in the version of Cargo.lock. No window opens.
//
//   node kept-in-browser.mjs [--browser chromium,firefox,webkit]
//   node kept-in-browser.mjs --browser webkit --program <another build of it>

import { spawn, spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

const { values } = parseArgs({
  options: { browser: { type: "string", default: "chromium,firefox,webkit" }, program: { type: "string" } },
});
const require = createRequire(new URL("../../parity/package.json", import.meta.url));
const browsers = require("playwright");
const { DaemonClient } = await import(pathToFileURL(require.resolve("@getpaseo/client/internal/daemon-client")));

const clients = path.resolve(import.meta.dirname, "..");
const folder = mkdtempSync(path.join(os.tmpdir(), "paseo-kept-in-browser-"));
const run = (command, ...args) => {
  const { status, error } = spawnSync(command, args, { cwd: clients, stdio: "inherit" });
  if (status !== 0) throw error ?? new Error(`${command} ended with ${status}`);
};
const WEB = "wasm32-unknown-unknown";
const RULES = [
  "rows_stay", "rows_of_another_form_go", "a_late_tab_does_not_write_over_another", "places_need_a_whole_directory",
  "wanted_pictures_stay",
];

/** The original daemon, which says where it listens after each order. */
async function startDaemon(origin) {
  const env = { ...process.env, PASEO_CORS_ORIGINS: origin };
  const child = spawn("node", [path.join(import.meta.dirname, "daemon.ts")], { stdio: ["pipe", "pipe", "inherit"], env });
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  const { value: address } = await lines.next();
  const order = async (what) => {
    child.stdin.write(`${what}\n`);
    await lines.next();
  };
  const end = () => new Promise((resolve) => child.once("exit", resolve).stdin.end());
  return { address, order, end };
}

/** An agent that heard one prompt. */
async function startChat(address) {
  const client = new DaemonClient({ url: address, clientId: "writer", clientType: "cli" });
  await client.connect();
  const { workspace } = await client.openProject(folder);
  const agent = await client.createAgent({ provider: "echo", cwd: folder, workspaceId: workspace.id });
  const say = async (text) => {
    await client.sendAgentMessage(agent.id, text);
    await client.waitForFinish(agent.id, 30_000);
  };
  await say("one");
  return { agent: agent.id, say, end: () => client.close() };
}

async function check(name, page) {
  const { context, open, call, origin } = page;
  for (const rule of RULES) {
    await call(await open(), rule, rule);
    console.log(`ok   ${name}: ${rule}`);
  }

  const daemon = await startDaemon(origin);
  try {
    const chat = await startChat(daemon.address);
    await call(await open(), "shows_the_chat", daemon.address, chat.agent, 2, true);
    await chat.say("two");
    // A new page, which is not connected at first.
    const again = await open();
    await call(again, "shows_the_chat", daemon.address, chat.agent, 2, false);
    await call(await open(), "shows_the_chat", daemon.address, chat.agent, 4, true);
    await chat.end();
  } finally {
    await daemon.end();
  }
  console.log(`ok   ${name}: a chat shows before the daemon answers`);

  await context.addInitScript(() => Object.defineProperty(globalThis, "indexedDB", { value: undefined }));
  const why = await call(await open(), "says_why_nothing_is_kept");
  if (why !== "the browser has no database") throw new Error(why);
  console.log(`ok   ${name}: it works without a database`);
}

const server = createServer((request, response) => {
  const file = { "/kept.js": "text/javascript", "/kept_bg.wasm": "application/wasm" }[request.url];
  response.setHeader("content-type", file ?? "text/html");
  response.end(file ? readFileSync(path.join(folder, request.url)) : "<!doctype html>");
});
try {
  run("cargo", "build", "--locked", "-p", "paseo-network", "--example", "kept-in-browser", "--target", WEB);
  const targets = path.resolve(process.env.CARGO_TARGET_DIR ?? path.join(clients, "target"));
  const program = path.join(targets, WEB, "debug/examples/kept-in-browser.wasm");
  run("wasm-bindgen", "--target", "web", "--no-typescript", "--out-name", "kept", "--out-dir", folder, program);
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const address = `http://127.0.0.1:${server.address().port}/`;

  for (const name of values.browser.split(",")) {
    const browser = await browsers[name].launch({ executablePath: values.program });
    try {
      const context = await browser.newContext();
      let failure;
      const open = async () => {
        const page = await context.newPage();
        // A panic in Rust never answers, so it has to end the wait.
        page.on("console", (message) => message.type() === "error" && failure?.(new Error(message.text())));
        page.on("pageerror", (error) => failure?.(error));
        await page.goto(address);
        return page;
      };
      const call = async (page, what, ...args) => {
        const failed = new Promise((_, reject) => {
          failure = reject;
          setTimeout(() => reject(new Error(`${what} takes too long`)), 60_000).unref();
        });
        const done = page.evaluate(async ([what, args]) => {
          const kept = await import("/kept.js");
          await kept.default();
          return kept[what](...args);
        }, [what, args]);
        const result = await Promise.race([done, failed]);
        await page.close();
        return result;
      };
      await check(name, { context, open, call, origin: new URL(address).origin });
    } finally {
      await browser.close();
    }
  }
} catch (error) {
  console.error(error);
  process.exitCode = 1;
} finally {
  server.close();
  rmSync(folder, { recursive: true, force: true });
}
