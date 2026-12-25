import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { pathToFileURL } from "node:url";
import { promisify } from "node:util";
import { Daemon, freePort } from "./daemon.ts";

const run = promisify(execFile);
const COUNT = 600;

test("no test and no connection gets the port of another test", async () => {
  const own = await Promise.all(Array.from({ length: COUNT }, freePort));
  // It ends by itself, although it still holds its claims.
  const script = `import { freePort } from ${JSON.stringify(pathToFileURL(path.join(import.meta.dirname, "daemon.ts")).href)};
    console.log(JSON.stringify(await Promise.all(Array.from({ length: ${COUNT} }, freePort))));`;
  const { stdout } = await run(process.execPath, ["--input-type=module", "-e", script], { timeout: 30_000 });
  const others: number[] = JSON.parse(stdout);
  assert.equal(new Set([...own, ...others]).size, 2 * COUNT);
  // Linux hands out ports from here on for any connection, and macOS from 49152 on.
  assert.ok(Math.max(...own, ...others) < 32_768);
});

test("a daemon that does not get ready does not run on", async () => {
  const folder = mkdtempSync(path.join(os.tmpdir(), "daemon-test-"));
  try {
    const log = path.join(folder, "log");
    const args = ["-e", "console.log(process.pid); setInterval(() => {}, 1_000)"];
    const program = { name: "silent", command: process.execPath, args, cwd: folder };
    const started = Daemon.start(program, { userHome: folder, logFile: log, startLimitMs: 2_000 });
    await assert.rejects(started, /not ready after 2 s/);
    const pid = Number(readFileSync(log, "utf8"));
    assert.ok(pid > 0);
    assert.throws(() => process.kill(pid, 0), { code: "ESRCH" });
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});
