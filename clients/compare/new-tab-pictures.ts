// Opens a new tab in the original app, saves pictures and writes down where everything is. The Rust client has to look
// the same: see `new-tab-pictures.rs` and the tests of `paseo-new-tab-view`. No window opens, and no provider starts.
//
//   node new-tab-pictures.ts <folder>

import { execFileSync } from "node:child_process";
import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { originalDaemon } from "../../parity/src/daemon.ts";
import { withoutProviders } from "../../parity/src/programs.ts";
import { World } from "../../parity/src/world.ts";
import { FONTS, openBrowser, prepare, resize } from "./original-chat.ts";

const [folder] = process.argv.slice(2);
if (!folder) throw new Error("Usage: node new-tab-pictures.ts <folder>");
await mkdir(folder, { recursive: true });

/** How many minutes ago each agent was archived. */
const ARCHIVED = {
  "Fix the login": 5,
  "A title that is so long that it has no room beside the time when it was archived": 3 * 60,
  "": 2 * 24 * 60,
  "The fourth": 20 * 24 * 60,
};
const PROFILES = [
  { id: "htop", name: "htop", command: "htop" },
  { id: "claude", name: "Claude Code", command: "claude" },
];
const LOOKS: Record<string, { size: [number, number]; archived: number; profiles: number; act?: (page: any) => Promise<unknown> }> = {
  plain: { size: [1200, 800], archived: 0, profiles: 0 },
  all: { size: [1200, 800], archived: 4, profiles: 2 },
  two: { size: [1200, 800], archived: 2, profiles: 2, act: (page) => page.keyboard.press("ArrowUp") },
  low: { size: [900, 420], archived: 4, profiles: 2 },
  hovered: { size: [1200, 800], archived: 4, profiles: 2, act: (page) => seen(page, "archived-show-all").hover() },
  pencil: { size: [1200, 800], archived: 4, profiles: 2, act: (page) => seen(page, "edit-terminal-profiles").hover() },
};
const seen = (page: any, name: string) => page.getByTestId(`workspace-new-tab-${name}`).filter({ visible: true }).first();

const env = { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") };
const world = await World.create(originalDaemon(), "new-tab", env);
const browser = await openBrowser();
try {
  execFileSync("git", ["init", "-q", world.repo]);
  const client = await world.connect();
  await client.fetchAgents({ subscribe: {} });
  const { workspace } = await client.openProject(world.repo);
  const ids: string[] = [];
  for (const title of Object.keys(ARCHIVED)) {
    const place = { cwd: world.repo, workspaceId: workspace!.id, title: title || "Untitled" };
    const { id } = await client.createAgent({ ...place, provider: "mock", modeId: "load-test", model: "e2e-fast-stream" });
    await client.archiveAgent(id);
    ids.push(id);
  }
  const now = Date.now();
  const entries = Object.entries(ARCHIVED);
  /** Only the times, the titles and the number of the archived agents are made up. */
  const madeUp = (text: string, count: number) => {
    if (!text.includes('"agent.archive.sync.response"')) return text;
    const place = (own: any) => ids.indexOf(own?.agentId ?? own?.id);
    return JSON.stringify(JSON.parse(text), (_, own) => {
      if (Array.isArray(own)) return own.filter((one) => place(one?.value) < count);
      if (place(own) < 0) return own;
      const [title, minutes] = entries[place(own)]!;
      return { ...own, title, archivedAt: new Date(now - minutes * 60_000).toISOString() };
    });
  };
  const endpoint = `127.0.0.1:${world.daemon.port}`;
  for (const [name, { size: [width, height], archived, profiles, act }] of Object.entries(LOOKS)) {
    await client.patchDaemonConfig({ terminalProfiles: PROFILES.slice(0, profiles) });
    for (const theme of ["light", "dark"]) {
      const context = await browser.newContext({ viewport: null, locale: "en-US" });
      await context.addInitScript(prepare, { endpoint, theme, fonts: FONTS });
      const page = await context.newPage();
      await page.routeWebSocket(/./, (own: any) => {
        const server = own.connectToServer();
        own.onMessage((text: any) => server.send(text));
        server.onMessage((text: any) => own.send(typeof text === "string" ? madeUp(text, archived) : text));
      });
      await resize(page, { width, height });
      await page.goto(`http://${endpoint}/h/srv_parity/workspace/${workspace!.id}`);
      await page.getByTestId("workspace-tabs-row").filter({ visible: true }).first().waitFor();
      await page.waitForTimeout(1500);
      await page.keyboard.press("Control+t");
      await seen(page, "panel").waitFor();
      await page.waitForTimeout(1200);
      await act?.(page);
      await page.waitForTimeout(300);
      const clip = await seen(page, "panel").boundingBox();
      await page.screenshot({ path: path.join(folder, `${name}-${theme}.png`), clip });
      const places = await page.evaluate(({ x, y }: any) => {
        const inside = '[data-testid="workspace-new-tab-panel"]';
        return [...document.querySelectorAll<HTMLElement>(`${inside}, ${inside} [data-testid], ${inside} [dir]`)]
          .filter((own) => own.checkVisibility({ visibilityProperty: true }))
          .map((own) => {
            const box = own.getBoundingClientRect();
            const { fontSize, lineHeight, color } = getComputedStyle(own);
            const called = own.dataset.testid ?? `${JSON.stringify(own.textContent)} ${fontSize}/${lineHeight} ${color}`;
            return `${box.x - x},${box.y - y} ${box.width}x${box.height} ${called}`;
          });
      }, clip);
      await writeFile(path.join(folder, `${name}-${theme}.txt`), `${places.join("\n")}\n`);
      await context.close();
    }
  }
} finally {
  await browser.close();
  await world.dispose();
}
