// Presses the keys that work everywhere, in Paseo's web app and in ours, and saves the pictures side by side.
// `side-by-side.ts` tells what it needs.
//
//   node window-keys-pictures.ts <folder for the pictures>
//
// Some keys are others in a browser. Paseo finds no real provider.

import { mkdir } from "node:fs/promises";
import path from "node:path";
import { parseArgs } from "node:util";
import { setTimeout as delay } from "node:timers/promises";
import { originalDaemon } from "../../parity/src/daemon.ts";
import { withoutProviders } from "../../parity/src/programs.ts";
import { World } from "../../parity/src/world.ts";
import { SideBySide } from "./side-by-side.ts";

const [folder] = parseArgs({ allowPositionals: true }).positionals;
if (!folder) throw new Error("Usage: node window-keys-pictures.ts <folder>");

const env = { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") };
const world = await World.create(originalDaemon(), "window-keys", env);
try {
  const client = await world.connect();
  const { workspace } = await client.openProject(world.repo);
  if (!workspace) throw new Error("The test project did not open");
  const other = path.join(world.root, "other");
  await mkdir(other);
  await client.openProject(other);
  const both = await SideBySide.open(world, workspace.id, folder, { width: 1200, height: 800 });
  try {
    const parts = '[data-testid^="sidebar-workspace-"], [role="dialog"], [data-testid^="keyboard-shortcut"]';
    const row = `sidebar-workspace-row-srv_parity:${workspace.id}`;
    const hold = async (look: string) => {
      await both.page.keyboard.down("Alt");
      both.ours("xdotool", "keydown", "ctrl");
      await both.look(look, parts);
      await both.page.keyboard.up("Alt");
      both.ours("xdotool", "keyup", "ctrl");
    };
    await hold("numbers");
    await both.point(row);
    await hold("numbers-hovered");
    await both.look("no-numbers", parts);

    // Nothing has the focus then.
    await both.click(row);
    await both.press("Control+b", "ctrl+b");
    await both.look("no-sidebar", parts);
    await both.press("Control+b", "ctrl+b");
    await both.page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
    await both.press("Shift+?", "question");
    await both.look("shortcuts", parts);
    await both.press("Escape", "Escape");
    await delay(500);
    await both.look("closed", parts);

    // Only the desktop app has the switcher.
    both.ours("xdotool", "keydown", "ctrl", "key", "Tab");
    await both.look("switcher", parts);
    both.ours("xdotool", "key", "Escape", "keyup", "ctrl");
    await both.look("switched", parts);
  } finally {
    await both.close();
  }
} finally {
  await world.dispose();
}
