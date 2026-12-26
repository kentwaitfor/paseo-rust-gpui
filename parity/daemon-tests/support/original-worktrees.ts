const { createWorktree: create, getPaseoWorktreesRoot: rootOf } = await import(
  new URL("../utils/worktree.js", import.meta.resolve("@getpaseo/server")).href
);
const { readPaseoWorktreeMetadata: read } = await import(
  new URL("../utils/worktree-metadata.js", import.meta.resolve("@getpaseo/server")).href
);

/** How the original makes a worktree, without a daemon. */
export const createWorktree: (options: {
  cwd: string;
  source: { kind: "branch-off"; baseBranch: string; branchName: string };
  worktreeSlug: string;
  paseoHome: string;
}) => Promise<{ worktreePath: string }> = create;

/** What the original wrote down about a worktree. */
export const readPaseoWorktreeMetadata: (folder: string) => Promise<{ baseRef?: string } | null> = read;

/** The folder where the original makes the worktrees of a repository. */
export const getPaseoWorktreesRoot: (repository: string, paseoHome: string) => Promise<string> = rootOf;
