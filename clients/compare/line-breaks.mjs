// Records where Chromium breaks lines, for `paseo-content/tests/original-breaks.jsonl`. Each line is a text and the places,
// in bytes of UTF-8, before which a new line starts if there is no room at all. Needs `npm ci` in parity.
//
//   node line-breaks.mjs [seed] [count]

import { writeFileSync } from "node:fs";
import { createRequire } from "node:module";

const require = createRequire(new URL("../../parity/package.json", import.meta.url));
const { chromium } = require("playwright");
const PIECES = [
  ..."abZ17   -?!.,()[]{}<>/\\|&%$#@*+=~^_`'\":;éß日本語。、「」ーぁ한글—–…“”‘’\u00a0ア",
  ..."Жα•→€£°²½×·§№！（）：\u2011\u200b«»",
  "😀",
  "👍🏽",
  "👩‍💻",
];

let seed = Number(process.argv[2] ?? 1);
function random(below) {
  seed = (seed + 0x6d2b79f5) | 0;
  let value = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  value = (value + Math.imul(value ^ (value >>> 7), 61 | value)) ^ value;
  return Math.floor((((value ^ (value >>> 14)) >>> 0) / 2 ** 32) * below);
}

const texts = Array.from({ length: Number(process.argv[3] ?? 1500) }, () =>
  Array.from({ length: 2 + random(14) }, () => PIECES[random(PIECES.length)])
    .join("")
    .trim()
    .replace(/ +/g, " "),
).filter((text) => text !== "");

const browser = await chromium.launch();
const page = await browser.newPage();
await page.setContent("<style>div { width: 0; font: 15px sans-serif; line-height: 40px }</style>");
const found = await page.evaluate((texts) => {
  const range = document.createRange();
  const nodes = texts.map((text) => {
    const line = document.body.appendChild(document.createElement("div"));
    return line.appendChild(document.createTextNode(text));
  });
  return nodes.map((node) => {
    const places = [];
    let last;
    for (let at = 0; at < node.length; at++) {
      const isSecondHalf = (node.data.charCodeAt(at) & 0xfc00) === 0xdc00;
      if (isSecondHalf || node.data[at] === " ") continue;
      range.setStart(node, at);
      range.setEnd(node, at + 1);
      const rects = range.getClientRects();
      if (rects.length === 0) continue;
      const line = Math.round(rects[rects.length - 1].y / 40);
      if (line > last) places.push(at);
      last = line;
    }
    return places;
  });
}, texts);
await browser.close();
const lines = texts.map((text, at) =>
  JSON.stringify([text, found[at].map((place) => Buffer.byteLength(text.slice(0, place)))]),
);
const file = new URL("../paseo-content/tests/original-breaks.jsonl", import.meta.url);
writeFileSync(file, `${lines.join("\n")}\n`);
