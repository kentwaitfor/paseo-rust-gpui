# Contributing

Thank you for your interest. The project is early and one person maintains it, so please talk first and code later.

## How a change gets in

1. **Open an issue** with the bug or proposal form.
2. **Wait for the `accepted` label.** Only the maintainer adds it. A pull request without an accepted issue is
   normally closed unread, however good it is.
3. **Open a pull request** that links the issue and makes that one change. There is no size limit.
4. **The maintainer approves the test run, reviews and decides.** No change from anybody else is
   merged without that approval. Every
   merge is a squash merge through the merge queue, and `main` keeps only the pull request's title.

## What fits

The port copies the behavior of Paseo 0.22.4 first. Improvements wait until the port passes its comparison tests.
[The plan](docs/port-plan.md) and [the scope list](docs/scope/README.md) say what is in and when.

These need the maintainer's agreement in the issue before you change them:

- the recordings in `parity/captures`, the masking rules in `parity/src/rules.ts` and the comparison tests
- the scope list
- `.github` and `scripts`
- new dependencies

A lasting choice about how the port is built also gets [a decision record](docs/adr/README.md).

## Before you open a pull request

```sh
git fetch origin main
node scripts/check.mjs
```

It runs the checks that your changes call for. [docs/checks.md](docs/checks.md) explains them. A fix needs a test
that fails without it.

## Titles, commits and descriptions

- Give the pull request a short, plain title in the form `fix: accept early Git details`. The usual starts are `feat`,
  `fix`, `docs`, `test`, `refactor`, `ci` and `build`. Add `!`, as in `feat!:`, when something people rely on stops
  working.
- Leave `CHANGELOG.md` and the version alone. The maintainer updates them [for each release](docs/releases.md).
- Everything you push or post here is public at once. Leave out keys, PINs, passwords and other secrets, names, email
  addresses, folder paths, private links, and notes about somebody's accounts or machine. A check searches the title,
  the description and every commit, authors included, but it finds only some of this. Commit with your
  [GitHub no-reply address](https://docs.github.com/en/account-and-profile/how-tos/email-preferences/setting-your-commit-email-address).
- Do not list an AI assistant as an author or add "Generated with" text.

## Rules for the code

- Do not copy code from Zed's `editor`, `terminal`, `markdown` or `ui` crates. They are GPL-3.0-or-later. GPUI
  itself is Apache-2.0.
- If you adapt code from elsewhere, say so in the pull request and add it to `THIRD_PARTY_NOTICES.md`.
- Connect to AI providers only in ways the vendor allows. Never read, store or reuse a provider's sign-in tokens.
- Leave private details out of code, recordings and text: names, home folders, email addresses and keys.

## Work done with AI

It is welcome. You are responsible for it: read all of it, run the checks, and be able to explain it. Coding
agents should read [AGENTS.md](AGENTS.md), which also names the skills they should use here.

## License

By contributing, you agree that your contribution is licensed under [Apache-2.0](LICENSE), as section 5 of the
license describes.
