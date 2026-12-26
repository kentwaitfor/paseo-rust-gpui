// Opens the list of the tabs and the menu of one in narrow windows of Paseo's web app and of ours, both with the original
// daemon, and saves the pictures side by side. Needs what `side-by-side.ts` needs.
//
//   node listed-tabs.ts <folder for the pictures>
//
// No window opens on the user's screen, and Paseo finds no real provider.

import { writeFile } from "node:fs/promises";
import path from "node:path";
import { originalDaemon } from "../../parity/src/daemon.ts";
import { withoutProviders } from "../../parity/src/programs.ts";
import { World } from "../../parity/src/world.ts";
import { SideBySide } from "./side-by-side.ts";

const [folder] = process.argv.slice(2);
if (!folder) throw new Error("Usage: node listed-tabs.ts <folder>");

const PARTS = '[data-testid^="workspace-tab"], [data-testid^="combobox"], [data-testid^="menu"]';
const env = { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") };
const world = await World.create(originalDaemon(), "listed-tabs", env);
let both: SideBySide | undefined;
try {
  const client = await world.connect();
  await writeFile(path.join(world.repo, "changed.txt"), "one\ntwo\n");
  const { workspace } = await client.openProject(world.repo);
  if (!workspace) throw new Error("The test project did not open");
  const ids: string[] = [];
  for (const name of ["Tests", "A name that is longer than its tab"]) {
    const options = { workspaceId: workspace.id, command: "/bin/sh", args: ["-c", "echo here; exec sleep 1000"] };
    const made = await client.createTerminal(world.repo, name, undefined, options);
    if (!made.terminal) throw new Error(`${name} did not open: ${made.error}`);
    ids.push(made.terminal.id);
  }
  both = await SideBySide.open(world, workspace.id, folder, { width: 1200, height: 800 });
  const look = (name: string) => both!.look(name, PARTS);
  const first = `workspace-tab-menu-terminal_${ids[0]}`;
  await both.click(`workspace-tab-terminal_${ids[0]}`);
  await both.resize({ width: 390, height: 800 });
  await both.click("workspace-tab-switcher-trigger");
  // Ours is farther to the right, because the button for a menu beside it is still missing.
  both.ours("xdotool", "mousemove", "608", "72", "click", "1");
  await look("list");
  await both.click(`${first}-trigger`);
  await look("menu");
  await both.click(`${first}-close-below`);
  await look("closed");
  await both.click("workspace-tab-switcher-new-agent");
  await look("agent");
} finally {
  await both?.close();
  await world.dispose();
}
