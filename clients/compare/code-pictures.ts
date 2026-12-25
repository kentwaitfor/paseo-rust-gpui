// Shows what tool calls read, wrote and changed in the chat of the original 0.22.4, and saves where the parts of each
// are and pictures of it, also with something selected. The example `code` of paseo-ui draws the same, and `markdown-compare.mjs` compares them. Needs `npm ci` in parity. No window opens.
//
//   node code-pictures.ts <folder for the pictures> [--themes light,dark] [--only read-rust]

import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { parseArgs } from "node:util";

import { type Call, withChats } from "./original-chat.ts";

/** How much of a wide text to show. */
const WIDTH = 760;
/** From where to where the mouse selects something for a second picture, from the corner of the first line. */
const SELECTED = [[60, 9], [150, 80]];

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: { themes: { type: "string", default: "light,dark" }, only: { type: "string" } },
});
const folder = path.resolve(positionals[0]);
mkdirSync(folder, { recursive: true });
const all: Record<string, Call> = JSON.parse(readFileSync(path.join(import.meta.dirname, "../paseo-ui/tests/calls.json"), "utf8"));
const calls = Object.fromEntries(Object.entries(all).filter(([name]) => !values.only || values.only.split(",").includes(name)));

await withChats(calls, async (open) => {
  for (const theme of values.themes.split(",")) {
    await Promise.all(Object.keys(calls).map(async (name) => {
      const page = await open(name, { theme, size: { width: 1440, height: 1200 } });
      const call = page.getByTestId("tool-call-badge").filter({ visible: true }).first();
      await call.getByRole("button").first().click();
      const code = call.locator("[data-pmono]").first();
      await code.waitFor();
      await page.mouse.move(0, 0);
      await page.waitForTimeout(1000);
      // All of it, though the details show only a part.
      await code.evaluate((element: HTMLElement) => {
        for (let at = element.parentElement; at; at = at.parentElement) {
          if (/auto|scroll|hidden/.test(getComputedStyle(at).overflow)) at.style.overflow = "visible";
          at.style.maxHeight = "none";
        }
      });
      const { area, lines } = await code.evaluate(places);
      const file = path.join(folder, `${name}-${theme}`);
      const clip = { ...area, width: Math.min(area.width, WIDTH) };
      const save = async (file: string) => {
        await page.screenshot({ path: `${file}-original.png`, clip, animations: "disabled" });
        writeFileSync(`${file}.json`, JSON.stringify({ width: area.width, height: area.height, lines }));
      };
      await save(file);
      const [from, to] = SELECTED.map(([x, y]) => [area.x + x!, area.y + y!] as const);
      await page.mouse.move(...from!);
      await page.mouse.down();
      await page.mouse.move(...to!, { steps: 4 });
      await page.mouse.up();
      await save(`${file}-selected`);
      console.log(path.basename(file), area.width, area.height);
      await page.close();
    }));
  }
});

/** Runs in the page: where all lines are, and where each piece of text in them is. */
function places(element: HTMLElement) {
  const round = (value: number) => Math.round(value * 100) / 100;
  const first = element.firstElementChild!.getBoundingClientRect();
  const last = element.lastElementChild!.getBoundingClientRect();
  const lines: unknown[] = [];
  const walk = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
  while (walk.nextNode()) {
    const node = walk.currentNode;
    // Numbers of lines.
    if (getComputedStyle(node.parentElement!).userSelect === "none") continue;
    // Spaces at the start may be a piece of their own, and don't matter.
    const start = node.nodeValue!.search(/\S/);
    if (start < 0) continue;
    const range = document.createRange();
    range.selectNode(node);
    range.setStart(node, start);
    const { x, y, width, height } = range.getBoundingClientRect();
    lines.push({ text: node.nodeValue!.slice(start), box: [x - first.x, y - first.y, width, height].map(round) });
  }
  return { area: { x: first.x, y: first.y, width: first.width, height: last.bottom - first.y }, lines };
}
