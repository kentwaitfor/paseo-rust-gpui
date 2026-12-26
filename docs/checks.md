# Checks

Each place tests something the others don't.

| Place | What runs |
| --- | --- |
| Your machine, before opening a pull request | `node scripts/check.mjs`: the checks that the changed files call for |
| Pull request, on Linux | The same script. Drafts wait until they are marked ready, and a new push cancels the old run |
| Merge queue | The same script, on the pull request together with the latest `main` and everything ahead of it in the queue. Nothing, if exactly those files passed before |
| `main`, after a merge | Nothing, if a run passed on exactly the same files, as the queue's does. Otherwise the same as a pull request |
| Every night at 03:17 in Japan, if `main` changed since the last good run | Every check on Linux x86-64, the Rust tests on Linux arm64, and the tests with Chromium on Linux x86-64 |

Run the script yourself before opening a pull request. There is no Git hook, so unfinished work can be pushed
without waiting.

```sh
node scripts/check.mjs                 # what changed since origin/main, uncommitted work included
node scripts/check.mjs --list          # only name the checks
node scripts/check.mjs all             # everything
node scripts/check.mjs --only test     # one of them
```

On a machine with eight or more cores, the checks of the daemon, the clients and `parity` run side by side.

It needs Node 22.18 or later and Rust. `git fetch origin main` first, so that it compares with the current `main`.

## How it decides

- `CHECKS_IN_ORDER` in `scripts/check.mjs` says which files call for which check. **Add new checks there**, not
  in a workflow, so that every machine and GitHub stay the same.
- A changed crate also tests the crates that depend on it. A change to `Cargo.lock`, `Cargo.toml` or the
  recordings tests all of them. A change to `scripts`, the workflows or the actions runs every check.
- `private-details` always runs. It fails on home folder paths, private Claude links, email addresses and
  common kinds of keys. It searches the files, the new commits and, on GitHub, the pull request's title and
  description. There it also refuses "Requested by" lines and credits to an AI assistant. If it finds a
  made-up test value, change the value so that it is plainly fake.
- The clients in `clients` have a lock file and checks of their own. A change to `crates/paseo-protocol` or
  `crates/paseo-screen` runs both theirs and the daemon's. `client-lint` also builds them for the browser if Rust's `wasm32-unknown-unknown` target is
  installed. On GitHub's Linux machines it installs the libraries that GPUI needs, `libfontconfig-dev`,
  `libxkbcommon-dev` and `libxkbcommon-x11-dev`. `client-original` compares the clients with the original client and daemon.
- `daemon-random` plays the same made-up actions on the original daemon and on ours, and compares what a client can read.
  It always makes up the same 24 series. For a longer run by hand, see [the daemon tests](../parity/daemon-tests/README.md).
- The program that runs Chromium, in `browser`, has a lock file and checks too. `browser-lint` needs none of Chromium's
  files. `browser-test` downloads up to 320 MB and starts Chromium, so it runs only at night and when `--only` names it.
  [browser/README.md](../browser/README.md) says what your machine needs for it.
- `upstream-map` always runs. It fails if a file here has no place in [the map of Paseo's code and ours](upstream/README.md),
  and says which line to add.
- `decisions` checks the form of [the decision records](adr/README.md): the name, the status, the headings and the links.
- The comparison tool's own tests run on Linux only, because they read both systems' recordings anyway.

## When the nightly run fails

It opens an issue named "Nightly checks are failing", assigned to the maintainer, with the failed parts and what was
merged since the last good run. The next good run closes it. Fix or undo the cause before merging unrelated work.

GitHub can drop a scheduled run, so a merge starts one if the last is over three days old. It can also be started
by hand from the repository's Actions page.

## The merge queue

`main` only takes changes from GitHub's merge queue. Once the maintainer has approved a pull request's title,
`gh pr merge <number>` adds it. The queue merges in order. A pull request that fails or conflicts drops out, and the
next ones are tested again without it.

The maintainer's own pull requests need no review. Everybody else's need the maintainer's approval of their newest
commit, members of the organization and Dependabot included. `scripts/queue-approval.mjs` checks that in the queue, so
it holds even when the maintainer's own sign-in adds the pull request.

The queue writes the message on `main` itself: the pull request's title and nothing else. It ignores any other text.

## How `main` knows what was tested

A squash merge makes a new commit, but Git gives identical files the same tree ID. A run that passes saves an
artifact named `passed-<tree ID>` for 30 days, and later runs look for it. Only
artifacts from this repository's own branches count, because a pull request from a fork can change the workflow
and save anything under that name.

## The build caches

GitHub keeps the compiled libraries of others for the daemon and for the clients, and the packages of npm, in a cache each. A
run loads only those that its checks can use, as `caches` in `CHECKS_IN_ORDER` says. Our own crates are left out, because
Cargo compiles them again after every checkout. Together the caches have to stay well below the 10 GB that GitHub
gives for free. Above that it deletes some.

Only the nightly run saves them, also after a failed check, under names made from the lock files, and only if there is
none yet with that name. It starts without them, so that nothing old collects in them. Other runs use the newest there
is, and compile what is missing.
After a change to the cached folders no older cache fits, so start the nightly run by hand. Restoring and saving have to
name the same folders: `.github/actions/setup` and `nightly.yml`.

## Pull requests from forks

Their runs get a read-only token and no secrets, and a maintainer has to approve each run. Read the changes to
`.github` and `scripts` before approving one. Never use `pull_request_target`, and never attach a personal
machine as a runner.

## Not on GitHub

Speed measurements, screenshots, live provider runs and a real iPhone. They need a Mac, a phone or an account.

## Updates of dependencies

Dependabot looks once a month and puts the updates of each part into one pull request. Security fixes don't wait for
that. It leaves `parity` alone, because that folder holds the original Paseo 0.22.4 and everything it runs with.
Security alerts for `parity` still show, and those packages run only in tests. `tools/protocol-gen` keeps its versions
of `@getpaseo/protocol` and `zod` for the same reason, and new major versions of its other packages are made by hand.
