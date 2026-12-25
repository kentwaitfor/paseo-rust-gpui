// From Paseo 0.22.4, packages/server/src/server/daemon-e2e/git-operations.e2e.test.ts. Only the setup was changed: the
// daemon is a program here. The tests that make a worktree for a new agent are still missing.
import { test, expect, beforeEach, afterEach } from "vitest";
import { mkdtempSync, writeFileSync, rmSync, readFileSync, realpathSync, mkdirSync } from "fs";
import { execFileSync } from "node:child_process";
import { tmpdir } from "os";
import path from "path";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

function tmpCwd(): string {
  return mkdtempSync(path.join(tmpdir(), "daemon-e2e-"));
}

// Use gpt-5.4-mini with low thinking preset for faster test execution
const CODEX_TEST_MODEL = "gpt-5.4-mini";
const CODEX_TEST_THINKING_OPTION_ID = "low";

let ctx: DaemonTestContext;

beforeEach(async () => {
  ctx = await createDaemonTestContext();
});

afterEach(async () => {
  await ctx.cleanup();
}, 60000);

interface GitCommandOptions {
  cwd: string;
  args: string[];
}

async function mergeFeatureIntoBaseWorktree(baseName: string): Promise<void> {
  const directory = realpathSync(tmpCwd());
  const base = path.join(directory, baseName);
  const feature = path.join(directory, "feature");
  function git({ cwd, args }: GitCommandOptions): string {
    return execFileSync("git", args, { cwd, encoding: "utf8", stdio: "pipe" });
  }
  try {
    mkdirSync(base);
    git({ cwd: base, args: ["init", "-b", "main"] });
    git({ cwd: base, args: ["config", "user.name", "Paseo Test"] });
    git({ cwd: base, args: ["config", "user.email", "test@example.com"] });
    git({ cwd: base, args: ["config", "commit.gpgsign", "false"] });
    git({ cwd: base, args: ["config", "core.autocrlf", "false"] });
    git({ cwd: base, args: ["commit", "--allow-empty", "-m", "base"] });
    git({ cwd: base, args: ["worktree", "add", "-b", "feature", feature] });
    writeFileSync(path.join(feature, "feature.txt"), "feature payload\n");
    git({ cwd: feature, args: ["add", "feature.txt"] });
    git({ cwd: feature, args: ["commit", "-m", "feature"] });
    const featureCommit = git({ cwd: feature, args: ["rev-parse", "HEAD"] }).trim();

    const merged = await ctx.client.checkoutMerge(feature, { baseRef: "main" });
    expect(merged).toMatchObject({ success: true, error: null });
    expect(git({ cwd: base, args: ["rev-parse", "HEAD"] }).trim()).toBe(featureCommit);
    expect(readFileSync(path.join(base, "feature.txt"), "utf8")).toBe("feature payload\n");
    expect(git({ cwd: feature, args: ["symbolic-ref", "--short", "HEAD"] }).trim()).toBe("feature");
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
}

test.each(["base\ncheckout", "base "])(
  "merges into a base worktree whose path preserves %j",
  mergeFeatureIntoBaseWorktree,
);

test.each(["base checkout", "中文 checkout"])(
  "merges into a base worktree named %j",
  mergeFeatureIntoBaseWorktree,
);

test("merges into a local base branch without another worktree", async () => {
  const cwd = realpathSync(tmpCwd());
  function git(args: string[]): string {
    return execFileSync("git", args, { cwd, encoding: "utf8", stdio: "pipe" });
  }
  try {
    git(["init", "-b", "main"]);
    git(["config", "user.name", "Paseo Test"]);
    git(["config", "user.email", "test@example.com"]);
    git(["config", "commit.gpgsign", "false"]);
    git(["commit", "--allow-empty", "-m", "base"]);
    git(["checkout", "-b", "feature"]);
    writeFileSync(path.join(cwd, "feature.txt"), "feature payload\n");
    git(["add", "feature.txt"]);
    git(["commit", "-m", "feature"]);
    const featureCommit = git(["rev-parse", "HEAD"]).trim();

    const merged = await ctx.client.checkoutMerge(cwd, { baseRef: "main" });
    expect(merged).toMatchObject({ success: true, error: null });
    expect(git(["rev-parse", "main"]).trim()).toBe(featureCommit);
    expect(git(["symbolic-ref", "--short", "HEAD"]).trim()).toBe("feature");
  } finally {
    rmSync(cwd, { recursive: true, force: true });
  }
});

test("returns diff for modified file in git repo", async () => {
  const cwd = tmpCwd();

  // Initialize git repo
  const { execSync } = await import("child_process");
  execSync("git init -b main", { cwd, stdio: "pipe" });
  execSync("git config user.email 'test@example.com'", { cwd, stdio: "pipe" });
  execSync("git config user.name 'Test'", { cwd, stdio: "pipe" });

  // Create and commit a file
  const testFile = path.join(cwd, "test.txt");
  writeFileSync(testFile, "original content\n");
  execSync("git add test.txt", { cwd, stdio: "pipe" });
  execSync("git -c commit.gpgsign=false commit -m 'Initial commit'", {
    cwd,
    stdio: "pipe",
  });

  // Modify the file (creates unstaged changes)
  writeFileSync(testFile, "modified content\n");

  const result = await ctx.client.getCheckoutDiff(cwd, { mode: "uncommitted" });
  expect(result.error).toBeNull();
  expect(result.files.length).toBeGreaterThan(0);
  const file = result.files.find((entry) => entry.path === "test.txt");
  expect(file).toBeTruthy();
  expect(file?.hunks.length).toBeGreaterThan(0);
  rmSync(cwd, { recursive: true, force: true });
}, 60000); // 1 minute timeout

test("returns empty diff when no changes", async () => {
  const cwd = tmpCwd();

  // Initialize git repo with clean state
  const { execSync } = await import("child_process");
  execSync("git init -b main", { cwd, stdio: "pipe" });
  execSync("git config user.email 'test@example.com'", { cwd, stdio: "pipe" });
  execSync("git config user.name 'Test'", { cwd, stdio: "pipe" });

  // Create and commit a file
  const testFile = path.join(cwd, "test.txt");
  writeFileSync(testFile, "content\n");
  execSync("git add test.txt", { cwd, stdio: "pipe" });
  execSync("git -c commit.gpgsign=false commit -m 'Initial commit'", {
    cwd,
    stdio: "pipe",
  });

  const result = await ctx.client.getCheckoutDiff(cwd, { mode: "uncommitted" });

  expect(result.error).toBeNull();
  expect(result.files).toEqual([]);

  rmSync(cwd, { recursive: true, force: true });
}, 60000); // 1 minute timeout

test("returns error for non-git directory", async () => {
  const cwd = tmpCwd();
  // Don't initialize git - just a regular directory

  const result = await ctx.client.getCheckoutDiff(cwd, { mode: "uncommitted" });

  expect(result.files).toEqual([]);
  expect(result.error).toBeTruthy();
  expect(result.error?.code).toBe("NOT_GIT_REPO");

  rmSync(cwd, { recursive: true, force: true });
}, 60000); // 1 minute timeout

test(
  "returns repo info for git repo with branch and dirty state",
  async () => {
    const cwd = tmpCwd();

    // Initialize git repo
    const { execSync } = await import("child_process");
    execSync("git init -b main", { cwd, stdio: "pipe" });
    execSync("git config user.email 'test@example.com'", { cwd, stdio: "pipe" });
    execSync("git config user.name 'Test'", { cwd, stdio: "pipe" });

    // Create and commit a file
    const testFile = path.join(cwd, "test.txt");
    writeFileSync(testFile, "original content\n");
    execSync("git add test.txt", { cwd, stdio: "pipe" });
    execSync("git -c commit.gpgsign=false commit -m 'Initial commit'", {
      cwd,
      stdio: "pipe",
    });

    // Modify the file (makes repo dirty)
    writeFileSync(testFile, "modified content\n");

    // Create agent in the git repo
    const agent = await ctx.client.createAgent({
      provider: "codex",
      model: CODEX_TEST_MODEL,
      thinkingOptionId: CODEX_TEST_THINKING_OPTION_ID,
      cwd,
      title: "Git Repo Info Test",
    });

    expect(agent.id).toBeTruthy();
    expect(agent.status).toBe("idle");

    // Get checkout status
    const result = await ctx.client.getCheckoutStatus(cwd);

    // Verify repo info returned without error
    expect(result.error).toBeNull();
    expect(result.isGit).toBe(true);
    // macOS symlinks /var to /private/var, so we check containment
    expect(result.repoRoot).toContain("daemon-e2e-");
    expect(result.currentBranch).toBeTruthy();
    expect(result.isDirty).toBe(true);

    // Cleanup
    await ctx.client.deleteAgent(agent.id);
    rmSync(cwd, { recursive: true, force: true });
  },
  60000,
); // 1 minute timeout

test("returns clean state when no uncommitted changes", async () => {
  const cwd = tmpCwd();

  // Initialize git repo with clean state
  const { execSync } = await import("child_process");
  execSync("git init -b main", { cwd, stdio: "pipe" });
  execSync("git config user.email 'test@example.com'", { cwd, stdio: "pipe" });
  execSync("git config user.name 'Test'", { cwd, stdio: "pipe" });

  // Create and commit a file (no uncommitted changes)
  const testFile = path.join(cwd, "test.txt");
  writeFileSync(testFile, "content\n");
  execSync("git add test.txt", { cwd, stdio: "pipe" });
  execSync("git -c commit.gpgsign=false commit -m 'Initial commit'", {
    cwd,
    stdio: "pipe",
  });

  // Create agent in the git repo
  const agent = await ctx.client.createAgent({
    provider: "codex",
    model: CODEX_TEST_MODEL,
    thinkingOptionId: CODEX_TEST_THINKING_OPTION_ID,
    cwd,
    title: "Git Repo Info Clean Test",
  });

  expect(agent.id).toBeTruthy();

  // Get checkout status
  const result = await ctx.client.getCheckoutStatus(cwd);

  expect(result.error).toBeNull();
  expect(result.isGit).toBe(true);
  expect(result.isDirty).toBe(false);
  expect(result.currentBranch).toBeTruthy();

  // Cleanup
  await ctx.client.deleteAgent(agent.id);
  rmSync(cwd, { recursive: true, force: true });
}, 60000); // 1 minute timeout

test("returns isGit false for non-git directory", async () => {
  const cwd = tmpCwd();
  // Don't initialize git - just a regular directory

  // Create agent in a non-git directory
  const agent = await ctx.client.createAgent({
    provider: "codex",
    model: CODEX_TEST_MODEL,
    thinkingOptionId: CODEX_TEST_THINKING_OPTION_ID,
    cwd,
    title: "Git Repo Info Non-Git Test",
  });

  expect(agent.id).toBeTruthy();

  // Get checkout status - should return isGit: false
  const result = await ctx.client.getCheckoutStatus(cwd);

  expect(result.isGit).toBe(false);

  // Cleanup
  await ctx.client.deleteAgent(agent.id);
  rmSync(cwd, { recursive: true, force: true });
}, 60000); // 1 minute timeout
