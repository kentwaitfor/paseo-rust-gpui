// Opens the command center with its keys, in Paseo's web app and in ours, and saves the pictures side by side.
// `side-by-side.ts` tells what it needs. With made-up workspaces, `command-center-pictures.ts` shows more of it.
//
//   node command-center-app-pictures.ts <folder for the pictures>
//
// Paseo finds no real provider.

import { mkdir } from "node:fs/promises";
import path from "node:path";
import { parseArgs } from "node:util";
import { originalDaemon } from "../../parity/src/daemon.ts";
import { withoutProviders } from "../../parity/src/programs.ts";
import { World } from "../../parity/src/world.ts";
import { SideBySide } from "./side-by-side.ts";

const [folder] = parseArgs({ allowPositionals: true }).positionals;
if (!folder) throw new Error("Usage: node command-center-app-pictures.ts <folder>");

const env = { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") };
const world = await World.create(originalDaemon(), "center-keys", env);
try {
  const client = await world.connect();
  const { workspace } = await client.openProject(world.repo);
  if (!workspace) throw new Error("The test project did not open");
  const other = path.join(world.root, "other");
  await mkdir(other);
  await client.openProject(other);
  const old = path.join(world.root, "old");
  await mkdir(old);
  const archived = (await client.openProject(old)).workspace;
  if (!archived) throw new Error("The other project did not open");
  await client.archiveWorkspace(archived.id);
  const both = await SideBySide.open(world, workspace.id, folder, { width: 1200, height: 800 });
  try {
    const look = (name: string) => both.look(name, '[data-testid^="command-center"]');
    // Nothing has the focus then.
    await both.click(`sidebar-workspace-row-srv_parity:${workspace.id}`);
    await both.press("Control+k", "ctrl+k");
    await look("all");
    await both.type("other");
    await look("typed");
    await both.press("Enter", "Return");
    await both.look("chosen", '[data-testid^="sidebar-workspace-"]');
    await both.press("Control+p", "ctrl+p");
    await look("files");
    await both.press("Escape", "Escape");
    await both.press("Control+y", "ctrl+y");
    await look("archived");
    await both.type("old");
    await look("archived-typed");
    await both.click(`command-center-unarchive-srv_parity:${archived.id}`);
    await look("unarchived");
    await both.press("Escape", "Escape");
    await both.look("closed", '[data-testid^="sidebar-workspace-"]');
  } finally {
    await both.close();
  }
} finally {
  await world.dispose();
}
