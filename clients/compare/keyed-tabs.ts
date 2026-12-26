// Drags tabs of the original app with the keyboard, in three panes and in a row that scrolls, and writes down where
// everything is after each key. `keyed_tabs.rs` does the same. No window opens, and no provider starts.
//
//   node keyed-tabs.ts <file>

import { writeFile } from "node:fs/promises";
import { withArchivedAgents } from "./archived-agents.ts";

const [file] = process.argv.slice(2);
if (!file) throw new Error("Usage: node keyed-tabs.ts <file>");
const R = "ArrowRight", L = "ArrowLeft", U = "ArrowUp", D = "ArrowDown";
/** The window gets another size. */
const RESIZE = "resize";
/** What the user presses, first with the focus on the tab at this place among all. */
const STORIES: { size: [number, number]; panes: boolean; tab: number; keys: string[] }[] = [
  { size: [1200, 800], panes: false, tab: 1, keys: ["Space", R, R, L, L, L, D, U, D, D, R, R, "Escape"] },
  { size: [1200, 800], panes: false, tab: 1, keys: ["Enter", "a", "Escape"] },
  { size: [1200, 800], panes: false, tab: 0, keys: ["Space", R, R, "Tab"] },
  { size: [1200, 800], panes: false, tab: 2, keys: ["Enter", L, L, "Tab"] },
  { size: [1200, 800], panes: false, tab: 1, keys: ["Space", R, RESIZE] },
  // It selects the tab, whose terminal gets the keys from then on.
  { size: [1200, 800], panes: false, tab: 1, keys: ["Space", L, "Space", R, "Escape", "Tab", RESIZE] },
  // Here it is a field that gets them.
  { size: [1200, 800], panes: true, tab: 3, keys: ["Enter", L, "Enter", L, L, "Tab"] },
  { size: [1200, 800], panes: true, tab: 1, keys: ["Space", R, R, R, R, R, L, D, D, D, L, L, U, U, R, D, R, "Escape"] },
  { size: [1200, 800], panes: true, tab: 0, keys: ["Space", D, D, D, R, U, U, U, L, L, L, "Escape"] },
  { size: [1200, 800], panes: true, tab: 0, keys: ["Space", R, R, R, "Tab"] },
  { size: [1200, 800], panes: true, tab: 0, keys: ["Space", D, "Tab"] },
  { size: [1200, 800], panes: true, tab: 1, keys: ["Space", R, R, R, R, D, "Tab"] },
  { size: [1200, 800], panes: true, tab: 3, keys: ["Enter", L, L, D, L, D, R, "Tab"] },
  { size: [1200, 800], panes: true, tab: 4, keys: ["Enter", U, U, L, L, U, R, "Tab"] },
  { size: [780, 800], panes: true, tab: 0, keys: ["Space", R, R, R, R, R, L, L, L, L, L, "Escape"] },
  { size: [780, 800], panes: true, tab: 1, keys: ["Space", R, R, R, D, U, "Tab"] },
];

const seen = (page: any, name: string, at = 0) => page.getByTestId(name).filter({ visible: true }).nth(at);
/** Where everything is now, in points of the window. */
const look = (page: any) =>
  page.evaluate(() => {
    const spot = (own: Element) => {
      const { left, top, width, height } = own.getBoundingClientRect();
      return [left, top, width, height];
    };
    const isSeen = (own: Element) => own.getClientRects().length > 0;
    const all = (what: string, within: ParentNode = document) => [...within.querySelectorAll(what)].filter(isSeen);
    const idOf = (own: any) => own?.dataset?.testid ?? null;
    const panes = all('[data-testid^="workspace-pane-"]').map((pane) => {
      const row = all('[data-testid="workspace-tabs-row"]', pane)[0]!;
      const scroll = all('[data-testid="workspace-tabs-scroll"]', row)[0]!;
      const tabs = all('[aria-roledescription="sortable"]', row).map((tab) => {
        // What dnd-kit measures is around it.
        let around: Element = tab;
        while (!(around as HTMLElement).style.zIndex) around = around.parentElement!;
        return { id: idOf(tab), selected: tab.getAttribute("aria-selected") === "true", spot: spot(around) };
      });
      const lines = all("*", row).filter((own) => getComputedStyle(own).zIndex === "10" && spot(own)[2]! < 5);
      return {
        id: idOf(pane),
        tabs,
        row: spot(row),
        scroll: { spot: spot(scroll), at: scroll.scrollLeft, most: scroll.scrollWidth - scroll.clientWidth },
        mark: lines.length ? spot(lines[0]!) : null,
        whole: spot(pane),
      };
    });
    const ghost = document.querySelector('[data-testid="workspace-tab-drag-ghost"]');
    return {
      panes,
      ghost: ghost && spot(ghost),
      focus: idOf(document.activeElement),
          };
  });

/** The tabs are `a`, `b` … in the order in which they come first, those that are new `D` …, and the panes have numbers. */
const plain = (keys: string[], looks: any[]) => {
  const names = new Map<string, string>();
  const nameOf = (id: string | null) => {
    if (!id?.startsWith("workspace-tab-")) return null;
    const first = id.startsWith("workspace-tab-terminal") ? 97 : 65;
    if (!names.has(id)) names.set(id, String.fromCharCode(first + names.size));
    return names.get(id)!;
  };
  const steps = looks.map(({ panes, ghost, focus }, at) => {
    const places = panes.map(({ tabs, row, scroll, mark, whole }: any) => {
      const [left, top, width, height] = whole;
      const below = row[1] + row[3];
      return {
        tabs: tabs.map(({ id, selected, spot }: any) => ({ name: nameOf(id), selected, spot })),
        content: [left, below, width, top + height - below],
        row: [scroll.spot[0], scroll.spot[2], scroll.at, scroll.most],
        mark: mark && mark[0] + mark[2] / 2,
      };
    });
    return { key: keys[at - 1] ?? null, ghost, focus: nameOf(focus), panes: places };
  });
  return steps;
};

const stories: unknown[] = [];
await withArchivedAgents(async (client, open, { id, folder: cwd }) => {
  for (let count = 0; count < 3; count++) {
    const made = await client.createTerminal(cwd, "cat", undefined, { workspaceId: id, command: "/bin/cat" });
    if (!made.terminal) throw new Error(`It did not open: ${made.error}`);
  }
  for (const { size, panes, tab, keys } of STORIES) {
    const page = await open({ theme: "light", size: { width: 1200, height: 800 }, archived: 0 });
    if (panes) {
      for (const side of ["right", "down"]) {
        const last = (await page.getByTestId("workspace-split-pane-menu").filter({ visible: true }).count()) - 1;
        await seen(page, "workspace-split-pane-menu", last).click();
        await seen(page, `workspace-split-pane-${side}`).click();
        await page.waitForTimeout(500);
      }
    }
    await page.setViewportSize({ width: size[0], height: size[1] });
    await page.waitForTimeout(500);
    await page.locator('[aria-roledescription="sortable"][data-testid^="workspace-tab-"]').filter({ visible: true }).nth(tab).focus();
    const looks = [await look(page)];
    for (const key of keys) {
      if (key === RESIZE) await page.setViewportSize({ width: size[0] - 10, height: size[1] });
      else await page.keyboard.press(key);
      await page.waitForTimeout(600);
      looks.push(await look(page));
    }
    stories.push(plain(keys, looks));
    await page.context().close();
  }
});
await writeFile(file, `[\n${stories.map((story) => JSON.stringify(story)).join(",\n")}\n]\n`);
