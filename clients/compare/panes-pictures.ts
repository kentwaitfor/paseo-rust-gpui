// Divides a workspace of the original app into panes, drags tabs there, saves pictures and writes down where everything
// is. The Rust client has to look the same: see `panes-pictures.rs`. No window opens, and no provider starts.
//
//   node panes-pictures.ts <folder> [<name of a picture>...]

import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { places, withArchivedAgents } from "./archived-agents.ts";

const [folder, ...only] = process.argv.slice(2);
if (!folder) throw new Error("Usage: node panes-pictures.ts <folder> [<name>...]");
await mkdir(folder, { recursive: true });

const SIZE = { width: 1200, height: 800 };
/** What is in the panes is not compared here. */
const HIDE = `[data-testid="terminal-surface"], [data-testid="workspace-new-tab-panel"] { visibility: hidden !important; }
  [data-testid="terminal-surface"] *, [data-testid="workspace-new-tab-panel"] * { visibility: hidden !important; }`;

const seen = (page: any, name: string, at = 0) => page.getByTestId(name).filter({ visible: true }).nth(at);
const middle = async (own: any): Promise<[number, number]> => {
  const { x, y, width, height } = await own.boundingBox();
  return [x + width / 2, y + height / 2];
};
/** A new pane beside the first one or below it. */
const split = async (page: any, side: "right" | "down") => {
  await seen(page, "workspace-split-pane-menu").click();
  await seen(page, `workspace-split-pane-${side}`).click();
  await page.waitForTimeout(500);
};
/** Takes hold of the first tab and moves it to a part of what is in the last pane. */
const carry = async (page: any, to: [number, number]) => {
  await page.mouse.move(...(await middle(seen(page, "workspace-tabs-scroll").locator('[data-testid^="workspace-tab-terminal"]').first())));
  await page.mouse.down();
  await page.mouse.move(to[0] - 20, to[1], { steps: 5 });
  await page.mouse.move(...to, { steps: 5 });
};
const inPane = async (page: any, across: number, down: number): Promise<[number, number]> => {
  const panes = page.locator('[data-testid^="workspace-pane-"]').filter({ visible: true });
  const { x, y, width, height } = await panes.last().boundingBox();
  return [x + width * across, y + height * down];
};
const LOOKS: Record<string, (page: any) => Promise<unknown>> = {
  one: async () => {},
  menu: (page) => seen(page, "workspace-split-pane-menu").click(),
  beside: (page) => split(page, "right"),
  below: (page) => split(page, "down"),
  hovered: async (page) => {
    await split(page, "right");
    await seen(page, "workspace-maximize-pane").hover();
  },
  maximized: async (page) => {
    await split(page, "right");
    await seen(page, "workspace-maximize-pane").click();
  },
  "drag-right": async (page) => {
    await split(page, "right");
    await carry(page, await inPane(page, 0.9, 0.5));
  },
  "drag-middle": async (page) => {
    await split(page, "right");
    await carry(page, await inPane(page, 0.5, 0.55));
  },
  "drag-row": async (page) => {
    await split(page, "right");
    const [x, y] = await middle(seen(page, "workspace-tabs-row", 1).locator('[data-testid^="workspace-tab-"]').first());
    await carry(page, [x + 40, y]);
  },
  focus: async (page) => {
    await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
    await page.keyboard.press("Control+Shift+F");
    await seen(page, "workspace-exit-focus-mode").waitFor();
    await page.mouse.move(600, 700);
  },
};

await withArchivedAgents(async (client, open, { id, folder: cwd }) => {
  for (const name of ["Tests", "A name that is longer than its tab"]) {
    const made = await client.createTerminal(cwd, name, undefined, { workspaceId: id, command: "/bin/cat" });
    if (!made.terminal) throw new Error(`${name} did not open: ${made.error}`);
  }
  for (const [name, act] of Object.entries(LOOKS)) {
    if (only.length > 0 && !only.includes(name)) continue;
    for (const theme of ["light", "dark"]) {
      const page = await open({ theme, size: SIZE, archived: 0 });
      await page.addStyleTag({ content: HIDE });
      await page.mouse.move(600, 700);
      await seen(page, "workspace-tabs-row").waitFor();
      const place = async () => {
        const { x, y } = await seen(page, "workspace-tabs-row").boundingBox();
        return { x, y, width: SIZE.width - x, height: SIZE.height - y };
      };
      const before = await place();
      await act(page);
      // Only there, the panes get another place.
      const clip = name === "focus" ? await place() : before;
      await page.waitForTimeout(700);
      await page.screenshot({ path: path.join(folder, `${name}-${theme}.png`), clip });
      await writeFile(path.join(folder, `${name}-${theme}.txt`), await places(page, "body", clip));
      await page.context().close();
    }
  }
});
