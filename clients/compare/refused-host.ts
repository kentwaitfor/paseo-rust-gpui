// Shows what Paseo's web app and ours do when a daemon that they know wants another password, and saves the pictures side
// by side. Both use the original daemon, which starts again with a password that is made up. Needs what `side-by-side.ts`
// needs.
//
//   node refused-host.ts <folder for the pictures> [--before]
//
// With --before, the daemon wants the password before they start, so they know no workspace of it.
//
// No window opens on the user's screen, and Paseo finds no real provider.

import { setTimeout as delay } from "node:timers/promises";
import { originalDaemon } from "../../parity/src/daemon.ts";
import { withoutProviders } from "../../parity/src/programs.ts";
import { World } from "../../parity/src/world.ts";
import { SideBySide } from "./side-by-side.ts";

const [folder, when] = process.argv.slice(2);
if (!folder) throw new Error("Usage: node refused-host.ts <folder> [--before]");
const isBefore = when === "--before";

const BUTTON = "workspace-refusal-header-button";
const PARTS = `[data-testid^="host-refusal-sheet"], [data-testid^="host-password"], [data-testid^="workspace-refusal"]`;
const env: Record<string, string> = { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") };
const world = await World.create(originalDaemon(), "refused-host", env);
let both: SideBySide | undefined;
try {
  const client = await world.connect();
  const { workspace } = await client.openProject(world.repo);
  if (!workspace) throw new Error("The test project did not open");
  await client.close();
  const wantPassword = async () => {
    env.PASEO_PASSWORD = "made-up";
    await world.daemon.restart();
  };
  if (isBefore) await wantPassword();
  both = await SideBySide.open(world, workspace.id, folder, { width: 1200, height: 800 }, true);
  const look = (name: string) => both!.look(name, PARTS);
  if (!isBefore) await wantPassword();
  await both.page.getByTestId("host-refusal-sheet-submit").waitFor({ timeout: 60_000 });
  await delay(5_000);
  await look("opened");
  await both.click("host-refusal-sheet-submit");
  await look("nothing-given");
  await both.click("host-password-input");
  await both.type("wrong");
  await both.press("Enter", "Return");
  await delay(3_000);
  await look("wrong");
  await both.click("host-refusal-sheet-dismiss");
  await look("dismissed");
  if (isBefore) {
    await both.click("workspace-refusal-primary-action");
    await look("asked");
    await both.type("made-up");
    await both.press("Enter", "Return");
    await delay(4_000);
    await look("connected");
  } else {
    await other();
  }
} finally {
  await both?.close();
  await world.dispose();
}

/** The button in the header, and the same on a phone. */
async function other(): Promise<void> {
  if (!both) return;
  const look = (name: string) => both!.look(name, PARTS);
  await both.point(BUTTON);
  await look("pointed");
  await both.resize({ width: 390, height: 800 });
  await look("narrow");
  await both.click(BUTTON);
  await look("narrow-sheet");
  await both.type("made-up");
  await both.press("Enter", "Return");
  await delay(4_000);
  await look("connected");
}
