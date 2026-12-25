// A repository that daemons take for one on GitHub. It is in a folder, and only the stand-in for `gh` knows of it.
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import type { HostProgramStandIn } from "./host-program-stand-in.ts";

export interface GitHubRepository {
  fullName: string;
  /** The address for `origin`. Git takes it to the folder if `clone` knows of it. */
  url: string;
  remove(): void;
}

/** Makes it `origin` of a clone. It can get one pull request, for `branch`, which can only be squashed. */
export function createGitHubRepository(gh: HostProgramStandIn, clone: string, name: string, branch: string): GitHubRepository {
  const folder = mkdtempSync(path.join(tmpdir(), "github-repository-"));
  const git = (...args: string[]) => execFileSync("git", args, { cwd: clone, stdio: "pipe" });
  git("init", "-q", "--bare", "-b", "main", folder);
  const [fullName, owner] = [`team/${name}`, { login: "team" }];
  const url = `https://github.com/${fullName}.git`;
  git("config", `url.${folder}.insteadOf`, url);
  git("remote", "add", "origin", url);

  const opened = `api -X POST repos/${fullName}/pulls`;
  const view = {
    number: 1,
    url: `https://github.com/${fullName}/pull/1`,
    title: branch,
    baseRefName: "main",
    headRefName: branch,
    headRefOid: "1".repeat(40),
    updatedAt: "2026-01-01T00:00:00Z",
    headRepositoryOwner: owner,
    statusCheckRollup: [],
  };
  const open = { ...view, state: "OPEN", mergedAt: null, mergeable: "MERGEABLE" };
  const merged = { ...view, state: "MERGED", mergedAt: "2026-01-02T00:00:00Z", mergeable: "UNKNOWN" };
  const facts = { squashMergeAllowed: true, pullRequest: { mergeStateStatus: "CLEAN" } };
  const squash = `git -c user.name=T -c user.email=t@example.com commit-tree ${branch}^{tree} -p main -m "${branch} (#1)"`;
  gh.answer(
    { to: "api --hostname github.com --silent user" },
    { to: "repo view", json: { owner, name, parent: null, defaultBranchRef: { name: "main" } } },
    { to: "pr list", json: [] },
    { to: "pr view", fails: "no pull requests found" },
    { to: "pr view", json: open, after: opened },
    { to: "pr view", json: merged, after: "pr merge 1" },
    { to: "api graphql", json: { data: { repository: facts } } },
    { to: opened, json: { html_url: view.url, number: 1 } },
    { to: "pr merge 1 --squash", runs: `cd "${folder}" && git update-ref refs/heads/main "$(${squash})"` },
  );
  return { fullName, url, remove: () => rmSync(folder, { recursive: true, force: true }) };
}
