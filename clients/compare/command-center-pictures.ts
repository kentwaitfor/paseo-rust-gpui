// Saves pictures of the original's command center, with made-up workspaces. Needs `npm ci` in parity.
//
//   node command-center-pictures.ts <folder>
//
// The example `command-center-pictures` of paseo-command-center-view draws ours with the same names.

import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

import { originalDaemon } from "../../parity/src/daemon.ts";
import { withoutProviders } from "../../parity/src/programs.ts";
import { World } from "../../parity/src/world.ts";
import { FONTS, openBrowser, prepare, resize } from "./original-chat.ts";
import { THEMES } from "./picture-themes.ts";

const [folder] = process.argv.slice(2);
if (!folder) throw new Error("Usage: node command-center-pictures.ts <folder>");
mkdirSync(folder, { recursive: true });

const read = (name: string) => JSON.parse(readFileSync(path.join(import.meta.dirname, "..", name), "utf8"));
const { now, projects, workspaces } = read("paseo-workspaces-view/tests/original-places.json");
const { branches, archived, looks } = read("paseo-command-center-view/tests/looks.json");
for (const own of workspaces) if (branches[own.id]) own.gitRuntime = { currentBranch: branches[own.id] };

/** Only the workspaces are made up. The daemon answers everything else. `null` is no answer at all. */
function madeUp(text: string, isLanding: boolean) {
  const { type, message } = JSON.parse(text);
  const payload = message?.payload;
  if (message?.type === "project.list.response") payload.projects = projects;
  else if (message?.type === "fetch_workspaces_response") Object.assign(payload, { entries: workspaces, emptyProjects: [] });
  else if (/^workspace\.archive\..*response$/.test(message?.type)) {
    if (isLanding) return null;
    if (payload.snapshot) payload.snapshot.items = archived.map((value: unknown, at: number) => ({ seq: at + 1, value }));
  } else return text;
  return JSON.stringify({ type, message });
}

const settings = { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") };
const world = await World.create(originalDaemon(), "command-center", settings);
const browser = await openBrowser();
/** By look and test ID: x, y, width and height. */
const places: Record<string, Record<string, number[]>> = {};
try {
  const endpoint = `127.0.0.1:${world.daemon.port}`;
  for (const theme of THEMES) {
    for (const { name, on, tab, typed, enter, isLanding } of looks) {
      const context = await browser.newContext({ viewport: null, locale: "en-US" });
      await context.addInitScript(prepare, { endpoint, theme, fonts: FONTS });
      const page = await context.newPage();
      await page.clock.setFixedTime(now);
      await page.routeWebSocket(/./, (own: any) => {
        const server = own.connectToServer();
        own.onMessage((text: any) => server.send(text));
        server.onMessage((text: any) => {
          const told = typeof text === "string" ? madeUp(text, isLanding) : text;
          if (told !== null) own.send(told);
        });
      });
      if (on === "app") {
        // As in the app for phones, where it fills the screen.
        await page.route(/index-\w+\.js/, async (route: any) => {
          const response = await route.fetch();
          const [before, after] = ["usesCompactBottomSheet:t.isNative", "usesCompactBottomSheet:!0"];
          const script = await response.text();
          if (!script.includes(before)) throw new Error("The web app has changed");
          await route.fulfill({ response, body: script.replace(before, after) });
        });
      }
      await resize(page, on ? { width: 390, height: 844 } : { width: 1200, height: 800 });
      await page.goto(`http://${endpoint}/`);
      await page.getByTestId(on ? "menu-button" : "sidebar-pinned-section").waitFor();
      await page.waitForTimeout(on ? 1500 : 500);
      await page.keyboard.press("Control+k");
      await page.getByTestId("command-center-panel").waitFor();
      if (on === "app") {
        // The app turns the list and each row over. A browser leaves out the first.
        await page.addStyleTag({ content: ":has(+ [data-testid=command-center-bar]) { transform: scaleY(-1) }" });
      }
      if (tab) await page.getByTestId(`command-center-tab-${tab}`).click();
      if (typed) await page.keyboard.type(typed);
      await page.waitForTimeout(500);
      if (enter) await page.keyboard.press("Enter");
      await page.mouse.move(5, 5);
      await page.waitForTimeout(700);
      if (theme === "light") {
        places[name] = await page.evaluate(() => {
          const found = document.querySelectorAll("[data-testid^=command-center]");
          const round = (n: number) => Math.round(n * 100) / 100;
          const boxes = [...found].map((own) => {
            const { x, y, width, height } = own.getBoundingClientRect();
            return [(own as HTMLElement).dataset.testid, [x, y, width, height].map(round)] as const;
          });
          return Object.fromEntries(boxes.filter(([, box]) => box[2] > 0));
        });
      }
      await page.screenshot({ path: path.join(folder, `${name}-${theme}.png`) });
      await context.close();
    }
  }
  const lines = Object.entries(places).map(([look, own]) => {
    const boxes = Object.entries(own).map(([id, box]) => `    ${JSON.stringify(id)}: ${JSON.stringify(box)}`);
    return `  ${JSON.stringify(look)}: {\n${boxes.join(",\n")}\n  }`;
  });
  writeFileSync(path.join(folder, "places.json"), `{\n${lines.join(",\n")}\n}\n`);
} finally {
  await browser.close();
  await world.dispose();
}
