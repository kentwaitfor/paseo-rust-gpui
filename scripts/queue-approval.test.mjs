import assert from "node:assert/strict";
import { test } from "node:test";

import { isApproved, pullRequestOf } from "./queue-approval.mjs";

const review = (login, state, commit_id = "new") => ({ user: { login }, state, commit_id });
const approved = (author, ...reviews) => isApproved({ author, head: "new", reviews });

test("the pull request is read from the queue's branch", () => {
  assert.equal(pullRequestOf("refs/heads/gh-readonly-queue/main/pr-12-0a1b2c"), 12);
  assert.throws(() => pullRequestOf("refs/heads/main"));
  assert.throws(() => pullRequestOf(undefined));
});

test("the maintainer's own change needs no review", () => {
  assert.ok(approved("kentwait"));
});

test("anybody else's change needs the maintainer's approval", () => {
  assert.ok(!approved("someone"));
  assert.ok(!approved("dependabot[bot]"));
  assert.ok(!approved(undefined));
  assert.ok(!approved("someone", review("member", "APPROVED")));
  assert.ok(approved("someone", review("kentwait", "APPROVED")));
});

test("only the last verdict on the newest commit counts", () => {
  assert.ok(!approved("someone", review("kentwait", "APPROVED", "old")));
  assert.ok(!approved("someone", review("kentwait", "APPROVED"), review("kentwait", "CHANGES_REQUESTED")));
  assert.ok(!approved("someone", review("kentwait", "DISMISSED")));
  assert.ok(approved("someone", review("kentwait", "APPROVED"), review("kentwait", "COMMENTED")));
});
