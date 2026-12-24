#!/usr/bin/env node
// Fails if the merge queue holds somebody else's change that the maintainer has not approved. GitHub's own review rule
// asks who merges, not who wrote the change, and the maintainer is exempt from it. This one has no exemptions.
//
// It needs GITHUB_REPOSITORY, GH_TOKEN, and QUEUE_REF: the queue's branch, `gh-readonly-queue/main/pr-12-<commit>`.

import path from "node:path";
import { pathToFileURL } from "node:url";

const MAINTAINER = "kentwait";

/** The number of the pull request that a branch of the queue is for. */
export function pullRequestOf(ref) {
  const number = /(?:^|\/)gh-readonly-queue\/.+\/pr-(\d+)-[0-9a-f]+$/.exec(ref ?? "")?.[1];
  if (!number) throw new Error(`Not a branch of the merge queue: ${ref}`);
  return Number(number);
}

/** Whether the change is the maintainer's, or the maintainer's last verdict approves its newest commit. */
export function isApproved({ author, head, reviews }) {
  if (author === MAINTAINER) return true;
  const verdict = reviews
    .filter(({ user, state }) => user?.login === MAINTAINER && ["APPROVED", "CHANGES_REQUESTED", "DISMISSED"].includes(state))
    .at(-1);
  return verdict?.state === "APPROVED" && verdict.commit_id === head;
}

async function get(route) {
  const response = await fetch(`https://api.github.com/repos/${process.env.GITHUB_REPOSITORY}/${route}`, {
    headers: { accept: "application/vnd.github+json", authorization: `Bearer ${process.env.GH_TOKEN}` },
  });
  if (!response.ok) throw new Error(`GitHub answered ${response.status} for ${route}`);
  return response.json();
}

async function main() {
  const number = pullRequestOf(process.env.QUEUE_REF);
  const { user, head } = await get(`pulls/${number}`);
  const reviews = [];
  for (let page = 1, batch; page === 1 || batch.length === 100; page++) {
    batch = await get(`pulls/${number}/reviews?per_page=100&page=${page}`);
    reviews.push(...batch);
  }
  if (isApproved({ author: user?.login, head: head.sha, reviews })) {
    console.log(`Pull request ${number} is the maintainer's or approved.`);
  } else {
    console.error(`Pull request ${number} needs the maintainer's approval of its newest commit.`);
    process.exitCode = 1;
  }
}

if (import.meta.url === pathToFileURL(path.resolve(process.argv[1] ?? "")).href) await main();
