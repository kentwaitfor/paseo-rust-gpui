// Selects and hovers over Markdown in the chat of the original 0.22.4, and saves pictures of it.
// Needs `npm ci` in parity. No window opens.
//
//   node markdown-actions.ts <folder> [--themes light]

import { mkdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { parseArgs } from "node:util";

import { withChats } from "./original-chat.ts";

const SAMPLES = path.join(import.meta.dirname, "../paseo-ui/tests/markdown");
const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: { themes: { type: "string", default: "light" } },
});
const folder = path.resolve(positionals[0]);
mkdirSync(folder, { recursive: true });

/** What to do in which sample. */
const ACTIONS: [string, string, (page: any, message: any) => Promise<void>][] = [
  ["text", "select", (page, message) => select(message, true)],
  ["text", "select-all", (page, message) => select(message)],
  ["lists", "select", (page, message) => select(message)],
  ["tables", "select", (page, message) => select(message)],
  ["quotes", "select", (page, message) => select(message)],
  ["code", "select", (page, message) => select(message)],
  ["pictures-in-lists", "select", (page, message) => select(message)],
  ["links", "hover", async (page, message) => {
    await message.getByText("the documentation").hover();
    await page.waitForTimeout(700);
  }],
  ["links", "hover-long", async (page, message) => {
    await message.getByText("a file", { exact: true }).hover();
    await page.waitForTimeout(700);
  }],
  ["links", "hover-address", async (page, message) => {
    await message.getByText("https://example.com/a/very").hover();
    await page.waitForTimeout(700);
  }],
  ["code", "hover", async (page, message) => {
    await message.getByText("export").first().hover();
    await page.waitForTimeout(700);
  }],
  ["code", "hover-button", async (page, message) => {
    await message.getByText("export").first().hover();
    await message.getByRole("button", { name: "Copy code" }).first().hover();
    await page.waitForTimeout(700);
  }],
  ["code", "copied", async (page, message) => {
    await message.getByText("export").first().hover();
    await message.getByRole("button", { name: "Copy code" }).first().click();
    await page.waitForTimeout(700);
  }],
  ["quotes", "hover-inner", async (page, message) => {
    await message.getByText("Another one inside").hover();
    await page.waitForTimeout(700);
  }],
];

const texts = Object.fromEntries(
  [...new Set(ACTIONS.map(([name]) => name))].map((name) => [name, readFileSync(path.join(SAMPLES, `${name}.md`), "utf8")]),
);
await withChats(texts, async (open) => {
  for (const theme of values.themes.split(",")) {
    await Promise.all(ACTIONS.map(async ([name, action, act]) => {
      const page = await open(name, { theme, size: { width: 1440, height: 3000 } });
      const text = page.getByTestId("assistant-message").filter({ visible: true }).first().locator(".enrm-text").first();
      const { x, y, width, height } = (await text.boundingBox())!;
      await act(page, text);
      const file = path.join(folder, `${name}-${action}-${theme}`);
      const clip = { x: x - 80, y: y - 80, width: width + 160, height: height + 160 };
      await page.screenshot({ path: `${file}-original.png`, clip, animations: "disabled" });
      console.log(path.basename(file));
      await page.close();
    }));
  }
});

/** Selects everything, or a part that starts and ends within lines. */
async function select(message: any, isPart = false) {
  await message.evaluate((element: HTMLElement, isPart: boolean) => {
    const walk = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
    const nodes: Text[] = [];
    while (walk.nextNode()) if (!walk.currentNode.parentElement!.closest("button")) nodes.push(walk.currentNode as Text);
    const range = document.createRange();
    const end = isPart ? nodes[8]! : nodes.at(-1)!;
    range.setStart(nodes[0]!, isPart ? 4 : 0);
    range.setEnd(end, isPart ? 3 : end.length);
    getSelection()!.removeAllRanges();
    getSelection()!.addRange(range);
  }, isPart);
}
