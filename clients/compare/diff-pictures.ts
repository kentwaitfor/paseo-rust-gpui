// Shows changed files in the Git screen of the original 0.22.4, and saves pictures of them: one below the other and side
// by side, wrapped, scrolled and selected, as `paseo-ui/tests/diffs/samples.json` lists. The example `diffs` of paseo-ui
// draws the same, and `markdown-compare.mjs` compares them. Needs `npm ci` in parity. No window opens.
//
//   node diff-pictures.ts <folder for the pictures> [--themes light,dark] [--only unified,split] [--record]
//
// `--record` also writes `paseo-ui/tests/diffs/files.json`: the changes as the original's daemon tells them.

import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
import { parseArgs } from "node:util";

import { originalDaemon } from "../../parity/src/daemon.ts";
import { git, World } from "../../parity/src/world.ts";
import { FONTS, openBrowser, prepare, resize } from "./original-chat.ts";

type Content = string | { binary: true } | { lines: number } | null;
type Step = [string, ...number[]];
interface Shown {
  layout?: "split";
  wraps?: boolean;
  steps?: Step[];
}

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    themes: { type: "string", default: "light,dark" },
    only: { type: "string" },
    record: { type: "boolean" },
  },
});
const folder = path.resolve(positionals[0]);
mkdirSync(folder, { recursive: true });
const samples = path.join(import.meta.dirname, "../paseo-ui/tests/diffs");
const { files, shown }: { files: Record<string, [Content, Content]>; shown: Record<string, Shown> } = JSON.parse(
  readFileSync(path.join(samples, "samples.json"), "utf8"),
);

const settings = { PASEO_WEB_UI_ENABLED: "1", PATH: "/usr/bin:/bin" };
const world = await World.create(originalDaemon(), "diffs", settings, 47_631);
// Playwright hides the bars of what scrolls.
const browser = await openBrowser({ ignoreDefaultArgs: ["--hide-scrollbars"] });
try {
  put(0);
  await git(world.repo, "add", ".");
  await git(world.repo, "commit", "-q", "-m", "Before");
  put(1);
  const client = await world.connect();
  const { workspace } = await client.openProject(world.repo);
  if (values.record) {
    const { files } = await client.getCheckoutDiff(world.repo, { mode: "uncommitted" });
    // The app shows folders first.
    const isInFolder = ({ path }: { path: string }) => Number(path.includes("/"));
    files.sort((a, b) => isInFolder(b) - isInFolder(a));
    writeFileSync(path.join(samples, "files.json"), `[\n${files.map((file) => JSON.stringify(file)).join(",\n")}\n]\n`);
  }
  for (const theme of values.themes.split(",")) {
    const names = Object.keys(shown).filter((name) => !values.only || values.only.split(",").includes(name));
    await Promise.all(names.map((name) => show(name, theme, workspace!.id)));
  }
} finally {
  await browser.close();
  await world.dispose();
}

/** Writes the files as they were before or after the change. */
function put(side: 0 | 1) {
  for (const [name, sides] of Object.entries(files)) {
    const file = path.join(world.repo, name);
    const content = sides[side];
    mkdirSync(path.dirname(file), { recursive: true });
    if (content === null) rmSync(file, { force: true });
    else if (typeof content === "string") writeFileSync(file, content);
    else if ("binary" in content) writeFileSync(file, Buffer.from([0, 1, 2, 0, 255]));
    else writeFileSync(file, Array.from({ length: content.lines }, (_, at) => `${at},a line of a table\n`).join(""));
  }
}

async function show(name: string, theme: string, workspace: string) {
  const { layout = "unified", wraps = false, steps = [] } = shown[name]!;
  const context = await browser.newContext({ viewport: null, locale: "en-US" });
  await context.addInitScript(prepare, { endpoint: `127.0.0.1:${world.daemon.port}`, theme, fonts: FONTS });
  await context.addInitScript(
    (preferences: object) => localStorage.setItem("@paseo:changes-preferences", JSON.stringify(preferences)),
    { layout, wrapLines: wraps },
  );
  const page = await context.newPage();
  await resize(page, { width: 1440, height: 800 });
  await page.goto(`http://127.0.0.1:${world.daemon.port}/h/srv_parity/workspace/${workspace}`);
  const seen = (id: string) => page.getByTestId(id).filter({ visible: true }).first();
  const toggle = seen("workspace-explorer-toggle");
  await toggle.waitFor();
  if ((await toggle.getAttribute("aria-expanded")) !== "true") await toggle.click();
  await seen("workspace-explorer-sidebar").getByTestId("workspace-tab-changes_tree").click({ position: { x: 12, y: 13 } });
  await page.locator('[data-testid^="diff-tree-file-"][data-testid$="-toggle"]').filter({ visible: true }).first().click();
  const root = seen("git-diff-canvas-root");
  await root.waitFor();
  await page.waitForTimeout(1500);
  const area = await root.boundingBox();
  // It opened at the file that was pressed.
  await root.getByTestId("git-diff-scroll").evaluate((scroll: HTMLElement) => scroll.scrollTo(0, 0));
  await page.mouse.move(area.x + 300, area.y + 300);
  for (const [kind, x, y, ...rest] of steps) {
    await page.waitForTimeout(500);
    const at = [area.x + x!, area.y + y!] as const;
    await page.mouse.move(...at, { steps: 3 });
    if (kind === "scroll") await page.mouse.wheel(rest[0], rest[1]);
    if (kind === "click") await page.mouse.click(...at, { clickCount: rest[0] });
    if (kind === "drag") {
      await page.mouse.down();
      await page.mouse.move(area.x + rest[0]!, area.y + rest[1]!, { steps: 4 });
      await page.mouse.up();
    }
  }
  // Off again, over a header, because the button that adds a comment only leaves there.
  if (steps.at(-1)?.[0] !== "move") {
    await page.waitForTimeout(500);
    await page.mouse.move(area.x + 200, area.y + 12, { steps: 3 });
    await page.mouse.move(area.x + 200, area.y - 20);
  }
  // Until the tooltip of what the mouse is on is there, and nothing moves.
  await page.waitForTimeout(1500);
  const file = path.join(folder, `${name}-${theme}`);
  await page.screenshot({ path: `${file}-original.png`, clip: area });
  writeFileSync(`${file}.json`, JSON.stringify({ width: area.width, height: area.height, lines: [] }));
  console.log(path.basename(file), area.width, area.height);
  await context.close();
}
