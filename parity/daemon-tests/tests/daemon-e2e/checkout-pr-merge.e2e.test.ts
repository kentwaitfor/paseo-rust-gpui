// From Paseo 0.22.4, packages/server/src/server/daemon-e2e/checkout-pr-merge.e2e.test.ts. Only the setup was changed: the
// daemon is a program here, and the repository on GitHub is a folder that a stand-in for `gh` knows of. What the test
// asked GitHub about the merge is what the stand-in was told to do. Paseo runs this test only with an account on GitHub, and
// its last lines are older than Paseo 0.22.4, which also deletes the worktree when it is archived. Issue 393
// lists the changed lines.
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { execSync } from "child_process";
import { existsSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "fs";
import { tmpdir } from "os";
import path from "path";

import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";
import { createGitHubRepository, type GitHubRepository } from "../../support/github-repository.ts";
import { createWorktree as createWorktreePrimitive } from "../../support/original-worktrees.ts";
import type { PullRequestMergeable } from "@getpaseo/protocol/messages";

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

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => {
    setTimeout(resolve, ms);
  });
}

async function pollForMergeable(
  ctx: DaemonTestContext,
  worktreePath: string,
): Promise<number | undefined> {
  const deadline = Date.now() + 30000;
  let lastMergeable: PullRequestMergeable = "UNKNOWN";

  while (Date.now() < deadline) {
    const prStatus = await ctx.client.checkoutPrStatus(worktreePath);
    expect(prStatus.error).toBeNull();
    expect(prStatus.githubFeaturesEnabled).toBe(true);
    expect(prStatus.status).not.toBeNull();

    if (prStatus.status?.mergeable === "MERGEABLE") {
      return prStatus.status.number;
    }

    lastMergeable = prStatus.status?.mergeable ?? "UNKNOWN";
    await sleep(1500);
  }

  throw new Error(`Timed out waiting for GitHub PR to become MERGEABLE; last=${lastMergeable}`);
}

function readFetchedFile(repoDir: string, filePath: string): string {
  return execSync(`git show FETCH_HEAD:${filePath}`, { cwd: repoDir }).toString();
}

describe("daemon checkout PR merge loop", () => {
  let ctx: DaemonTestContext;

  beforeEach(async () => {
    ctx = await createDaemonTestContext({ gh: true });
  });

  afterEach(async () => {
    await ctx.cleanup();
  }, 60000);

  test(
    "squash-merges a GitHub PR via checkout RPCs",
    async () => {
      const repoDir = tmpCwd("checkout-pr-merge-");
      let github: GitHubRepository | null = null;
      let agentId: string | null = null;
      let worktreePath: string | null = null;

      try {
        initGitRepo(repoDir);

        const repoName = "checkout-pr-merge";
        github = createGitHubRepository(ctx.daemon.gh, repoDir, repoName, "merge-pr-squash");
        execSync("git push -u origin main", { cwd: repoDir, stdio: "pipe" });

        const worktree = await createWorktreePrimitive({
          cwd: repoDir,
          worktreeSlug: "merge-pr-squash",
          source: {
            kind: "branch-off",
            baseBranch: "main",
            branchName: "merge-pr-squash",
          },

          paseoHome: ctx.daemon.paseoHome,
        });
        worktreePath = worktree.worktreePath;

        const agent = await ctx.client.createAgent({
          provider: "codex",
          model: CODEX_TEST_MODEL,
          thinkingOptionId: CODEX_TEST_THINKING_OPTION_ID,
          cwd: worktree.worktreePath,
          title: "Checkout PR Merge",
        });
        agentId = agent.id;

        writeFileSync(path.join(worktree.worktreePath, "feature.txt"), "squash merge\n");

        const commitResult = await ctx.client.checkoutCommit(worktree.worktreePath, {
          message: "Add squash merge fixture",
          addAll: true,
        });
        expect(commitResult.error).toBeNull();
        expect(commitResult.success).toBe(true);

        const pushResult = await ctx.client.checkoutPush(worktree.worktreePath);
        expect(pushResult.error).toBeNull();
        expect(pushResult.success).toBe(true);

        const prCreate = await ctx.client.checkoutPrCreate(worktree.worktreePath, {
          title: "Add squash merge fixture",
          body: "Created by the checkout PR merge e2e test.",
          baseRef: "main",
        });
        expect(prCreate.error).toBeNull();
        expect(prCreate.url).toContain(repoName);
        expect(prCreate.number).not.toBeNull();

        if (prCreate.number === null) {
          throw new Error("checkoutPrCreate returned success without a PR number");
        }
        const prNumber = prCreate.number;

        const mergeablePrNumber = await pollForMergeable(ctx, worktree.worktreePath);
        expect(mergeablePrNumber).toBe(prNumber);

        const mergeResult = await ctx.client.checkoutPrMerge(worktree.worktreePath, {
          method: "squash",
        });
        expect(mergeResult.error).toBeNull();
        expect(mergeResult.success).toBe(true);

        const merges = ctx.daemon.gh.calls().filter(({ args }) => args[1] === "merge");
        expect(merges.map(({ args }) => args)).toEqual([["pr", "merge", String(prNumber), "--squash"]]);

        execSync("git fetch origin main", {
          cwd: repoDir,
          stdio: "pipe",
        });
        execSync("git merge-base --is-ancestor main FETCH_HEAD", {
          cwd: repoDir,
          stdio: "pipe",
        });
        expect(readFetchedFile(repoDir, "feature.txt")).toBe("squash merge\n");

        const archiveResult = await ctx.client.archivePaseoWorktree({
          worktreePath: worktree.worktreePath,
        });
        expect(archiveResult.error).toBeNull();
        expect(archiveResult.success).toBe(true);
        expect(existsSync(worktree.worktreePath)).toBe(false);

        const remainingAgents = await ctx.client.fetchAgents();
        expect(remainingAgents.entries.some((entry) => entry.agent.id === agent.id)).toBe(false);
        agentId = null;
      } finally {
        if (worktreePath) {
          await ctx.client.archivePaseoWorktree({ worktreePath }).catch(() => undefined);
        }
        if (agentId) {
          await ctx.client.deleteAgent(agentId).catch(() => undefined);
        }
        github?.remove();
        rmSync(repoDir, { recursive: true, force: true });
      }
    },
    180000,
  );
});
