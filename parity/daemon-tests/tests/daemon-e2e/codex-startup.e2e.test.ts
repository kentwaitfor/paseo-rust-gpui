// This is our own test. It compares the port with Paseo 0.22.4, whose unit tests for this are in
// packages/server/src/server/agent/providers/codex/app-server-startup.test.ts. Codex servers with the same home folder
// begin one after the other, because they open the same database. If one cannot open it, it is started again, three times
// in all.
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { expect, onTestFinished, test } from "vitest";
import { createDaemonTestContext } from "../../support/daemon-test-context.ts";

const STAND_IN = path.join(import.meta.dirname, "../../stand-ins/codex-with-database.mjs");

/** `forget` begins to count again. */
async function start(brokenStarts: number) {
  const folder = await mkdtemp(path.join(tmpdir(), "codex-startup-"));
  onTestFinished(() => rm(folder, { recursive: true, force: true }));
  const file = path.join(folder, "starts");
  const forget = () => writeFile(file, "");
  await forget();
  const env = { STARTS: file, BROKEN_STARTS: String(brokenStarts) };
  const codex = { command: [process.execPath, STAND_IN], env };
  const { client, daemon, cleanup } = await createDaemonTestContext({ providerOverrides: { codex } });
  onTestFinished(() => cleanup(), 30_000);
  const config = { provider: "codex", cwd: daemon.workDir, modeId: "full-access" };
  // The list of models needs a server too, so it is asked for on its own.
  const listed = await client.listProviderModels("codex", { cwd: daemon.workDir });
  const starts = async () => (await readFile(file, "utf8")).trim().split("\n");
  return { create: () => client.createAgent({ config }), listed, starts, forget };
}

test("servers that are needed at the same moment begin one after the other", { timeout: 60_000 }, async () => {
  const { create, starts, forget } = await start(0);
  await forget();
  const agents = await Promise.all(Array.from({ length: 6 }, create));
  expect(new Set(agents.map(({ id }) => id)).size).toBe(6);
  expect((await starts()).filter((line) => line === "failed")).toEqual([]);
});

test("a server that cannot open its database is started again", { timeout: 60_000 }, async () => {
  const { listed, starts } = await start(2);
  expect(listed.error).toBeFalsy();
  expect((await starts()).slice(0, 5)).toEqual(["start", "failed", "start", "failed", "start"]);
});

test("the third time is the last one", { timeout: 60_000 }, async () => {
  const { create, starts, forget } = await start(100);
  await forget();
  await expect(create()).rejects.toThrow(
    new Error(
      "Codex app-server exited with code 1 and signal null\nError: failed to initialize sqlite state runtime under /home/user/.codex",
    ),
  );
  expect(await starts()).toEqual(["start", "failed", "start", "failed", "start", "failed"]);
});
