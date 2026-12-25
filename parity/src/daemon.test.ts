import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import path from "node:path";
import { test } from "node:test";
import { pathToFileURL } from "node:url";
import { promisify } from "node:util";
import { freePort } from "./daemon.ts";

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
