// Opens, chooses and drags tabs in the explorer of Paseo's web app and of ours, both with the original daemon, and saves
// the pictures side by side. Needs what `side-by-side.ts` needs.
//
//   node explorer-tabs.ts <folder for the pictures>
//
// No window opens on the user's screen, and Paseo finds no real provider.

import { writeFile } from "node:fs/promises";
import path from "node:path";
import { originalDaemon } from "../../parity/src/daemon.ts";
import { withoutProviders } from "../../parity/src/programs.ts";
import { World } from "../../parity/src/world.ts";
import { SideBySide } from "./side-by-side.ts";

const [folder] = process.argv.slice(2);
if (!folder) throw new Error("Usage: node explorer-tabs.ts <folder>");

const TABS = '[data-testid^="workspace-tab"], [data-testid*="new-tab"], [data-testid*="explorer"]';
const NEW = "workspace-new-tab-button";
const env = { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") };
const world = await World.create(originalDaemon(), "explorer-tabs", env);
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
  const look = (name: string) => both!.look(name, TABS);
  await both.click(`workspace-tab-terminal_${ids[0]}`);
  await both.click("workspace-explorer-toggle");
  await look("open");
  await both.point("workspace-tab-files");
  await look("tab");
  await both.point(NEW);
  await look("tooltip-pane");
  await both.point(NEW, -1);
  await look("tooltip");
  await both.click(NEW, "left", -1);
  await look("menu");
  await both.press("Escape", "Escape");
  await both.click("workspace-tab-changes_tree", "right");
  await look("tab-menu");
  await both.press("Escape", "Escape");
  await both.drag(`workspace-tab-terminal_${ids[0]}`, NEW, 20);
  await look("drag");
  await both.drop();
  await look("dropped");
  await both.point(`workspace-tab-terminal_${ids[0]}`);
  await look("terminal");
  await both.click(NEW, "left", -1);
  await both.click("workspace-new-tab-menu-agent");
  await look("agent");
  await both.click(NEW, "left", -1);
  await both.click("workspace-new-tab-menu-diff");
  await look("scrolls");
  await both.drag("workspace-tab-working_diff", "workspace-split-pane-menu", 60);
  await both.drop();
  await look("diff-in-pane");
} finally {
  await both?.close();
  await world.dispose();
}
