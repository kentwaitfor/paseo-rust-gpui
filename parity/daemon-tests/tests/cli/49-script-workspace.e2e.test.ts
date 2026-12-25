// From Paseo 0.22.4, packages/cli/tests/49-script-workspace.test.ts. Only the setup was changed: the command line
// program is the published one, and the daemon is that of the other tests.
import assert from "node:assert/strict";
import { mkdir, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { createPaseoClient } from "@getpaseo/client";
import { test } from "vitest";
import { runLocalPaseo } from "../../support/cli.ts";
import { TestDaemon } from "../../support/daemon-program.ts";

test("the command line finds the workspace of a folder among many", { timeout: 120_000 }, async () => {
  const daemon = await TestDaemon.start();
  const ctx = {
    wsUrl: `ws://127.0.0.1:${daemon.port}`,
    workDir: daemon.workDir,
    paseo: (args: string[]) => runLocalPaseo(args, { PASEO_HOME: daemon.paseoHome }, daemon.workDir),
    stop: () => daemon.close(),
  };
  const sdk = createPaseoClient({ url: `${ctx.wsUrl}/ws`, reconnect: { enabled: false } });

  try {
    await sdk.connect();
    for (let i = 0; i < 201; i++) {
      const path = join(ctx.workDir, String(i));
      await mkdir(path);
      await writeFile(
        join(path, "paseo.json"),
        JSON.stringify({ scripts: { check: { command: "echo ok" } } }),
      );
      await sdk.workspaces.create({ source: { kind: "directory", path } });
    }

    const first = await sdk.workspaces.list({ page: { limit: 200 } });
    assert.ok(first.pageInfo.nextCursor);
    const next = await sdk.workspaces.list({
      page: { cursor: first.pageInfo.nextCursor, limit: 200 },
    });
    assert.equal(next.entries.length, 1);
    const { id, workspaceDirectory } = next.entries[0]!;
    const listByCwd = () => ctx.paseo(["script", "ls", "--cwd", workspaceDirectory, "--json"]);
    const unique = await listByCwd();
    assert.equal(unique.exitCode, 0, unique.stderr);
    assert.deepEqual(
      JSON.parse(unique.stdout).map((script: { scriptName: string }) => script.scriptName),
      ["check"],
    );

    await sdk.workspaces.create({
      source: { kind: "directory", path: workspaceDirectory },
      title: "Second workspace",
    });
    const ambiguous = await listByCwd();
    assert.equal(ambiguous.exitCode, 1);
    assert.equal(JSON.parse(ambiguous.stderr).error.code, "WORKSPACE_AMBIGUOUS");
    const explicit = await ctx.paseo(["script", "ls", "--workspace", id, "--json"]);
    assert.equal(explicit.exitCode, 0, explicit.stderr);
    assert.deepEqual(JSON.parse(explicit.stdout), JSON.parse(unique.stdout));
  } finally {
    await sdk.close();
    await ctx.stop();
  }
});
