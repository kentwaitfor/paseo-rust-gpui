// Opens the menu in the header of narrow windows of Paseo's web app and of ours, both with the original daemon, and saves
// the pictures side by side. Needs what `side-by-side.ts` needs.
//
//   node phone-menu.ts <folder for the pictures>
//
// No window opens on the user's screen, and Paseo finds no real provider.

import { writeFile } from "node:fs/promises";
import path from "node:path";
import { originalDaemon } from "../../parity/src/daemon.ts";
import { withoutProviders } from "../../parity/src/programs.ts";
import { World } from "../../parity/src/world.ts";
import { SideBySide } from "./side-by-side.ts";

const [folder] = process.argv.slice(2);
if (!folder) throw new Error("Usage: node phone-menu.ts <folder>");

const PARTS = '[data-testid^="workspace-"], [data-testid^="menu"]';
const MENU = "workspace-header-menu-trigger";
const env = { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") };
const world = await World.create(originalDaemon(), "phone-menu", env);
let both: SideBySide | undefined;
try {
  const scripts = {
    web: { type: "service", command: "exec sleep 1000" },
    tests: { command: "exit 3" },
    watch: { command: "exec sleep 1000" },
  };
  await writeFile(path.join(world.repo, "paseo.json"), JSON.stringify({ scripts }));
  const client = await world.connect();
  const { workspace } = await client.openProject(world.repo);
  if (!workspace) throw new Error("The test project did not open");
  for (const name of ["web", "tests", "watch"]) await client.startWorkspaceScript(workspace.id, name);
  both = await SideBySide.open(world, workspace.id, folder, { width: 1200, height: 800 });
  const look = (name: string) => both!.look(name, PARTS);
  await both.resize({ width: 390, height: 800 });
  await look("header");
  await both.click(MENU);
  await look("menu");
  await both.click("workspace-header-scripts");
  await look("scripts");
  await both.click("workspace-scripts-row-web");
  await look("service");
  await both.click("workspace-script-web-stop");
  await look("stopped");
} finally {
  await both?.close();
  await world.dispose();
}
