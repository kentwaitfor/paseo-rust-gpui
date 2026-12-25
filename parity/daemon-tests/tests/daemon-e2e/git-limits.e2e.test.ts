import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let ctx: DaemonTestContext | undefined;
let root: string;

beforeEach(() => {
  root = realpathSync(mkdtempSync(path.join(tmpdir(), "git-limits-")));
});

afterEach(async () => {
  await ctx?.cleanup();
  rmSync(root, { recursive: true, force: true });
}, 60_000);

/** A `git` that takes a while, and writes down how many of it run. */
function slowGit(): { folder: string; counts: () => number[] } {
  const folder = path.join(root, "bin");
  const [running, log] = [path.join(root, "running"), path.join(root, "log")];
  for (const each of [folder, running]) mkdirSync(each);
  writeFileSync(log, "");
  const lines = [
    "#!/bin/sh",
    `touch "${running}/$$"`,
    "sleep 0.1",
    `ls "${running}" | wc -l >> "${log}"`,
    '/usr/bin/git "$@"',
    "code=$?",
    `rm -f "${running}/$$"`,
    "exit $code",
  ];
  writeFileSync(path.join(folder, "git"), lines.join("\n"), { mode: 0o755 });
  return { folder, counts: () => readFileSync(log, "utf8").trim().split(/\s+/).map(Number) };
}

test("only so many Git commands run at the same time", async () => {
  const slow = slowGit();
  const repositories = Array.from({ length: 6 }, (_, index) => path.join(root, `repository-${index}`));
  for (const cwd of repositories) execFileSync("/usr/bin/git", ["init", "-q", "-b", "main", cwd]);
  ctx = await createDaemonTestContext({
    config: { daemon: { git: { maxProcessConcurrency: 7, maxProcessesPerSecond: 50 } } },
    env: { PATH: `${slow.folder}:/usr/bin:/bin:/usr/sbin:/sbin`, PASEO_GIT_MAX_PROCESS_CONCURRENCY: "2" },
  });
  const { config } = await ctx.client.getDaemonConfig();
  expect(config.git).toEqual({ maxProcessConcurrency: 2, maxProcessesPerSecond: 50 });

  const all = await Promise.all(repositories.map((cwd) => ctx!.client.getCheckoutStatus(cwd)));
  expect(all.map((one) => one.isGit)).toEqual(repositories.map(() => true));
  expect(Math.max(...slow.counts())).toBe(2);
}, 60_000);
