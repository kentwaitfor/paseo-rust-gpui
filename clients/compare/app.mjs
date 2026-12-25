// Runs the app that `paseo-app/bundle.mjs` built with the original daemon, and sees whether it
// connects, and connects again after the daemon restarts. No window opens. Needs `npm ci` in parity.
//
//   node app.mjs web <bundle> [--picture <png>] [--browser <program>]
//   node app.mjs ios-simulator <bundle> [--picture <png>]

import { spawn, spawnSync } from "node:child_process";
import { createReadStream, existsSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { connect } from "node:net";
import path from "node:path";
import { createInterface } from "node:readline";
import { setTimeout as delay } from "node:timers/promises";
import { parseArgs } from "node:util";

const PATIENCE = 60_000;
const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { picture: { type: "string" }, browser: { type: "string" } },
});
const [target, bundle] = positionals;
const targets = { web, "ios-simulator": iosSimulator };
if (!targets[target] || !bundle) throw new Error("Usage: node app.mjs <web|ios-simulator> <bundle>");

const undo = [];
const daemon = spawn("node", [path.join(import.meta.dirname, "daemon.ts")], { stdio: ["pipe", "pipe", "inherit"] });
undo.push(() => daemon.stdin.end());
const answers = createInterface({ input: daemon.stdout })[Symbol.asyncIterator]();
const lines = [];
const heard = (line) => {
  console.log(`  ${line}`);
  lines.push(line);
};

try {
  const { host } = new URL((await answers.next()).value);
  await targets[target](host);
  await connected(1);
  daemon.stdin.write("restart\n");
  await answers.next();
  await connected(2);
  console.log(`The app on ${target} connects, and connects again.`);
} finally {
  // One that fails must not keep the others from running, or a simulator would stay behind.
  for (const step of undo.reverse()) {
    try {
      await step();
    } catch (error) {
      console.error(error.message);
      process.exitCode = 1;
    }
  }
}

/** Waits until the app has said this many times that it is connected. */
async function connected(times) {
  const deadline = Date.now() + PATIENCE;
  while (lines.filter((line) => line === "Daemon 0.22.4: Connected").length < times) {
    if (Date.now() > deadline) throw new Error(`Not connected ${times} times`);
    await delay(50);
  }
}

/** The page has to come from where the daemon is, so this serves the page and passes the rest on. */
async function web(host) {
  const types = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm" };
  const server = createServer((request, response) => {
    const { pathname } = new URL(request.url, "http://page");
    const file = path.join(bundle, pathname === "/" ? "index.html" : path.basename(pathname));
    if (!existsSync(file)) return response.writeHead(404).end();
    response.writeHead(200, { "content-type": types[path.extname(file)] });
    createReadStream(file).pipe(response);
  });
  server.on("upgrade", (request, socket, head) => {
    const { hostname, port } = new URL(`http://${host}`);
    const onward = connect(Number(port), hostname, () => {
      const headers = [];
      for (let at = 0; at < request.rawHeaders.length; at += 2) headers.push(request.rawHeaders.slice(at, at + 2).join(": "));
      onward.write(`GET ${request.url} HTTP/1.1\r\n${headers.join("\r\n")}\r\n\r\n`);
      onward.write(head);
      onward.pipe(socket).pipe(onward);
    });
    onward.on("error", () => socket.destroy());
    socket.on("error", () => onward.destroy());
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  undo.push(() => {
    server.close();
    server.closeAllConnections();
  });

  const { chromium } = createRequire(path.join(import.meta.dirname, "../../parity/package.json"))("playwright");
  // GPUI asks for the size in real pixels, which Playwright's own way to scale a page leaves unscaled.
  const args = ["--force-device-scale-factor=2", "--window-size=1440,900"];
  const browser = await chromium.launch({ executablePath: values.browser, args });
  undo.push(async () => {
    if (values.picture) await page.screenshot({ path: values.picture });
    await browser.close();
  });
  const page = await browser.newPage({ viewport: null, colorScheme: "dark" });
  // GPUI's own notes start with their level. A debug build writes thousands.
  page.on("console", (message) => /^\[(DEBUG|INFO)\]/.test(message.text()) || heard(message.text()));
  page.on("pageerror", (error) => heard(`Error: ${error.message}`));
  await page.goto(`http://127.0.0.1:${server.address().port}/`);
}

/** A simulator of its own, so that it touches nothing in the others. */
async function iosSimulator(host) {
  const simctl = (...args) => {
    const { status, stdout, stderr } = spawnSync("xcrun", ["simctl", ...args], { encoding: "utf8" });
    if (status !== 0) throw new Error(`simctl ${args[0]}: ${stderr}`);
    return stdout.trim();
  };
  // A phone that folds has two screens, and a picture needs one. The newest system may have no other.
  const choices = JSON.parse(simctl("list", "--json", "runtimes"))
    .runtimes.filter(({ isAvailable, platform }) => isAvailable && platform === "iOS")
    .map((runtime) => ({ runtime, phone: runtime.supportedDeviceTypes.find(({ name }) => /^iPhone \d+/.test(name)) }));
  const { runtime, phone } = choices.findLast(({ phone }) => phone) ?? {};
  if (!phone) throw new Error("Xcode has no simulator of an iPhone");
  const device = simctl("create", "Paseo Rust test", phone.identifier, runtime.identifier);
  undo.push(() => simctl("delete", device));
  simctl("boot", device);
  undo.push(() => simctl("shutdown", device));
  simctl("bootstatus", device);
  simctl("ui", device, "appearance", "dark");
  simctl("install", device, bundle);
  const app = spawn("xcrun", ["simctl", "launch", "--console", device, "io.github.kentwaitfor.paseo-rust-gpui"], {
    env: { ...process.env, SIMCTL_CHILD_PASEO_LOCAL_DAEMON: host },
    stdio: ["ignore", "pipe", "pipe"],
  });
  for (const input of [app.stdout, app.stderr]) createInterface({ input }).on("line", heard);
  undo.push(() => {
    if (values.picture) simctl("io", device, "screenshot", values.picture);
    app.kill();
  });
}
