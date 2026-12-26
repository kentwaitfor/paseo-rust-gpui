// Draws the sheet for importing a session in Paseo's web app and in ours, both with the original daemon, and saves the
// pictures side by side, with the places of the original's elements. `side-by-side.ts` tells what it needs.
//
//   node importing-pictures.ts <folder for the pictures>
//
// All sessions are made up, and come from stand-ins for providers. The real providers are off.

import { mkdir, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { parseArgs } from "node:util";
import { originalDaemon } from "../../parity/src/daemon.ts";
import { withoutProviders } from "../../parity/src/programs.ts";
import { World } from "../../parity/src/world.ts";
import { SideBySide } from "./side-by-side.ts";

const [folder] = parseArgs({ allowPositionals: true }).positionals;
if (!folder) throw new Error("Usage: node importing-pictures.ts <folder>");

const env = { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") };
const world = await World.create(originalDaemon(), "importing", env);
const undo: (() => unknown)[] = [() => world.dispose()];
try {
  const place = (name: string) => path.join(world.root, "home", name);
  for (const name of ["alphabet", "alpine/hut"]) await mkdir(place(name), { recursive: true });
  const minutes = (count: number) => new Date(Date.now() - count * 60_000).toISOString();
  const long = "Please look at everything that is in this folder and tell me what of it is still needed, ".repeat(3);
  const session = (sessionId: string, age: number, title: string | null, cwd: string, ...prompts: string[]) =>
    ({ sessionId, cwd, title, updatedAt: minutes(age), prompts });
  const file = (name: string) => path.join(world.root, `${name}-sessions.json`);
  const keep = (name: string, sessions: unknown[]) => writeFile(file(name), JSON.stringify(sessions));
  const first = [
    session("one", 0, "Sort the letters", place("alphabet"), "Sort the letters", "Now the other way around"),
    session("two", 7, null, place("alpine/hut"), long),
    session("three", 200, long, place("alphabet"), "Short"),
  ];
  await keep("first", first);
  await keep("second", [session("four", 4_000, "Heat the hut", place("alpine/hut"), "Heat the hut")]);

  const real = ["claude", "codex", "copilot", "opencode", "pi", "omp", "antigravity", "mistral-vibe", "muse"];
  const off = Object.fromEntries(real.map((id) => [id, { enabled: false }]));
  const agent = path.join(import.meta.dirname, "importing-agent.cjs");
  const standIn = (name: string, label: string) =>
    ({ extends: "acp", label, command: [process.execPath, agent, file(name)] });
  const providers = { ...off, first: standIn("first", "First"), second: standIn("second", "The second one") };
  await writeFile(path.join(world.root, "home/.paseo/config.json"), JSON.stringify({ version: 1, agents: { providers } }));
  await world.daemon.restart();

  const both = await SideBySide.open(world, null, folder, { width: 1200, height: 800 });
  undo.push(() => both.close());
  const { page } = both;
  const parts = '[data-testid^="import-session"], [role="dialog"]';
  const look = (name: string) => both.look(name, parts);
  const click = (id: string) => both.click(id);
  const escape = () => both.press("Escape", "Escape");
  const open = async () => {
    await click("sidebar-empty-import-session");
    await page.getByTestId("import-session-sheet").waitFor({ timeout: 10_000 });
    await delay(3_000);
  };

  await look("closed");
  await open();
  await look("few");
  await both.point("import-session-session-first-one");
  await look("row-hovered");
  await click("import-session-filter-trigger");
  await look("filter");
  await escape();
  await click("import-session-search");
  await both.type("heat");
  await look("found");
  await both.type("zzz");
  await look("nothing");
  await escape();
  await delay(1_000);

  // More than fit, and one that does not tell its own.
  const many = Array.from({ length: 40 }, (_, at) =>
    session(`many-${at}`, 10 + 300 * at, `Session ${at}`, place("alphabet"), `Prompt ${at}`));
  await keep("first", [...first, ...many]);
  await rm(file("second"));
  await open();
  await click("import-session-refresh");
  await delay(4_000);
  await look("many");
  await both.point("import-session-session-first-three");
  await page.mouse.wheel(0, 20_000);
  both.ours("xdotool", "click", "--repeat", "40", "--delay", "20", "5");
  await look("many-end");
  await both.resize({ width: 390, height: 844 });
  await look("phone");
  await both.resize({ width: 1200, height: 800 });
  await escape();
  await delay(1_000);

  // Each imports one of its own, because the daemon refuses the same one a second time.
  await open();
  await both.point("import-session-session-first-two");
  both.ours("xdotool", "click", "1");
  await delay(200);
  await page.getByTestId("import-session-session-first-one").click();
  await delay(6_000);
  await look("imported");
} finally {
  for (const step of undo.reverse()) await step();
}
