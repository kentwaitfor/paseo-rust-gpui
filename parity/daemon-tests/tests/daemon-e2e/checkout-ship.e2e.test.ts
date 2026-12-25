// From Paseo 0.22.4, packages/server/src/server/daemon-e2e/checkout-ship.e2e.test.ts. Only the setup was changed: the
// daemon is a program here, the repository on GitHub is a folder that a stand-in for `gh` knows of, and the first two
// tests also push the new commit on main. Without that they fail with Paseo 0.22.4 too, which writes down that the
// worktree comes from origin's main and then compares and merges only that one.
// Paseo runs the first one only with an account on GitHub, and its last lines are older than Paseo 0.22.4, which also
// deletes the worktree when it is archived. Issue 393 lists the changed lines.
import { beforeEach, afterEach, describe, expect, test } from "vitest";
import { mkdtempSync, writeFileSync, rmSync, existsSync, realpathSync } from "fs";
import { tmpdir } from "os";
import path from "path";
import { execSync } from "child_process";

import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";
import { createGitHubRepository, type GitHubRepository } from "../../support/github-repository.ts";
import { createWorktree } from "../../support/original-worktrees.ts";

const CODEX_TEST_MODEL = "gpt-5.4-mini";
const CODEX_TEST_THINKING_OPTION_ID = "low";

function tmpCwd(prefix: string): string {
  return realpathSync(mkdtempSync(path.join(tmpdir(), prefix)));
}

function initGitRepo(repoDir: string): void {
  execSync("git init -b main", { cwd: repoDir, stdio: "pipe" });
  execSync("git config user.email 'paseo-test@example.com'", {
    cwd: repoDir,
    stdio: "pipe",
  });
  execSync("git config user.name 'Paseo Test'", {
    cwd: repoDir,
    stdio: "pipe",
  });
  writeFileSync(path.join(repoDir, "README.md"), "init\n");
  execSync("git add README.md", { cwd: repoDir, stdio: "pipe" });
  execSync("git -c commit.gpgsign=false commit -m 'Initial commit'", {
    cwd: repoDir,
    stdio: "pipe",
  });
}

