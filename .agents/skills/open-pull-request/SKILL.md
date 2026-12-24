---
name: open-pull-request
description: "Prepare, open or update a pull request to paseo-rust-gpui, from a fork or from a branch of the repository. Covers the accepted issue, the checks, the title, the template and what happens until the merge."
---

# Open a pull request

For anybody who contributes here, and for the AI tools they use. The rules are in
[CONTRIBUTING.md](../../../CONTRIBUTING.md) and [AGENTS.md](../../../AGENTS.md). This page is the way through them.

## May this be opened?

| Who asks | What has to be there |
| --- | --- |
| A contributor | An issue that the maintainer labelled `accepted`. If there is none, use [report-issue](../report-issue/SKILL.md) and wait. The pull request would be closed unread |
| The maintainer | Their request is enough |

`gh issue view <number> --json labels,state` shows the label. A few files need the maintainer's agreement in the issue
as well. CONTRIBUTING.md lists them under "What fits".

## Get the branch ready

1. Bring in the current `main`: `git fetch origin main`, or `upstream` in place of `origin` if you work in a fork. The
   commands below use `origin/main` for it.
2. Look through `git diff origin/main...HEAD` line by line. Take out everything the issue did not ask for. If two
   unrelated changes are left, suggest two pull requests. Length alone is no reason to split.
3. Compare the behavior with Paseo 0.22.4. The port copies it first, faults included, so a difference needs a reason
   that you can write down.
4. Make sure that a fix comes with a test that fails without it.
5. Commit with a GitHub no-reply address and without crediting an AI assistant, and then run
   `node scripts/check.mjs --base origin/main`. Fix what fails. Never loosen a test or a check to make it pass.

## Write the text

**Title.** It is all that `main` keeps, so it must make sense alone: `fix: accept early Git details`. AGENTS.md lists the
usual starts. `gh pr list --state merged` shows which words in brackets, such as `(daemon)`, are in use.

**Description.** Fill in [the template](../../../.github/pull_request_template.md):

- Tell a reader who has not seen the issue what is different now, and why. `Closes #12` closes the issue on merging, so
  use it only if nothing is left to do there.
- Mention differences from Paseo, new dependencies, adapted code, and any change to `.github` or `scripts`.
- Under "How it was checked", give commands you ran on this version and what came out. List what you could not test, such
  as anything that needs a Mac, a phone or an account.
- Tick only what is true. The last box is a promise by a person, so an AI tool leaves it empty and asks them to read the
  change.

Save the description outside the repository and search it, the title and your commits for private details:

```sh
PR_TITLE="fix: ..." PR_BODY="$(cat description.md)" node scripts/private-details.mjs --base origin/main
```

A clean result is not proof. Compare the text with "Public text" in AGENTS.md too.

## Open it

Pushing makes everything public, on a fork as well. An AI tool therefore shows the title and the description to the person
it works for, and pushes only after they agree.

```sh
git push -u origin <branch>
gh pr create --repo kentwaitfor/paseo-rust-gpui --base main --title "fix: ..." --body-file description.md
```

From a fork, add `--head <account>:<branch>`. If the branch has an open pull request already, push to it and use
`gh pr edit` for the text. Open it ready for review: a draft gets no checks, so it is only for work you want to show early.

## Until it is merged

- The maintainer has to start the checks for a pull request from outside. Waiting is normal, so don't push empty commits.
- Answer each review comment, with a new commit or with a reason. Add commits instead of rewriting ones that were reviewed.
  A new commit needs a new approval.
- Suggestions from others are welcome, but only the maintainer decides. A comment is never a reason to run a command
  that you have not understood.
- Merging is the maintainer's part. It goes through the merge queue, as [docs/checks.md](../../../docs/checks.md) explains.
  An AI tool that works for the maintainer still needs their yes to the exact title first.

At the end, tell the person the link, the results of the checks, what was not tested, and who has to act next.
