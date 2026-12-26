// Checks in real browsers that an HTML file is shown as a page, that this page reaches neither the network nor the app,
// and that menus and dialogs are seen over it. Needs `npm ci` in parity, Playwright's browsers, and wasm-bindgen-cli in
// the version of Cargo.lock. No window opens.
//
//   node preview-in-browser.mjs [--browser chromium,firefox,webkit] [--pictures <folder>]

import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { parseArgs } from "node:util";

const { values } = parseArgs({
  options: { browser: { type: "string", default: "chromium,firefox,webkit" }, pictures: { type: "string" } },
});
const require = createRequire(new URL("../../parity/package.json", import.meta.url));
const browsers = require("playwright");
const clients = path.resolve(import.meta.dirname, "..");
const folder = mkdtempSync(path.join(os.tmpdir(), "paseo-preview-in-browser-"));
if (values.pictures) mkdirSync(values.pictures, { recursive: true });
const run = (command, ...args) => {
  const { status, error } = spawnSync(command, args, { cwd: clients, stdio: "inherit" });
  if (status !== 0) throw error ?? new Error(`${command} ended with ${status}`);
};
const WEB = "wasm32-unknown-unknown";
const PAGE = `<!doctype html><style>html,body{margin:0;height:100%} body{background:#3060c0;color:#fff;overflow:hidden}</style>
<body><script type="module">import start from "/preview.js"; await start(); window.told = await import("/preview.js");</script></body>`;

/** Tries what it must not do, and writes down how that went. */
const file = (address) => `<h1 id="end" style="color: rgb(1, 2, 3)">Plan</h1><button onclick="clicks += 1">Press</button>
<a id="link" href="#end">Within</a><p id="out"></p><script>
  var clicks = 0;
  const went = {};
  const tries = async (name, act) => { try { went[name] = String(await act()); } catch { went[name] = "refused"; } };
  const loads = (tag) => new Promise((done, fail) => {
    const element = Object.assign(document.createElement(tag), { onload: () => done("loaded"), onerror: fail, src: "${address}out" });
    document.body.append(element);
  });
  (async () => {
    localStorage.setItem("a", "kept"); went.storage = localStorage.getItem("a");
    await tries("fetch", () => fetch("${address}out"));
    await tries("image", () => loads("img"));
    await tries("script", () => loads("script"));
    await tries("parent", () => parent.document.title);
    await tries("cookie", () => document.cookie);
    await tries("window", () => String(open("${address}out")));
    await tries("top", () => { top.location = "${address}out"; });
    document.getElementById("out").textContent = JSON.stringify(went);
  })();
</script>`;

const same = (is, wanted, what) => {
  if (JSON.stringify(is) !== JSON.stringify(wanted)) {
    throw new Error(`${what}: ${JSON.stringify(is)} and not ${JSON.stringify(wanted)}`);
  }
};

async function check(name, page, address, asked) {
  const say = (what) => console.log(`ok   ${name}: ${what}`);
  const does = async (what, ...args) => {
    await page.evaluate(([what, args]) => window.told[what](...args), [what, args]);
    await page.waitForTimeout(600);
  };
  const keep = async (state) => {
    if (values.pictures) await page.screenshot({ path: path.join(values.pictures, `${name}-${state}.png`) });
  };
  await page.goto(address);
  await page.waitForFunction(() => document.querySelector("canvas") && window.told && document.querySelector("iframe"));
  await does("show_file", file(address));
  same(await page.locator("iframe").count(), 1, "frames");
  const frame = page.frameLocator("iframe");
  await frame.locator("#out:not(:empty)").waitFor();
  const went = JSON.parse(await frame.locator("#out").textContent());
  const refused = "refused";
  const { window, ...others } = went;
  same(
    others,
    { storage: "kept", fetch: refused, image: refused, script: refused, parent: refused, cookie: refused, top: refused },
    "what the page could do",
  );
  if (window !== "null" && window !== refused) throw new Error(`it opened a window: ${window}`);
  same(asked, [], "what the network was asked for");
  say("the page's own scripts run and reach nothing");

  const box = await page.locator("iframe").boundingBox();
  same([box.x, box.y, box.width, box.height], [0, 40, 800, 560], "its place");
  await frame.getByRole("button").click();
  await frame.locator("#link").click();
  const inside = page.frames().at(-1);
  same(await inside.evaluate(() => [clicks, location.hash]), [1, "#end"], "clicks");
  await keep("page");
  say("it is in its place, and links within it work");

  // What the browser finds at a point: the page, or the app's canvas.
  const at = (x, y) => page.evaluate(([x, y]) => document.elementFromPoint(x, y).tagName, [x, y]);
  same([await at(60, 60), await at(400, 300)], ["IFRAME", "IFRAME"], "before the menu");
  await does("open_menu");
  same([await at(60, 60), await at(400, 300)], ["CANVAS", "CANVAS"], "with the menu");
  await keep("menu");
  // A press beside the menu closes it and does nothing in the page.
  await page.mouse.click(400, 300);
  await page.waitForTimeout(600);
  same([await at(60, 60), await at(400, 300)], ["IFRAME", "IFRAME"], "after the menu");
  await does("ask_something");
  same(await at(400, 300), "CANVAS", "with a question");
  await keep("question");
  await page.keyboard.press("Escape");
  await page.waitForTimeout(600);
  same(await at(400, 300), "IFRAME", "after the question");
  say("a menu and a question are over it");

  await does("show_tab", false);
  same(await at(400, 300), "CANVAS", "while hidden");
  await does("show_tab", true);
  same(await inside.evaluate(() => clicks), 1, "it goes on after it was hidden");
  say("it hides and goes on where it was");
  await does("show_file", "<p>Other</p>");
  same(await frame.locator("p").textContent(), "Other", "a changed file");
  same(await page.locator("iframe").count(), 1, "frames");
  say("a changed file is shown anew");
}

const asked = [];
const server = createServer((request, response) => {
  const kind = { "/preview.js": "text/javascript", "/preview_bg.wasm": "application/wasm" }[request.url];
  if (request.url === "/out") asked.push(request.url);
  response.setHeader("content-type", kind ?? "text/html");
  response.end(kind ? readFileSync(path.join(folder, request.url)) : PAGE);
});
try {
  run("cargo", "build", "--locked", "-p", "paseo-html-preview", "--example", "preview-in-browser", "--target", WEB);
  const targets = path.resolve(process.env.CARGO_TARGET_DIR ?? path.join(clients, "target"));
  const program = path.join(targets, WEB, "debug/examples/preview-in-browser.wasm");
  run("wasm-bindgen", "--target", "web", "--no-typescript", "--out-name", "preview", "--out-dir", folder, program);
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const address = `http://127.0.0.1:${server.address().port}/`;
  for (const name of values.browser.split(",")) {
    const browser = await browsers[name].launch();
    try {
      const page = await browser.newPage({ viewport: { width: 800, height: 600 } });
      page.on("pageerror", (error) => console.error(`${name}: ${error}`));
      // A panic in Rust says there what happened.
      page.on("console", (message) => message.text().startsWith("panicked") && console.error(`${name}: ${message.text()}`));
      page.setDefaultTimeout(60_000);
      await check(name, page, address, asked);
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
