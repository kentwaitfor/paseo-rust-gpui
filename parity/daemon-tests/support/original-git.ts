import type { ParsedDiffFile } from "@getpaseo/protocol/messages";

const checkout = await import(new URL("../utils/checkout-git.js", import.meta.resolve("@getpaseo/server")).href);

/** How the original reads a file of a commit, without a daemon. */
export const getCommitFileDiff: (commit: {
  cwd: string;
  sha: string;
  path: string;
}) => Promise<ParsedDiffFile | null> = checkout.getCommitFileDiff;
