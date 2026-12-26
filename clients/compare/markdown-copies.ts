// Selects random parts of random texts in the chat of the original 0.22.4, and saves what it copies.
// Needs `npm ci` in parity. No window opens.
//
//   node markdown-copies.ts <file> [--seed 1] [--texts 24] [--selections 40] [--port 47640]

import { writeFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { withChats } from "./original-chat.ts";

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    seed: { type: "string", default: "1" },
    texts: { type: "string", default: "24" },
    selections: { type: "string", default: "40" },
    port: { type: "string", default: "47640" },
  },
});
const random = numbers(Number(values.seed));
const below = (count: number) => Math.floor(random() * count);
const pick = <T>(of: readonly T[]) => of[below(of.length)]!;

const WORDS = ["one", "two words", "a | b", "x_y_z", "1. not a list", "# no title", "*", "<tag>", "&amp;", "日本語", "😀", "end.", "`tick`", "[brackets]", "- dash", "a\\*b"];
const INLINE: (() => string)[] = [
  () => pick(WORDS),
  () => pick(WORDS),
  () => `**${plain()}**`,
  () => `*${plain()}*`,
  () => `***${plain()}***`,
  () => `~~${plain()}~~`,
  () => `\`${pick(["code", "a b", " padded ", "x | y", "a.b()"])}\``,
  () => `[${plain()}](https://example.com/${below(9)})`,
  () => `[${plain()}](https://example.com/${below(9)} "A title")`,
  () => `[**${plain()}** and \`code\`](src/main.rs)`,
  () => "https://example.com/found",
  () => "src/found.rs:12",
  () => `$${pick(["a", "a^2 + b", "x_y"])}$`,
  () => `$${pick(["a", "a^2 + b", "x_y"])}$`,
  () => "[blocked](javascript:alert(1))",
];
const plain = () => pick(["one", "two words", "three more words", "日本語"]);
const line = () => Array.from({ length: 1 + below(4) }, () => pick(INLINE)()).join(pick([" ", " ", ", "]));
const indent = (text: string, by: string) => text.replace(/\n(?=.)/g, `\n${by}`);
const code = () => `\`\`\`${pick(["", "ts", "rust ignore", "python"])}\n${pick(["let a = 1;\n  b();\n\nc", "one line", "x = `y`\n\n", "    indented\n\ttab"])}\n\`\`\``;
const list = (depth: number): string => {
  const isNumbered = random() < 0.4;
  const start = below(12);
  const gap = pick(["\n", "\n", "\n\n"]);
  return Array.from({ length: 1 + below(4) }, (_, at) => {
    const mark = isNumbered ? `${start + at}. ` : pick(["- ", "- ", "- ", "- [ ] ", "- [x] "]);
    const more = depth < 3 && random() < 0.35 ? `\n${random() < 0.7 ? list(depth + 1) : `\n${block(depth + 1)}`}` : "";
    return `${mark}${indent(line() + more, isNumbered ? "   ".padEnd(mark.length) : "  ")}`;
  }).join(gap);
};
const cells = () => Array.from({ length: 3 }, () => (random() < 0.15 ? "" : line().replaceAll("|", "\\|"))).join(" | ");
const BLOCKS: ((depth: number) => string)[] = [
  () => line(),
  () => `${line()}\n${line()}`,
  () => `${"#".repeat(1 + below(6))} ${line()}`,
  (depth) => list(depth),
  (depth) => list(depth),
  (depth) => block(depth + 1).concat("\n\n", block(depth + 1)).replace(/^/gm, "> "),
  (depth) => `[!${pick(["NOTE", "WARNING"])}]\n${block(depth + 1)}`.replace(/^/gm, "> "),
  () => code(),
  () => "$$\n\\frac{1}{2}\n$$",
  () => "---",
  () => `| a | ${line().replaceAll("|", "\\|")} | c |\n|---|:-:|--:|\n${Array.from({ length: 1 + below(3) }, () => `| ${cells()} |`).join("\n")}`,
];
const block = (depth: number): string => (depth > 2 ? line() : pick(BLOCKS)(depth));

const texts = Object.fromEntries(
  Array.from({ length: Number(values.texts) }, (_, at) => [`text ${at}`, Array.from({ length: 3 + below(4) }, () => block(0)).concat("The end").join("\n\n")]),
);
const found: string[] = [];
await withChats(texts, async (open) => {
  await Promise.all(Object.entries(texts).map(async ([name, source]) => {
    const page = await open(name, { theme: "light", size: { width: 1440, height: 4000 } });
    const message = page.getByTestId("assistant-message").filter({ visible: true }).first();
    const seed = below(2 ** 31);
    const copies = await message.evaluate(copyParts, { seed, count: Number(values.selections), numbers: numbers.toString() });
    found.push(JSON.stringify({ source, ...copies }));
    await page.close();
  }));
}, Number(values.port));
writeFileSync(positionals[0], `${found.sort().join("\n")}\n`);
console.log(`${found.length} texts`);

/** Mulberry32. */
function numbers(seed: number) {
  return () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let mixed = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;
    return ((mixed ^ (mixed >>> 14)) >>> 0) / 2 ** 32;
  };
}

/**
 * Runs in the page. A place is how many UTF-16 units of the text come before it, and whether it is at the end of what is
 * before it or at the start of what follows.
 */
function copyParts(message: HTMLElement, { seed, count, numbers }: { seed: number; count: number; numbers: string }) {
  const random = new Function(`return ${numbers}`)()(seed) as () => number;
  const below = (count: number) => Math.floor(random() * count);
  const walk = document.createTreeWalker(message, NodeFilter.SHOW_TEXT);
  const nodes: { node: Text; start: number }[] = [];
  let said = "";
  while (walk.nextNode()) {
    const node = walk.currentNode as Text;
    if (node.data === "" || node.parentElement!.closest("button, .katex")) continue;
    nodes.push({ node, start: said.length });
    said += node.data;
  }
  const place = () => {
    const at = below(nodes.length);
    const { node, start } = nodes[at]!;
    const kind = below(4);
    let offset = kind === 0 ? 0 : kind === 1 ? node.length : below(node.length + 1);
    if ((node.data.charCodeAt(offset) & 0xfc00) === 0xdc00) offset--;
    return { at, node, offset, spot: [start + offset, offset === node.length ? "end" : "start"] };
  };
  const copy = (range: Range) => {
    const selection = getSelection()!;
    selection.removeAllRanges();
    selection.addRange(range);
    const clipboardData = new DataTransfer();
    const event = new ClipboardEvent("copy", { clipboardData, bubbles: true, cancelable: true });
    const from = range.startContainer instanceof Element ? range.startContainer : range.startContainer.parentElement!;
    from.dispatchEvent(event);
    return { copied: event.defaultPrevented ? clipboardData.getData("text/plain") : null, plain: selection.toString() };
  };
  const copies = Array.from({ length: count }, () => {
    let [from, to] = [place(), place()];
    if (from.at > to.at || (from.at === to.at && from.offset > to.offset)) [from, to] = [to, from];
    const range = document.createRange();
    range.setStart(from.node, from.offset);
    range.setEnd(to.node, to.offset);
    return { from: from.spot, to: to.spot, ...copy(range) };
  });
  return { said, copies };
}
