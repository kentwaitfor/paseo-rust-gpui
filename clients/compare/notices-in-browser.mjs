// Checks in real browsers how the client shows notices there. The page has a stand-in for the browser's `Notification`,
// so none is really shown. Needs `npm ci` in parity, Playwright's browsers, and wasm-bindgen-cli in the version of
// Cargo.lock. No window opens.
//
//   node notices-in-browser.mjs [--browser chromium,firefox,webkit]

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { parseArgs } from "node:util";

const { values } = parseArgs({ options: { browser: { type: "string", default: "chromium,firefox,webkit" } } });
const browsers = createRequire(new URL("../../parity/package.json", import.meta.url))("playwright");

const clients = path.resolve(import.meta.dirname, "..");
const folder = mkdtempSync(path.join(os.tmpdir(), "paseo-notices-in-browser-"));
const run = (command, ...args) => {
  const { status, error } = spawnSync(command, args, { cwd: clients, stdio: "inherit" });
  if (status !== 0) throw error ?? new Error(`${command} ended with ${status}`);
};
const WEB = "wasm32-unknown-unknown";

/** Runs in the page. `answer` is what the person says, or `null` for an old browser that returns nothing. */
async function play({ permission, answer, throws }) {
  const shown = [];
  let focused = 0;
  window.focus = () => (focused += 1);
  if (permission === undefined) {
    delete globalThis.Notification;
  } else {
    globalThis.Notification = class extends EventTarget {
      static permission = permission;
      static requestPermission() {
        if (answer === null) return undefined;
        return new Promise((resolve) => setTimeout(() => resolve((this.permission = answer))));
      }
      constructor(title, { body, icon }) {
        super();
        if (throws) throw new TypeError("Illegal constructor");
        shown.push({ title, body, icon });
        this.at = shown.length - 1;
        all.push(this);
      }
    };
  }
  const all = [];
  const notices = await import("/notices.js");
  await notices.default();
  const app = new notices.App();
  const said = [app.permission(), app.tell("One"), app.tell("Two")];
  // The answer comes a little later.
  await new Promise((resolve) => setTimeout(resolve, 50));
  said.push(app.go_on());
  for (const [at, event] of [[1, "click"], [1, "click"], [0, "close"]]) {
    all[at]?.dispatchEvent(new Event(event));
    said.push(app.go_on());
  }
  return { said, shown, focused };
}

const click = "Clicked(NoticeId(1)) opens Host { host: \"h\" }";
const shown = ["One", "Two"].map((title) => ({ title, body: "body", icon: "/picture.png" }));
const STORIES = {
  "shows it, and a click opens it each time": [
    { permission: "granted" },
    { said: ["Granted", "Shown", "Shown", "", click, click, "Closed(NoticeId(0))"], shown, focused: 2 },
  ],
  "asks once, and shows all after a yes": [
    { permission: "default", answer: "granted" },
    { said: ["Open", "Waits", "Waits", "Answered(true)", click, click, "Closed(NoticeId(0))"], shown, focused: 2 },
  ],
  "shows none after a no": [
    { permission: "default", answer: "denied" },
    { said: ["Open", "Waits", "Waits", "Answered(false)", "", "", ""], shown: [], focused: 0 },
  ],
  "takes the silence of an old browser as a no": [
    { permission: "default", answer: null },
    { said: ["Open", "Waits", "Waits", "Answered(false)", "", "", ""], shown: [], focused: 0 },
  ],
  "knows when the person said no before": [
    { permission: "denied" },
    { said: ["Denied", "NotShown", "NotShown", "", "", "", ""], shown: [], focused: 0 },
  ],
  "works in a browser without notices": [
    {},
    { said: ["Unsupported", "NotShown", "NotShown", "", "", "", ""], shown: [], focused: 0 },
  ],
};

const server = createServer((request, response) => {
  const file = { "/notices.js": "text/javascript", "/notices_bg.wasm": "application/wasm" }[request.url];
  response.setHeader("content-type", file ?? "text/html");
  response.end(file ? readFileSync(path.join(folder, request.url)) : "<!doctype html>");
});
try {
  run("cargo", "build", "--locked", "-p", "paseo-system-notifications", "--example", "notices-in-browser", "--target", WEB);
  const targets = path.resolve(process.env.CARGO_TARGET_DIR ?? path.join(clients, "target"));
  const program = path.join(targets, WEB, "debug/examples/notices-in-browser.wasm");
  run("wasm-bindgen", "--target", "web", "--no-typescript", "--out-name", "notices", "--out-dir", folder, program);
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));

  for (const name of values.browser.split(",")) {
    const browser = await browsers[name].launch();
    try {
      const inNewPage = async (story) => {
        const page = await browser.newPage();
        await page.goto(`http://127.0.0.1:${server.address().port}/`);
        const result = await page.evaluate(play, story);
        await page.close();
        return result;
      };
      for (const [what, [story, expected]] of Object.entries(STORIES)) {
        assert.deepEqual(await inNewPage(story), expected, `${name}: ${what}`);
        console.log(`ok   ${name}: ${what}`);
      }
      const { said } = await inNewPage({ permission: "granted", throws: true });
      assert.match(said[3], /^Failed\(NoticeId\(0\), .*Illegal constructor.*\), Failed\(NoticeId\(1\), /s);
      console.log(`ok   ${name}: says why the browser shows none`);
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
