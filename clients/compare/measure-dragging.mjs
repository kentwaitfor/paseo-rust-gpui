// Drags rows and projects in the original app's sidebar and writes down where everything is after each step. The Rust
// client has to put it in the same places: see paseo-workspaces-view/tests/dragging.rs. The workspaces are those of
// original-places.json, which measure-workspaces.mjs made. Needs `npm ci` in parity. No window opens.
//
//   node measure-dragging.mjs <file> [--pictures <folder>] [--browser <program>]

import { mkdir, mkdtemp, readFile, realpath, rm, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { parseArgs } from "node:util";

import { Daemon, originalDaemon } from "../../parity/src/daemon.ts";
import { PROVIDERS_OFF } from "../../parity/src/programs.ts";
import { sandboxed } from "../../parity/src/sandbox.ts";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { pictures: { type: "string" }, browser: { type: "string" } },
});
const [file] = positionals;
const { now, projects, workspaces } = JSON.parse(
  await readFile(path.join(import.meta.dirname, "../paseo-workspaces-view/tests/original-places.json"), "utf8"),
);

const row = (id) => `sidebar-workspace-row-srv_parity:${id}`;
const project = (id) => `sidebar-project-row-${JSON.stringify(["srv_parity", id])}`;
const WIDE = { width: 1200, height: 1500 };
/** The pointer goes to the middle of `from` and then by each of `steps`, and is let go of. */
const drags = [
  { name: "pinned-down", from: row("w1"), steps: [[0, 6], [0, 1], [0, 10], [0, 12], [3, 8]] },
  { name: "pinned-up", from: row("w2"), steps: [[0, -7], [0, -20], [0, -30], [0, 25]] },
  { name: "ordinary", from: row("w3"), steps: [[0, 7], [0, 60]] },
  { name: "workspaces", sort: "manual", from: row("w4"), steps: [[8, 0], [0, 40], [0, 60], [0, -160], [0, 30]] },
  { name: "workspaces-far", sort: "manual", from: row("w10"), steps: [[0, 10], [0, 500]] },
  { name: "projects", from: project("alpha"), steps: [[0, 7], [0, 100], [0, 200], [0, 300]] },
  { name: "projects-up", from: project("beta"), steps: [[0, -7], [0, -100], [0, -200]] },
  { name: "escape", from: row("w1"), steps: [[0, 7], [0, 40]], ends: "escape" },
  { name: "scrolls", size: { width: 1200, height: 460 }, from: row("w1"), steps: [[0, 7], [0, 210]] },
  { name: "phone", size: { width: 390, height: 1800 }, from: row("w1"), steps: [[0, 5], [0, 40], [0, 20]], hold: 250 },
  { name: "phone-short", size: { width: 390, height: 1800 }, from: row("w1"), steps: [[0, 20], [0, 40]], hold: 50 },
  { name: "phone-hold", size: { width: 390, height: 1800 }, from: row("w1"), steps: [], hold: 250 },
];

const { chromium } = createRequire(path.join(import.meta.dirname, "../../parity/package.json"))("playwright");
// Before the daemon, which would run on if there is no browser.
const browser = await chromium.launch({ executablePath: values.browser });
const home = await mkdtemp(path.join(await realpath(os.tmpdir()), "paseo-client-test-"));
await mkdir(path.join(home, ".paseo"));
// Nobody's account may be used.
await writeFile(path.join(home, ".paseo/config.json"), JSON.stringify({ version: 1, agents: { providers: PROVIDERS_OFF } }));
const daemon = await Daemon.start(sandboxed(originalDaemon()), {
  userHome: home, logFile: path.join(home, "daemon.log"), env: { PASEO_WEB_UI_ENABLED: "true" },
});
try {
  if (values.pictures) await mkdir(values.pictures, { recursive: true });
  const measured = [];
  for (const drag of drags) measured.push(await measure(drag));
  await writeFile(file, `[\n${measured.map((drag) => JSON.stringify(drag)).join(",\n")}\n]\n`);
} finally {
  await browser.close();
  await daemon.stop();
  await rm(home, { recursive: true, force: true });
}

async function measure({ name, size = WIDE, sort = "created", from, steps, ends = "drop", hold }) {
  const { host } = new URL(daemon.url);
  const isPhone = hold !== undefined;
  const context = await browser.newContext({ viewport: size, deviceScaleFactor: 2, colorScheme: "dark", hasTouch: isPhone, isMobile: isPhone });
  const page = await context.newPage();
  await page.addInitScript((sort) => {
    localStorage.setItem("@paseo:onboarding", JSON.stringify({ completedAt: "2026-01-01T00:00:00Z" }));
    localStorage.setItem("sidebar-view", JSON.stringify({ state: { groupMode: "project", workspaceSort: sort }, version: 8 }));
  }, sort);
  await page.routeWebSocket(/.*/, (own) => {
    const server = own.connectToServer();
    server.onMessage((text) => own.send(typeof text === "string" ? madeUp(text) : text));
  });
  await page.goto(`http://${host}/`);
  if (isPhone) await page.getByTestId("menu-button").first().click();
  await page.getByTestId("sidebar-pinned-section").waitFor();
  await page.waitForTimeout(1000);

  const seen = [];
  const look = async () => {
    await page.waitForTimeout(400);
    if (values.pictures) await page.screenshot({ path: path.join(values.pictures, `${name}-${seen.length}.png`) });
    seen.push(await page.evaluate(places));
  };
  await look();
  const box = await page.getByTestId(from).boundingBox();
  let [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
  const cdp = isPhone && (await context.newCDPSession(page));
  const touch = (type) => cdp.send("Input.dispatchTouchEvent", { type, touchPoints: type === "touchEnd" ? [] : [{ x, y }] });
  if (isPhone) {
    await touch("touchStart");
    await page.waitForTimeout(hold);
    // A finger that only rests.
    if (steps.length === 0) await look();
  } else {
    await page.mouse.move(x, y);
    await page.mouse.down();
  }
  for (const [right, down] of steps) {
    [x, y] = [x + right, y + down];
    if (isPhone) await touch("touchMove");
    else await page.mouse.move(x, y);
    await look();
  }
  if (ends === "escape") await page.keyboard.press("Escape");
  if (isPhone) await touch("touchEnd");
  else await page.mouse.up();
  await look();
  const kept = await page.evaluate(() => JSON.parse(localStorage.getItem("sidebar-project-workspace-order"))?.state ?? null);
  const opened = new URL(page.url()).pathname.split("/workspace/")[1] ?? null;
  await context.close();
  return { name, size: [size.width, size.height], sort, from, hold, steps, ends, seen, kept, opened };
}

/** Of every row and header, from the top of its picture on. */
function places() {
  const all = document.querySelectorAll('[data-testid^="sidebar-workspace-row-"], [data-testid^="sidebar-project-row-"]');
  const place = (element) => {
    const { x, y, width, height } = element.getBoundingClientRect();
    return [element.dataset.testid, [x, y, width, height].map((side) => Math.round(side * 100) / 100)];
  };
  return Object.fromEntries([...all].map(place));
}

function madeUp(text) {
  const { type, message } = JSON.parse(text);
  const payload = message?.payload;
  if (message?.type === "project.list.response") payload.projects = projects;
  else if (message?.type === "fetch_workspaces_response") Object.assign(payload, { entries: workspaces, emptyProjects: [projects[2]] });
  else return text;
  return JSON.stringify({ type, message });
}