describe("daemon checkout ship loop", () => {
  let ctx: DaemonTestContext;

  beforeEach(async () => {
    ctx = await createDaemonTestContext({ gh: true });
  });

  const timelineLength = async (agentId: string) =>
    (await ctx.client.fetchAgentTimeline(agentId, { projection: "canonical" })).entries.length;

  afterEach(async () => {
    await ctx.cleanup();
  }, 60000);

  test(
    "runs the full checkout ship loop via checkout RPCs",
    async () => {
      const repoDir = tmpCwd("checkout-ship-");
      let github: GitHubRepository | null = null;
      let agentId: string | null = null;

      try {
        initGitRepo(repoDir);

        const repoName = "checkout-ship";
        github = createGitHubRepository(ctx.daemon.gh, repoDir, repoName, "ship-loop-ready");
        execSync("git push -u origin main", { cwd: repoDir, stdio: "pipe" });

        const worktree = await createWorktree({
          source: { kind: "branch-off", baseBranch: "main", branchName: "ship-loop" },
          cwd: repoDir,
          worktreeSlug: "ship-loop",
          paseoHome: ctx.daemon.paseoHome,
        });

        const agent = await ctx.client.createAgent({
          provider: "codex",
          model: CODEX_TEST_MODEL,
          thinkingOptionId: CODEX_TEST_THINKING_OPTION_ID,
          cwd: worktree.worktreePath,
          title: "Checkout Ship Loop",
        });
        agentId = agent.id;

        const status = await ctx.client.getCheckoutStatus(worktree.worktreePath);
        expect(status.isGit).toBe(true);
        expect(status.isPaseoOwnedWorktree).toBe(true);
        expect(realpathSync(status.repoRoot ?? "")).toBe(realpathSync(worktree.worktreePath));
        if (status.isGit) {
          expect(status.baseRef).toBe("main");
        }

        execSync("git branch -m ship-loop-ready", {
          cwd: worktree.worktreePath,
          stdio: "pipe",
        });

        const updatedStatus = await ctx.client.getCheckoutStatus(worktree.worktreePath);
        expect(updatedStatus.currentBranch).toBe("ship-loop-ready");

        const readmePath = path.join(worktree.worktreePath, "README.md");
        writeFileSync(readmePath, "init\nship loop update\n");

        const diffUncommitted = await ctx.client.getCheckoutDiff(worktree.worktreePath, {
          mode: "uncommitted",
        });
        expect(diffUncommitted.error).toBeNull();
        expect(diffUncommitted.files.length).toBeGreaterThan(0);

        const timelineBeforeCommit = await timelineLength(agent.id);
        const commitResult = await ctx.client.checkoutCommit(worktree.worktreePath, {
          addAll: true,
        });
        expect(commitResult.error).toBeNull();
        expect(commitResult.success).toBe(true);
        const timelineAfterCommit = await timelineLength(agent.id);
        expect(timelineAfterCommit).toBe(timelineBeforeCommit);

        const diffAfterCommit = await ctx.client.getCheckoutDiff(worktree.worktreePath, {
          mode: "uncommitted",
        });
        expect(diffAfterCommit.files.length).toBe(0);

        const baseDiff = await ctx.client.getCheckoutDiff(worktree.worktreePath, {
          mode: "base",
          baseRef: "main",
        });
        expect(baseDiff.files.length).toBeGreaterThan(0);

        const timelineBeforePr = await timelineLength(agent.id);
        const prCreate = await ctx.client.checkoutPrCreate(worktree.worktreePath, {
          baseRef: "main",
        });
        expect(prCreate.error).toBeNull();
        expect(prCreate.url).toContain(repoName);
        const timelineAfterPr = await timelineLength(agent.id);
        expect(timelineAfterPr).toBe(timelineBeforePr);

        const prStatus = await ctx.client.checkoutPrStatus(worktree.worktreePath);
        expect(prStatus.error).toBeNull();
        expect(prStatus.githubFeaturesEnabled).toBe(true);

        const mergeResult = await ctx.client.checkoutMerge(worktree.worktreePath, {
          baseRef: "main",
          strategy: "merge",
          requireCleanTarget: true,
        });
        expect(mergeResult.error).toBeNull();
        expect(mergeResult.success).toBe(true);

        execSync("git push origin main", { cwd: repoDir, stdio: "pipe" });
        const statusAfterMerge = await ctx.client.getCheckoutStatus(worktree.worktreePath);
        expect(statusAfterMerge.isGit).toBe(true);
        if (statusAfterMerge.isGit) {
          expect(statusAfterMerge.baseRef).toBe("main");
          expect(statusAfterMerge.aheadBehind?.ahead ?? 0).toBe(0);
        }

        const baseDiffAfterMerge = await ctx.client.getCheckoutDiff(worktree.worktreePath, {
          mode: "base",
          baseRef: "main",
        });
        expect(baseDiffAfterMerge.files.length).toBe(0);

        const worktreeList = await ctx.client.getPaseoWorktreeList({
          cwd: repoDir,
        });
        expect(worktreeList.error).toBeNull();
        expect(
          worktreeList.worktrees.some(
            (entry) =>
              entry.worktreePath === worktree.worktreePath &&
              entry.branchName === "ship-loop-ready",
          ),
        ).toBe(true);

        const archiveResult = await ctx.client.archivePaseoWorktree({
          worktreePath: worktree.worktreePath,
        });
        expect(archiveResult.error).toBeNull();
        expect(archiveResult.success).toBe(true);

        const worktreeListAfter = await ctx.client.getPaseoWorktreeList({
          cwd: repoDir,
        });
        expect(
          worktreeListAfter.worktrees.some((entry) => entry.worktreePath === worktree.worktreePath),
        ).toBe(false);
        expect(existsSync(worktree.worktreePath)).toBe(false);

        const remainingAgents = await ctx.client.fetchAgents();
        expect(remainingAgents.entries.some((entry) => entry.agent.id === agent.id)).toBe(false);
      } finally {
        if (agentId) {
          await ctx.client.deleteAgent(agentId).catch(() => undefined);
        }
        github?.remove();
        rmSync(repoDir, { recursive: true, force: true });
      }
    },
    180000,
  );

  test("merge-from-base and push RPCs work with a local origin remote", async () => {
    const repoDir = tmpCwd("checkout-merge-from-base-");
    let agentId: string | null = null;

    try {
      initGitRepo(repoDir);

      const remoteDir = path.join(repoDir, "remote.git");
      execSync(`git init --bare -b main ${remoteDir}`, { stdio: "pipe" });
      execSync(`git remote add origin ${remoteDir}`, { cwd: repoDir, stdio: "pipe" });
      execSync("git push -u origin main", { cwd: repoDir, stdio: "pipe" });

      const worktree = await createWorktree({
        source: { kind: "branch-off", baseBranch: "main", branchName: "merge-from-base" },
        cwd: repoDir,
        worktreeSlug: "merge-from-base",
        paseoHome: ctx.daemon.paseoHome,
      });

      const agent = await ctx.client.createAgent({
        provider: "codex",
        model: CODEX_TEST_MODEL,
        thinkingOptionId: CODEX_TEST_THINKING_OPTION_ID,
        cwd: worktree.worktreePath,
        title: "Merge From Base Test",
      });
      agentId = agent.id;

      const status = await ctx.client.getCheckoutStatus(worktree.worktreePath);
      expect(status.isGit).toBe(true);
      if (status.isGit) {
        expect(status.hasRemote).toBe(true);
        expect(status.baseRef).toBe("main");
      }

      // Advance local main, but leave the agent branch behind it.
      execSync("git checkout main", { cwd: repoDir, stdio: "pipe" });
      writeFileSync(path.join(repoDir, "base.txt"), "base update\n");
      execSync("git add base.txt", { cwd: repoDir, stdio: "pipe" });
      execSync("git -c commit.gpgsign=false commit -m 'base update'", {
        cwd: repoDir,
        stdio: "pipe",
      });
      const baseCommit = execSync("git rev-parse HEAD", { cwd: repoDir, stdio: "pipe" })
        .toString()
        .trim();
      execSync("git push origin main", { cwd: repoDir, stdio: "pipe" });

      // Add a commit on the agent branch.
      writeFileSync(path.join(worktree.worktreePath, "feature.txt"), "feature\n");
      const commitResult = await ctx.client.checkoutCommit(worktree.worktreePath, {
        message: "feature commit",
        addAll: true,
      });
      expect(commitResult.error).toBeNull();
      expect(commitResult.success).toBe(true);

      const mergeFromBase = await ctx.client.checkoutMergeFromBase(worktree.worktreePath, {
        baseRef: "main",
        requireCleanTarget: true,
      });
      expect(mergeFromBase.error).toBeNull();
      expect(mergeFromBase.success).toBe(true);

      // Verify the agent branch now contains the base commit.
      execSync(`git merge-base --is-ancestor ${baseCommit} HEAD`, {
        cwd: worktree.worktreePath,
        stdio: "pipe",
      });

      const pushResult = await ctx.client.checkoutPush(worktree.worktreePath);
      expect(pushResult.error).toBeNull();
      expect(pushResult.success).toBe(true);
    } finally {
      if (agentId) {
        await ctx.client.deleteAgent(agentId).catch(() => undefined);
      }
      rmSync(repoDir, { recursive: true, force: true });
    }
  }, 90000);

  test("checkout RPCs return NOT_GIT_REPO for non-git directories", async () => {
    const cwd = tmpCwd("checkout-ship-non-git-");
    let agentId: string | null = null;

    try {
      const agent = await ctx.client.createAgent({
        provider: "codex",
        model: CODEX_TEST_MODEL,
        thinkingOptionId: CODEX_TEST_THINKING_OPTION_ID,
        cwd,
        title: "Checkout Non-Git",
      });
      agentId = agent.id;

      const status = await ctx.client.getCheckoutStatus(cwd);
      expect(status.isGit).toBe(false);

      const diff = await ctx.client.getCheckoutDiff(cwd, {
        mode: "uncommitted",
      });
      expect(diff.error?.code).toBe("NOT_GIT_REPO");

      const commit = await ctx.client.checkoutCommit(cwd, {
        message: "Should fail",
        addAll: true,
      });
      expect(commit.error?.code).toBe("NOT_GIT_REPO");
    } finally {
      if (agentId) {
        await ctx.client.deleteAgent(agentId).catch(() => undefined);
      }
      rmSync(cwd, { recursive: true, force: true });
    }
  }, 60000);
});
