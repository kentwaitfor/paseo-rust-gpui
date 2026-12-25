import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let ctx: DaemonTestContext;
let folder: string;

const git = (...args: string[]) => execFileSync("git", args, { cwd: folder, encoding: "utf8" }).trim();

beforeEach(async () => {
  ctx = await createDaemonTestContext();
  folder = realpathSync(mkdtempSync(path.join(tmpdir(), "commit-messages-")));
  git("init", "-q", "-b", "main");
  git("config", "user.name", "Paseo Test");
  git("config", "user.email", "test@example.com");
  git("config", "commit.gpgsign", "false");
  await ctx.client.patchDaemonConfig({
    metadataGeneration: { providers: [{ provider: "codex", model: "gpt-5.4-mini" }] },
  });
}, 60_000);

afterEach(async () => {
  await ctx.cleanup();
  rmSync(folder, { recursive: true, force: true });
}, 60_000);

/** The stand-in for the model answers with this. */
function modelSays(answer: string): void {
  const instructions = `respond with exactly: ${answer}`;
  writeFileSync(
    path.join(folder, "paseo.json"),
    JSON.stringify({ metadataGeneration: { commitMessage: { instructions } } }),
  );
}

test("a small model writes the message if the user gives none", async () => {
  writeFileSync(path.join(folder, "old.txt"), "one\n");
  git("add", ".");
  git("commit", "-q", "-m", "first");
  modelSays('{"message": "Greet the world"}');
  writeFileSync(path.join(folder, "old.txt"), "two\n");
  writeFileSync(path.join(folder, "new.txt"), "hello\n");

  const done = await ctx.client.checkoutCommit(folder, { addAll: true });
  expect(done).toMatchObject({ success: true, error: null });
  expect(git("log", "-1", "--format=%B")).toBe("Greet the world");
  expect(git("status", "--porcelain")).toBe("");

  const [prompt, ...others] = ctx.daemon.codex.prompts();
  expect(others).toEqual([]);
  for (const part of ["old.txt", "new.txt", "-one", "+two", "+hello"]) expect(prompt).toContain(part);
  const agents = await ctx.client.fetchAgents();
  expect(agents.entries).toEqual([]);
}, 60_000);

test("a commit does not fail because of the model", async () => {
  writeFileSync(path.join(folder, "old.txt"), "one\n");
  git("add", ".");
  git("commit", "-q", "-m", "first");
  modelSays("something else");
  const done = await ctx.client.checkoutCommit(folder, { addAll: true });
  expect(done).toMatchObject({ success: true, error: null });
  expect(git("log", "-1", "--format=%B")).toBe("Update files");
  expect(readFileSync(path.join(folder, "old.txt"), "utf8")).toBe("one\n");
}, 60_000);
