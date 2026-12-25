import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { git } from "./git-work.ts";

const CREATED_AT = "2026-08-07T00:00:00.000Z";

export interface SiblingWorktrees {
  projectId: string;
  /** The folders. The workspace of the first one is `ws-sibling-0`. */
  siblings: string[];
}

/** Makes worktrees of a repository, and leaves them as the workspaces in the home of a daemon that starts later. */
export function saveSiblingWorktrees(
  repoRoot: string,
  worktreesRoot: string,
  paseoHomeRoot: string,
  count: number,
): SiblingWorktrees {
  const projectId = "proj-fanout-repro";
  const siblings: string[] = [];
  const workspaces = Array.from({ length: count }, (_, index) => {
    const branch = `sibling-${index}`;
    const cwd = join(worktreesRoot, branch);
    git(repoRoot, ["worktree", "add", "--quiet", "-b", branch, cwd, "HEAD"]);
    siblings.push(cwd);
    return {
      workspaceId: `ws-sibling-${index}`,
      projectId,
      cwd,
      kind: "worktree",
      displayName: branch,
      title: null,
      branch,
      worktreeRoot: cwd,
      baseBranch: "main",
      isPaseoOwnedWorktree: false,
      mainRepoRoot: repoRoot,
      createdAt: CREATED_AT,
      updatedAt: CREATED_AT,
      archivedAt: null,
      autoArchivedChangeRequestUrl: null,
      pinnedAt: null,
    };
  });
  const project = {
    projectId,
    rootPath: repoRoot,
    kind: "git",
    displayName: "repo",
    projectKey: null,
    customName: null,
    customIconRevision: null,
    createdAt: CREATED_AT,
    updatedAt: CREATED_AT,
    archivedAt: null,
  };
  const folder = join(paseoHomeRoot, ".paseo", "projects");
  mkdirSync(folder, { recursive: true });
  writeFileSync(join(folder, "projects.json"), JSON.stringify([project]));
  writeFileSync(join(folder, "workspaces.json"), JSON.stringify(workspaces));
  return { projectId, siblings };
}
