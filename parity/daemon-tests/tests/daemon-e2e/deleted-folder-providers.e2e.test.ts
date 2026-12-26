// This is our own test. It compares the port with Paseo 0.22.4. Providers with one offer for all folders are asked once,
// so a folder that somebody deleted must not decide about the others.
import { mkdir, mkdtemp, realpath, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

const PROGRAM = path.join(import.meta.dirname, "..", "..", "stand-ins", "acp-with-modes.cjs");

let ctx: DaemonTestContext;
let folder: string;

beforeEach(async () => {
  folder = await realpath(await mkdtemp(path.join(tmpdir(), "deleted-folder-")));
  ctx = await createDaemonTestContext({});
});

afterEach(async () => {
  await ctx?.cleanup();
  await rm(folder, { recursive: true, force: true });
});

const entry = async (cwd: string, provider: string) =>
  (await ctx.client.getProvidersSnapshot({ cwd })).entries.find((one) => one.provider === provider);

/** The status that is known in the end. */
async function status(cwd: string, provider: string) {
  const now = async () => {
    const { entries } = await ctx.client.getProvidersSnapshot({ cwd });
    return entries.find((entry) => entry.provider === provider)?.status ?? "loading";
  };
  await expect.poll(now, { timeout: 20_000 }).not.toBe("loading");
  return now();
}

test("a provider is ready although a folder that the daemon knows was deleted", async () => {
  const deleted = path.join(folder, "deleted");
  await mkdir(deleted);
  await ctx.client.getProvidersSnapshot({ cwd: deleted });
  await rm(deleted, { recursive: true });

  const command = [process.execPath, PROGRAM];
  const own = { extends: "acp", label: "Own", command };
  await ctx.client.patchDaemonConfig({ providers: { own, antigravity: { command } } });
  // The deleted folder is still the only one, so it is asked about first.
  expect(await status(deleted, "own")).toBe("ready");
  await status(deleted, "antigravity");
  expect(await status(folder, "own")).toBe("ready");
  expect(await status(folder, "antigravity")).toBe("ready");
}, 60_000);
