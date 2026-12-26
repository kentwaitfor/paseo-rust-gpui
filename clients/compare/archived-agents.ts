// A workspace in Paseo's web app with agents that were archived. Needs `npm ci` in parity. No window opens, and no
// provider starts.

import { execFileSync } from "node:child_process";
import { originalDaemon } from "../../parity/src/daemon.ts";
import { withoutProviders } from "../../parity/src/programs.ts";
import { World } from "../../parity/src/world.ts";
import { FONTS, openBrowser, prepare, resize } from "./original-chat.ts";

/** How many minutes ago each agent was archived. The examples of the views have the same. */
const ARCHIVED = {
  "Fix the login": 5,
  "A title that is so long that it has no room beside the time when it was archived": 3 * 60,
  "": 2 * 24 * 60,
  "The fourth": 20 * 24 * 60,
  "The fifth": 21 * 24 * 60,
  "The sixth": 22 * 24 * 60,
};

export interface Look {
  theme: string;
  size: { width: number; height: number };
  /** How many of the agents there are. */
  archived: number;
}

/** Calls `use` with a client of the daemon, with a function that opens the workspace on a page of its own, and with that
 * workspace. */
export async function withArchivedAgents(
  use: (client: any, open: (look: Look) => Promise<any>, workspace: { id: string; folder: string }) => Promise<void>,
): Promise<void> {
  const env = { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") };
  const world = await World.create(originalDaemon(), "archived", env);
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
      const place = (own: any) => ids.indexOf(own?.id);
      return JSON.stringify(JSON.parse(text), (_, own) => {
        if (Array.isArray(own)) return own.filter((one) => place(one?.value) < count);
        if (place(own) < 0) return own;
        const [title, minutes] = entries[place(own)]!;
        return { ...own, title, archivedAt: new Date(now - minutes * 60_000).toISOString() };
      });
    };
    const endpoint = `127.0.0.1:${world.daemon.port}`;
    await use(client, async ({ theme, size, archived }) => {
      const context = await browser.newContext({ viewport: null, locale: "en-US" });
      await context.addInitScript(prepare, { endpoint, theme, fonts: FONTS });
      const page = await context.newPage();
      await page.routeWebSocket(/./, (own: any) => {
        const server = own.connectToServer();
        own.onMessage((text: any) => server.send(text));
        server.onMessage((text: any) => own.send(typeof text === "string" ? madeUp(text, archived) : text));
      });
      await resize(page, size);
      await page.goto(`http://${endpoint}/h/srv_parity/workspace/${workspace!.id}`);
      await page.getByTestId("workspace-tabs-row").filter({ visible: true }).first().waitFor();
      await page.waitForTimeout(1500);
      return page;
    }, { id: workspace!.id, folder: world.repo });
  } finally {
    await browser.close();
    await world.dispose();
  }
}

/** Where everything in these elements is, from the corner of `clip` on. */
export const places = (page: any, inside: string, clip: { x: number; y: number }): Promise<string> =>
  page.evaluate(({ inside, clip }: any) =>
    [...document.querySelectorAll<HTMLElement>(`${inside}, ${inside} [data-testid], ${inside} [dir]`)]
      .filter((own) => own.checkVisibility({ visibilityProperty: true }))
      .map((own) => {
        const box = own.getBoundingClientRect();
        const { fontSize, lineHeight, color } = getComputedStyle(own);
        const called = own.dataset.testid ?? `${JSON.stringify(own.textContent)} ${fontSize}/${lineHeight} ${color}`;
        return `${box.x - clip.x},${box.y - clip.y} ${box.width}x${box.height} ${called}\n`;
      })
      .join(""), { inside, clip });
