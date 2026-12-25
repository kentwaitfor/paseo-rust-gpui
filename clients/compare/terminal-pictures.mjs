// Draws the same screens with xterm.js, set up as in Paseo's app, and with paseo-terminal-view, and
// says how much they differ. Needs `npm ci` in parity. No window opens.
//
//   node terminal-pictures.mjs <folder of @xterm/addon-webgl 0.20.0-beta.329> <folder for the pictures>

import { spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";

const [webgl, folder] = process.argv.slice(2).map((name) => path.resolve(name));
const require = createRequire(new URL("../../parity/package.json", import.meta.url));
const { chromium } = require("playwright");
const themes = JSON.parse(readFileSync(new URL("../paseo-ui/tests/original-themes.json", import.meta.url)));
const E = "\x1b[";
const FONT = "Liberation Mono";

const styles = ["", "1", "2", "3", "7", "8", "9", "53", "1;3", "2;7", "9;53"];
const lines = ["4", "4:2", "4:3", "4:4", "4:5", "4;58;5;1", "4:3;58;2;255;0;0", "4;2;35", "4:2;1;34", "4;7"];
const range = (from, to) => Array.from({ length: to - from + 1 }, (_, at) => String.fromCodePoint(from + at));
const rows = (all) => all.join("").match(/.{1,64}/gsu).join("\r\n");
const screens = {
  colors: [
    ...[30, 40, 90, 100].map((first) => range(0, 7).map((_, at) => `${E}${first + at}m Abg ${E}0m`).join("")),
    range(0, 7).map((_, at) => `${E}1;${30 + at}m Abg ${E}0m`).join(""),
    range(0, 63).map((_, at) => `${E}48;5;${16 + at * 3}m `).join("") + `${E}0m`,
    range(0, 63).map((_, at) => `${E}38;5;${16 + at * 3}mx`).join("") + `${E}0m`,
    range(0, 63).map((_, at) => `${E}48;2;${at * 4};80;${255 - at * 4}m-`).join("") + `${E}0m`,
  ].join("\r\n"),
  styles: [...styles, ...lines].map((style) => `${E}${style}mThe quick gypsy ${E}42m_jumps|${E}0m over`).join("\r\n"),
  lines: rows(range(0x2500, 0x259f)) + "\r\n" + ["╭──┬──╮", "│▒▒│░░│", "├──┼──┤", "│▓▓│██│", "╰──┴──╯", "╔══╦══╗", "║▀▀║▄▄║", "╚══╩══╝"].join("\r\n"),
  symbols: rows(range(0x2800, 0x28ff)) + "\r\n" + rows(range(0x1fb00, 0x1fbaf).filter((one) => one !== "\u{1fb93}")) + "\r\n" + range(0xe0b0, 0xe0bf).join(" "),
  letters: ["abcdefghijklmnopqrstuvwxyz ABCDEFGHIJKLMNOPQRSTUVWXYZ", "0123456789 !\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~", "éàüñçßøåæ e\u0301 a\u0308 ﬁ → ← ✓ ✗ … € £", "中文 日本語 한국어 全角", "😀 👍🏽 ❤️ 🇩🇪 👨‍👩‍👧", "① ⑳ ⏺ ⟶ ⟹ ㉈ ∰ ℻ ‱ ⸺ ⏩", `${E}1mbold ${E}3mboth${E}0m ${E}3mitalic`].join("\r\n"),
};
const cursors = { bar: "abc\r\ndef", block: `${E}2 qabc\r\ndef${E}2D`, line: `${E}4 qabc\r\ndef${E}2D`, wide: `${E}2 q中文${E}4D`, away: `${E}2 qabc${E}2D` };
const pictures = [
  ...Object.entries(screens).map(([name, text]) => ({ name, text, cols: 64, rows: 24, hidden: true })),
  ...Object.entries(cursors).map(([name, text]) => ({ name: `cursor-${name}`, text, cols: 12, rows: 3, focused: name !== "away" })),
  { name: "selection", text: screens.styles.replaceAll("over", "─█中"), cols: 64, rows: 24, hidden: true, selection: [4, 1, 64 * 17 + 30], focused: true },
];

mkdirSync(folder, { recursive: true });
// Playwright could set the scale of a page, but then xterm.js would measure its canvas wrongly.
const open = (scale) => chromium.launch({ args: ["--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader", `--force-device-scale-factor=${scale}`, "--window-size=700,600"] });
const browser = await open(1);
const drawn = [];
try {
  for (const [scale, theme] of [[1, "Dark"], [2, "Light"]]) {
    const scaled = await open(scale);
    const page = await scaled.newPage({ viewport: null });
    await page.setContent("<body style='margin:0'><div id=at></div>");
    const at = path.dirname(require.resolve("@xterm/xterm/package.json"));
    await page.addStyleTag({ path: path.join(at, "css/xterm.css") });
    for (const file of [path.join(at, "lib/xterm.js"), require.resolve("@xterm/addon-unicode-graphemes"), path.join(webgl, "lib/addon-webgl.js")]) await page.addScriptTag({ path: file });
    for (const picture of pictures) {
      const { terminal: colors } = themes.themes?.[theme]?.colors ?? themes[theme].colors;
      const screen = await page.evaluate(draw, { ...picture, colors, font: FONT, fontSize: 13 });
      const name = `${picture.name}-${scale}`;
      const { width, height } = screen;
      await page.screenshot({ path: path.join(folder, `${name}-original.png`), clip: { x: 0, y: 0, width, height } });
      drawn.push({ font: FONT, fontSize: 13, focused: false, ...picture, name, scale, colors, ...screen });
    }
    await scaled.close();
  }
  writeFileSync(path.join(folder, "screens.json"), JSON.stringify(drawn));
  const example = ["run", "-q", "-p", "paseo-terminal-view", "--example", "terminal-pictures", "--", folder];
  const { status } = spawnSync("cargo", example, { cwd: path.join(import.meta.dirname, ".."), stdio: "inherit" });
  if (status !== 0) throw new Error("The Rust side failed.");
  const page = await browser.newPage();
  for (const { name, cell, cols, rows } of drawn) {
    const [original, ours] = ["original", "ours"].map((which) => `data:image/png;base64,${readFileSync(path.join(folder, `${name}-${which}.png`)).toString("base64")}`);
    const { size, off, worst, cells, image } = await page.evaluate(differ, { original, ours, cell, cols, rows });
    writeFileSync(path.join(folder, `${name}-differs.png`), Buffer.from(image, "base64"));
    console.log(name.padEnd(18), size, `mean difference ${off.toFixed(2)} of 255,`, `${cells} cells differ clearly, worst ${worst}`);
  }
} finally {
  await browser.close();
}

/** Runs in the page: draws one screen and tells what is in its cells. */
async function draw({ text, cols, rows, colors, font, fontSize, hidden, focused, selection }) {
  globalThis.terminal?.dispose();
  const options = { cursorBlink: false, cursorStyle: "bar", fontFamily: font, fontSize, lineHeight: 1, minimumContrastRatio: 1, rescaleOverlappingGlyphs: true, theme: colors, scrollback: 0, allowProposedApi: true };
  const terminal = (globalThis.terminal = new Terminal({ cols, rows, ...options }));
  terminal.open(document.getElementById("at"));
  terminal.loadAddon(new UnicodeGraphemesAddon.UnicodeGraphemesAddon());
  terminal.loadAddon(new WebglAddon.WebglAddon({ preserveDrawingBuffer: true }));
  if (hidden) terminal.write("\x1b[?25l");
  await new Promise((done) => terminal.write(text, done));
  if (focused === undefined || focused) terminal.focus();
  else {
    terminal.focus();
    terminal.blur();
  }
  if (selection) terminal.select(...selection);
  await new Promise((done) => setTimeout(done, 250));
  const core = terminal._core;
  const { device } = core._renderService.dimensions;
  const color = (is, value) => (is === "rgb" ? { rgb: value } : is === "palette" ? { palette: value } : null);
  const kind = (cell, side) => (cell[`is${side}RGB`]() ? "rgb" : cell[`is${side}Palette`]() ? "palette" : "default");
  const lines = [];
  for (let y = 0; y < rows; y++) {
    const line = core.buffer.lines.get(y);
    const cells = [];
    for (let x = 0; x < cols; x++) {
      const cell = line.loadCell(x, new core._renderService._renderer.value._workCell.constructor());
      cells.push({
        text: cell.getChars(), width: cell.getWidth(),
        fg: color(kind(cell, "Fg"), cell.getFgColor()), bg: color(kind(cell, "Bg"), cell.getBgColor()),
        line: cell.isUnderline() ? cell.extended.underlineStyle || 1 : 0,
        lineColor: cell.isUnderline() && !cell.isUnderlineColorDefault() ? color(cell.isUnderlineColorRGB() ? "rgb" : "palette", cell.getUnderlineColor()) : null,
        flags: ["Bold", "Dim", "Italic", "Inverse", "Invisible", "Strikethrough", "Overline"].filter((name) => cell[`is${name}`]()),
      });
    }
    lines.push(cells);
  }
  const { cursorX, cursorY } = terminal.buffer.active;
  const shape = core.coreService.decPrivateModes.cursorStyle ?? null;
  const scale = devicePixelRatio;
  return { lines, cursor: hidden ? null : { x: cursorX, y: cursorY, shape }, cell: [device.cell.width, device.cell.height], width: (cols * device.cell.width) / scale, height: (rows * device.cell.height) / scale };
}

/** Runs in the page: compares two pictures. */
async function differ({ original, ours, cell, cols, rows }) {
  const [one, other] = await Promise.all([original, ours].map(async (url) => createImageBitmap(await (await fetch(url)).blob())));
  const canvas = new OffscreenCanvas(one.width, one.height);
  const context = canvas.getContext("2d", { willReadFrequently: true });
  const read = (image) => { context.clearRect(0, 0, one.width, one.height); context.drawImage(image, 0, 0); return context.getImageData(0, 0, one.width, one.height); };
  const [a, b] = [read(one), read(other)];
  const result = context.createImageData(one.width, one.height);
  const sums = new Float64Array(cols * rows);
  let total = 0;
  for (let at = 0; at < a.data.length; at += 4) {
    let off = 0;
    for (let channel = 0; channel < 3; channel++) off = Math.max(off, Math.abs(a.data[at + channel] - b.data[at + channel]));
    total += off;
    const [x, y] = [(at / 4) % one.width, Math.floor(at / 4 / one.width)];
    sums[Math.floor(y / cell[1]) * cols + Math.floor(x / cell[0])] += off / (cell[0] * cell[1]);
    result.data.set([off, off, off, 255], at);
  }
  context.putImageData(result, 0, 0);
  const image = await new Promise(async (done) => { const reader = new FileReader(); reader.onload = () => done(reader.result.split(",")[1]); reader.readAsDataURL(await canvas.convertToBlob()); });
  const worst = [...sums].map((value, at) => [value, `${Math.floor(at / cols)}:${at % cols} ${value.toFixed(0)}`]).sort((p, q) => q[0] - p[0]).slice(0, 3).map(([, text]) => text).join(", ");
  return { size: `${one.width}x${one.height}${one.width === other.width && one.height === other.height ? "" : ` but ${other.width}x${other.height}`}`, off: total / (a.data.length / 4), worst, cells: [...sums].filter((value) => value > 24).length, image };
}
