// Brings files from the explorer into a chat of Paseo's web app and of ours, both with the original daemon, and saves the
// pictures side by side. Needs what `side-by-side.ts` needs.
//
//   node files-to-chat.ts <folder for the pictures>
//
// No window opens on the user's screen, and Paseo finds no real provider. What the browser shows below the mouse is not in
// the pictures.

import { writeFile } from "node:fs/promises";
import path from "node:path";
import { originalDaemon } from "../../parity/src/daemon.ts";
import { withoutProviders } from "../../parity/src/programs.ts";
import { World } from "../../parity/src/world.ts";
import { SideBySide } from "./side-by-side.ts";

const [folder] = process.argv.slice(2);
if (!folder) throw new Error("Usage: node files-to-chat.ts <folder>");

const PARTS = '[data-testid^="composer"], [data-testid*="attachment"], [data-testid^="file-explorer-row"]';
const NEW = "workspace-new-tab-button";
const env = { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") };
const world = await World.create(originalDaemon(), "files-to-chat", env);
let both: SideBySide | undefined;
try {
  const client = await world.connect();
  await writeFile(path.join(world.repo, "app.ts"), "one\n");
  await writeFile(path.join(world.repo, "notes"), "two\n");
  const { workspace } = await client.openProject(world.repo);
  if (!workspace) throw new Error("The test project did not open");
  both = await SideBySide.open(world, workspace.id, folder, { width: 1200, height: 800 });
  const look = (name: string) => both!.look(name, PARTS);
  await both.click(NEW);
  await both.click("workspace-new-tab-menu-agent");
  await both.click("workspace-explorer-toggle");
  await both.click("workspace-tab-files");
  await look("open");
  await both.drag("file-explorer-row-2-name", "message-input-root", 300);
  await look("above");
  await both.drop();
  await look("dropped");
  await both.click("file-explorer-row-3", "right");
  await look("menu");
  await both.click("file-explorer-row-3-add-to-chat");
  await look("two");
} finally {
  await both?.close();
  await world.dispose();
}
