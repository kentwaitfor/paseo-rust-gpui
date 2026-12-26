// Shows the button to import a session above the box of a new agent in Paseo's web app and in ours, both with the original
// daemon, and saves the pictures side by side. Needs what `side-by-side.ts` needs.
//
//   node new-agent-import.ts <folder for the pictures>
//
// No window opens on the user's screen, and Paseo finds no real provider.

import { originalDaemon } from "../../parity/src/daemon.ts";
import { withoutProviders } from "../../parity/src/programs.ts";
import { World } from "../../parity/src/world.ts";
import { SideBySide } from "./side-by-side.ts";

const [folder] = process.argv.slice(2);
if (!folder) throw new Error("Usage: node new-agent-import.ts <folder>");

const PILL = "composer-import-agent-pill";
const PARTS = `[data-testid="${PILL}"], [data-testid="message-input-root"], [data-testid^="import-session"]`;
const env = { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") };
const world = await World.create(originalDaemon(), "new-agent-import", env);
let both: SideBySide | undefined;
try {
  const client = await world.connect();
  const { workspace } = await client.openProject(world.repo);
  if (!workspace) throw new Error("The test project did not open");
  both = await SideBySide.open(world, workspace.id, folder, { width: 1200, height: 800 });
  const look = (name: string) => both!.look(name, PARTS);
  await both.press("Control+Shift+A", "ctrl+shift+a");
  await look("wide");
  await both.point(PILL);
  await look("pointed");
  await both.resize({ width: 390, height: 800 });
  await look("narrow");
  await both.click(PILL);
  await look("sheet");
} finally {
  await both?.close();
  await world.dispose();
}
