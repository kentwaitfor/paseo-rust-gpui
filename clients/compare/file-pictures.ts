// Takes pictures of files that are open in Paseo's web app, and keeps the files that are in them.
// `paseo-files-view/examples/file-pictures.rs` draws the same in the port.
//
//   node file-pictures.ts <folder> [pattern of names]

import { cpSync, writeFileSync } from "node:fs";
import path from "node:path";
import { withChats } from "./original-chat.ts";

const PORT = 47_650;
const [folder, only = ""] = process.argv.slice(2);
if (!folder) throw new Error("say where the pictures go");

const NOTES = `---
name: release-beta
description: Cut a beta release
allowed-tools:
  - Bash
  - Read
---
# Release beta

Some *text* with a [link](src/long.rs:40), \`code\` and a picture:

![wide](wide.png)

- one
- two

\`\`\`rust
fn main() {}
\`\`\`
`;

const LONG = Array.from({ length: 180 }, (_, at) =>
  at % 6 === 0
    ? `/// Number ${at + 1} of the lines.`
    : at % 6 === 5
      ? ""
      : `${" ".repeat(at % 6 === 1 ? 0 : 4)}let value_${at} = "text ${at}".len() + ${at}; // it is ${"long ".repeat(at % 25)}`,
).join("\n");

const SHORT = 'fn main() {\n    let one = [1, 2];\n    println!("{one:?}");\n}\n';

let folderOfPaseo = "";

/** The files that a case changes. */
function fillChanged() {
  for (const name of ["edit.rs", "conflict.rs"]) writeFileSync(path.join(folderOfPaseo, name), SHORT);
}

function fill(repo: string) {
  folderOfPaseo = repo;
  const write = (name: string, content: string | Uint8Array) => writeFileSync(path.join(repo, name), content);
  write("notes.md", NOTES);
  write("long.rs", LONG);
  fillChanged();
  write("page.html", "<!doctype html>\n<title>Page</title>\n<h1>Heading</h1>\n");
  write("empty.txt", "");
  write("data.bin", new Uint8Array(3000).map((_, at) => at % 251));
  write("large.txt", `${"All work and no play makes a long file. ".repeat(3)}\n`.repeat(9500));
  const kept = path.join(folder!, "repo");
  cpSync(repo, kept, { recursive: true, filter: (from) => path.basename(from) !== ".git" });
}

const seen = (page: any, id: string) => page.getByTestId(id).filter({ visible: true }).first();
const source = (page: any) => seen(page, "file-mode-source").click();

/** The caret is not seen when the picture would be taken, but it is this much later. */
const blink = (page: any) => page.waitForTimeout(500);

/** Goes back beside the last bracket then. */
async function write(page: any, text: string) {
  await seen(page, "file-source-editor").locator(".cm-content").click();
  await page.keyboard.press("Control+Home");
  await page.keyboard.type(text);
  await page.keyboard.press("ArrowLeft");
  await blink(page);
}

async function find(page: any, text: string) {
  await seen(page, "file-source-editor").locator(".cm-content").click({ position: { x: 100, y: 25 } });
  await page.keyboard.press("Control+f");
  await page.keyboard.type(text);
}

