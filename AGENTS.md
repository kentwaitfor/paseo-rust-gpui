# Rules for coding agents

Read [docs/port-plan.md](docs/port-plan.md) for the plan, [docs/test-design.md](docs/test-design.md) for how the port
is compared with the original, and [docs/findings.md](docs/findings.md) for what the trials showed.

## What you may not do without the maintainer's agreement

- Change the recordings in `parity/captures`, the masking rules, the comparison tests or `docs/scope`.
- Merge, or push to `main`. See "Merging".
- Make a tag or a release.
- Run a live AI provider. It uses somebody's plan or money.
- Weaken, skip or delete a test or a check.

## The user's own Paseo

It may be running on the same machine. Never write to `~/.paseo`, stop its daemon, or use port 6767. The port's own
home is `~/.paseo-rs`, at `127.0.0.1:6869`. Tests use temporary folders and ports of their own.

## Code

- A new crate, or a new file in a folder that many parts share, needs a line in
  [the map of Paseo's code and ours](docs/upstream/README.md). `node scripts/upstream-map.mjs` says which.
- Split the work by domain. A domain does not depend on another one, on GPUI, or on any vendor or storage.
- Add a port only where there are two or more real implementations, or where a test needs a stand-in.
- Match Paseo 0.22.4 first, faults included. Improve in a separate, later change.
- Never edit `crates/paseo-protocol/src/generated` by hand. Use `tools/protocol-gen`.
- Do not copy code from Zed's GPL crates. Record adapted code in `THIRD_PARTY_NOTICES.md`.

## Providers

- Start the vendor's unmodified program and let it handle sign-in. Never read, store or reuse its tokens.
- Use only what the vendor allows. If Paseo's way breaks a vendor's terms, leave the feature out and record it in the
  scope list, with the maintainer's agreement.
- Do not copy Paseo's removal of the marker that says the Agent SDK started `claude`.

## Commits and pull requests

- One change per pull request. There is no size limit.
- Show the exact title and description to the person you work for before you push. Open pull requests ready for review,
  because drafts get no checks.
- The title is what `main` keeps, so make it short and plain, in the form `fix: accept early Git details`. The usual
  starts are `feat`, `fix`, `docs`, `test`, `refactor`, `ci` and `build`. Add `!`, as in `feat!:`, when something
  people rely on stops working.
- Leave `CHANGELOG.md` and the version alone. They change only when a release is prepared, as
  [docs/releases.md](docs/releases.md) describes.
- Commit messages and pull request text follow "Public text" below. Commit with a GitHub no-reply address.
- Do not credit an AI assistant: no co-author line, and no "Generated with" text. This also holds for commits on a
  branch, because a squash merge copies their co-authors to `main`.

## Merging

Every merge is a squash merge through GitHub's merge queue, and its message is only the pull request's title. Before
you add a pull request to the queue, show the maintainer the exact title. A yes covers only that title and that change.
Never go around the queue.

## Skills

These three belong to this repository. Use them here, also if you have others for the same job. If your tool does not
load them by itself, read the file.

- [open-pull-request](.agents/skills/open-pull-request/SKILL.md) for every pull request
- [report-issue](.agents/skills/report-issue/SKILL.md) for every issue
- [record-decision](.agents/skills/record-decision/SKILL.md) for lasting decisions about how the port is built, which are
  kept in [docs/adr](docs/adr/README.md). You may propose one. Only the maintainer decides

## Before you say it is done

Run `node scripts/check.mjs`. New checks go in `CHECKS_IN_ORDER` in that file, not in a workflow.

## Public text

Everything on GitHub is public at once: branches, files, titles, descriptions, comments, commit messages and check
logs. Write all of it for the public, and read it again before you push or post. Leave out:

- keys, PINs, passwords, tokens and any other secret
- anything that identifies a person: names, email addresses, home folders and folder paths
- private links and "Requested by" lines
- notes about somebody's accounts, plan limits or machine

The `private-details` check finds only some of this. If a secret was pushed, tell the maintainer at once, because it has
to be replaced. Deleting it is not enough.
