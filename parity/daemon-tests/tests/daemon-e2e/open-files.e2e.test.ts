// Not from Paseo. An app that is opened on macOS may only have 256 files open at first. The daemon raises that limit.
import { expect, test } from "vitest";
import { createDaemonTestContext } from "../../support/daemon-test-context.ts";

test("a daemon with a low limit for open files raises it for itself and its terminals", async () => {
  const { client, daemon, cleanup } = await createDaemonTestContext({ openFiles: 256 });
  try {
    const { workspace } = await client.openProject(daemon.workDir);
    if (!workspace) throw new Error("The folder was not opened");
    const { terminal } = await client.createTerminal(daemon.workDir, "Limit", undefined, { workspaceId: workspace.id });
    if (!terminal) throw new Error("No terminal was opened");
    await client.sendTerminalInput(terminal.id, { type: "input", data: "echo limit=$(ulimit -Sn)\r" });
    const limit = async () => {
      const { lines } = await client.captureTerminal(terminal.id, { stripAnsi: true });
      return Number(/^limit=(\d+)/m.exec(lines.join("\n"))?.[1] ?? 0);
    };
    await expect.poll(limit, { timeout: 10_000 }).toBeGreaterThan(256);
  } finally {
    await cleanup();
  }
}, 40_000);
