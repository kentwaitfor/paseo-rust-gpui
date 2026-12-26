// Saves pictures of the original's switcher between workspaces, with made-up workspaces. Needs `npm ci` in parity.
//
//   node switcher-pictures.ts <folder>
//
// The example `switcher-pictures` of paseo-workspaces-view draws ours with the same names.

import { mkdirSync, readFileSync } from "node:fs";
import path from "node:path";

import { originalDaemon } from "../../parity/src/daemon.ts";
import { withoutProviders } from "../../parity/src/programs.ts";
import { World } from "../../parity/src/world.ts";
import { FONTS, openBrowser, prepare, resize } from "./original-chat.ts";
import { THEMES } from "./picture-themes.ts";

const [folder] = process.argv.slice(2);
if (!folder) throw new Error("Usage: node switcher-pictures.ts <folder>");
mkdirSync(folder, { recursive: true });

const tests = path.join(import.meta.dirname, "../paseo-workspaces-view/tests");
const read = (name: string) => JSON.parse(readFileSync(path.join(tests, name), "utf8"));
const { now, projects, workspaces } = read("original-places.json");
const { branches, looks } = read("switched-looks.json");
for (const own of workspaces) if (branches[own.id]) own.gitRuntime = { currentBranch: branches[own.id] };

/** Only the workspaces are made up. The daemon answers everything else. */
function madeUp(text: string) {
  const { type, message } = JSON.parse(text);
  const payload = message?.payload;
  if (message?.type === "project.list.response") payload.projects = projects;
  else if (message?.type === "fetch_workspaces_response") Object.assign(payload, { entries: workspaces, emptyProjects: [] });
  else return text;
  return JSON.stringify({ type, message });
}

const settings = { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") };
const world = await World.create(originalDaemon(), "switcher", settings);
const browser = await openBrowser();
try {
  const endpoint = `127.0.0.1:${world.daemon.port}`;
  for (const theme of THEMES) {
    for (const { name, recent, stays, steps } of looks) {
      const context = await browser.newContext({ viewport: null, locale: "en-US" });
      await context.addInitScript(prepare, { endpoint, theme, fonts: FONTS });
      await context.addInitScript(({ recent, isHeld }: any) => {
        localStorage.setItem("paseo:workspace-mru", JSON.stringify(recent.map((workspaceId: string) => ({ serverId: "srv_parity", workspaceId }))));
        const keys = { "workspace-switcher-next-alt-backquote-web": "F6" };
        if (!isHeld) localStorage.setItem("@paseo:keyboard-shortcut-overrides", JSON.stringify(keys));
      }, { recent, isHeld: stays === "whileHeld" });
      const page = await context.newPage();
      await page.clock.setFixedTime(now);
      await page.routeWebSocket(/./, (own: any) => {
        const server = own.connectToServer();
        own.onMessage((text: any) => server.send(text));
        server.onMessage((text: any) => own.send(typeof text === "string" ? madeUp(text) : text));
      });
      await resize(page, { width: 1200, height: 800 });
      await page.goto(`http://${endpoint}/`);
      await page.getByTestId("sidebar-pinned-section").waitFor();
      await page.waitForTimeout(500);
      if (stays === "whileHeld") {
        await page.keyboard.down("Alt");
        await page.keyboard.press("Backquote");
        await page.waitForTimeout(300);
        for (let step = 0; step < steps; step += 1) await page.keyboard.press("Backquote");
      } else {
        await page.keyboard.press("F6");
      }
      await page.getByTestId("workspace-switcher-hud").waitFor();
      await page.waitForTimeout(500);
      await page.screenshot({ path: path.join(folder, `${name}-${theme}.png`) });
      await context.close();
    }
  }
} finally {
  await browser.close();
  await world.dispose();
}