/** The file, and what is done with it. */
const cases: Record<string, [string, ((page: any) => Promise<void>)?]> = {
  source: ["long.rs"],
  markdown: ["notes.md"],
  "markdown-source": ["notes.md", source],
  html: ["page.html"],
  "html-source": ["page.html", source],
  empty: ["empty.txt"],
  large: ["large.txt"],
  binary: ["data.bin"],
  photo: ["photo.jpg"],
  tall: ["tall.png"],
  icon: ["icon.svg"],
  "photo-hover": ["photo.jpg", (page) => seen(page, "image-file-preview").hover()],
  "photo-near": [
    "photo.jpg",
    async (page) => {
      await seen(page, "image-file-preview").hover();
      await page.getByLabel("Zoom in").first().click();
      await page.getByLabel("Zoom in").first().click();
    },
  ],
  end: [
    "long.rs",
    async (page) => {
      await seen(page, "file-source-editor").locator(".cm-content").click();
      await page.keyboard.press("Control+End");
      await blink(page);
    },
  ],
  // What was typed is saved by then, and part of it is selected.
  edit: [
    "edit.rs",
    async (page) => {
      await seen(page, "file-source-editor").locator(".cm-content").click();
      await page.keyboard.press("Control+Home");
      await page.keyboard.type("// Typed.\nuse a::b;\n");
      await page.keyboard.press("ArrowDown");
      await page.keyboard.press("Shift+ArrowDown");
      await page.keyboard.press("Shift+ArrowRight");
      await blink(page);
    },
  ],
  brackets: ["edit.rs", (page) => write(page, "call(b);")],
  "brackets-wrong": ["edit.rs", (page) => write(page, "call(b];")],
  conflict: [
    "conflict.rs",
    async (page) => {
      await seen(page, "file-source-editor").locator(".cm-content").click();
      await page.keyboard.press("Control+Home");
      await page.keyboard.type("// Typed.");
      writeFileSync(path.join(folderOfPaseo, "conflict.rs"), "// Other.\n");
      await blink(page);
    },
  ],
  find: ["long.rs", (page) => find(page, "value_4")],
  // Through several colors.
  "find-pieces": ["long.rs", (page) => find(page, ' = "t')],
  "go-to-line": [
    "long.rs",
    async (page) => {
      await seen(page, "file-source-editor").locator(".cm-content").click({ position: { x: 100, y: 25 } });
      await page.keyboard.press("Control+Alt+g");
    },
  ],
  "go-to-line-twice": [
    "long.rs",
    async (page) => {
      const text = seen(page, "file-source-editor").locator(".cm-content");
      for (const y of [25, 60]) {
        await text.click({ position: { x: 100, y } });
        await page.keyboard.press("Control+Alt+g");
      }
    },
  ],
  replace: [
    "long.rs",
    async (page) => {
      await find(page, "value_4");
      await page.getByLabel("Toggle replace").click();
      await page.getByLabel("Replace with").fill("other");
    },
  ],
};
const onPhone: typeof cases = {
  "phone-source": cases.source!,
  "phone-markdown": cases.markdown!,
  "phone-photo": cases.photo!,
  "phone-binary": cases.binary!,
};

async function take(openChat: any) {
  for (const theme of ["light", "dark"]) {
    for (const [name, [file, act]] of Object.entries({ ...cases, ...onPhone })) {
      if (!new RegExp(only).test(name)) continue;
      fillChanged();
      const isPhone = name in onPhone;
      const size = isPhone ? { width: 390, height: 844 } : { width: 1200, height: 800 };
      const page = await openChat("one", { theme, size });
      if (isPhone || !(await seen(page, "workspace-explorer-sidebar").isVisible())) {
        await seen(page, "workspace-explorer-toggle").click();
      }
      await page.waitForTimeout(1200);
      await seen(page, "workspace-tab-files").click();
      await page.waitForTimeout(1000);
      const row = page.locator('[data-testid^="file-explorer-row-"]:not([data-testid$="-name"])');
      await row.filter({ hasText: file }).first().click();
      await page.waitForTimeout(2000);
      await act?.(page);
      await page.waitForTimeout(900);
      await page.screenshot({ path: path.join(folder!, `file-${name}-${theme}-original.png`) });
      const boxes = await page.evaluate(() => {
        const wanted =
          '[data-testid*="file"], [data-testid*="zoom"], [data-testid*="image"], .cm-gutters, .cm-content, .cm-line, .cm-gutterElement, iframe, .cm-panels, .cm-panels *, [aria-label="Find"] *, [data-testid="workspace-file-pane"] *';
        return [...document.querySelectorAll(wanted)]
          .map((element) => [element, element.getBoundingClientRect()] as const)
          .filter(([, box]) => box.width > 0)
          .slice(0, 2000)
          .map(([element, box]) => {
            const name = element.getAttribute("data-testid") ?? element.className.toString().slice(0, 40);
            const text = element.children.length ? "" : (element.textContent ?? "").slice(0, 40);
            return `${name} ${box.x},${box.y} ${box.width}x${box.height} ${text}`;
          });
      });
      writeFileSync(path.join(folder!, `file-${name}-${theme}.txt`), `${boxes.join("\n")}\n`);
      await page.evaluate(() => localStorage.clear());
      await page.close();
    }
  }
}

await withChats({ one: "Hello" }, take, PORT, fill);
