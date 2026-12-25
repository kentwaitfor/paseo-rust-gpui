// Shows Markdown in the chat of the original 0.22.4, and saves a picture of each text and where its parts are.
// Needs `npm ci` in parity. No window opens.
//
//   node markdown-pictures.ts <folder for the pictures> [--themes light,dark] [--sizes wide,phone] [--only text]

import { mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { parseArgs } from "node:util";

import { withChats } from "./original-chat.ts";

const SAMPLES = path.join(import.meta.dirname, "../paseo-ui/tests/markdown");
const SIZES = { wide: { width: 1440, height: 4800 }, phone: { width: 390, height: 4800 } };

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    themes: { type: "string", default: "light,dark" },
    sizes: { type: "string", default: "wide,phone" },
    only: { type: "string" },
  },
});
const folder = path.resolve(positionals[0]);
mkdirSync(folder, { recursive: true });
const names = readdirSync(SAMPLES)
  .map((name) => name.replace(/\.md$/, ""))
  .filter((name) => !values.only || values.only.split(",").includes(name));
const texts = Object.fromEntries(names.map((name) => [name, readFileSync(path.join(SAMPLES, `${name}.md`), "utf8")]));

await withChats(texts, async (open) => {
  for (const size of values.sizes.split(",") as (keyof typeof SIZES)[]) {
    for (const theme of values.themes.split(",")) {
      // At once, because each takes a moment to come to rest.
      await Promise.all(names.map(async (name) => {
        const page = await open(name, { theme, size: SIZES[size] });
        // The app tries four times to get a picture that is missing.
        if (name.startsWith("pictures")) await page.waitForTimeout(9000);
        const text = page.getByTestId("assistant-message").filter({ visible: true }).first().locator(".enrm-text").first();
        const { x, y, width, height } = (await text.boundingBox())!;
        const file = path.join(folder, `${name}-${size}-${theme}`);
        await page.screenshot({ path: `${file}-original.png`, clip: { x, y, width, height }, animations: "disabled" });
        const parts = await text.evaluate(places);
        writeFileSync(`${file}.json`, JSON.stringify({ name, size, theme, width, height, ...parts }));
        if (theme === values.themes.split(",")[0]) writeFileSync(`${file}.html`, await text.evaluate((element: HTMLElement) => element.outerHTML));
        console.log(path.basename(file), width, height);
        await page.close();
      }));
    }
  }
});

/** Runs in the page: where each line of each text and each box is. */
function places(element: HTMLElement) {
  const from = element.getBoundingClientRect();
  const round = (value: number) => Math.round(value * 100) / 100;
  const place = ({ x, y, width, height }: DOMRect) => [x - from.x, y - from.y, width, height].map(round);
  const lines: unknown[] = [];
  const boxes: unknown[] = [];
  const walk = document.createTreeWalker(element, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT);
  while (walk.nextNode()) {
    const node = walk.currentNode;
    if (node instanceof Element) {
      if (!node.closest(".katex, svg") || node.matches(".katex, svg")) boxes.push([node.tagName.toLowerCase(), ...[...node.getClientRects()].map(place)]);
      continue;
    }
    if (node.parentElement!.closest(".katex")) continue;
    const text = node.nodeValue!;
    const range = document.createRange();
    let line: { text: string; box: number[] } | undefined;
    for (let at = 0; at < text.length; at++) {
      if ((text.charCodeAt(at) & 0xfc00) === 0xdc00) continue;
      range.setStart(node, at);
      range.setEnd(node, at + ((text.charCodeAt(at) & 0xfc00) === 0xd800 ? 2 : 1));
      const [rect] = [...range.getClientRects()].slice(-1);
      if (!rect) continue;
      const [x, y, width, height] = place(rect) as [number, number, number, number];
      if (line && Math.abs(line.box[1]! - y) < 2 && x >= line.box[0]!) {
        line.text += range.toString();
        line.box[2] = round(x + width - line.box[0]!);
      } else if (range.toString().trim() !== "") {
        line = { text: range.toString(), box: [x, y, width, height] };
        lines.push(line);
      }
    }
  }
  return { lines, boxes };
}
