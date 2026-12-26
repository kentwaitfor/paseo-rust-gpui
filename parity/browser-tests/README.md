# Paseo's browser tests

These are Paseo 0.22.4's own Playwright tests of its web app, run against another daemon. The tests come from Paseo's
source and are not copied here. The helper that starts a daemon for each test is changed in three places, so that the
daemon can come from outside and real providers are off. `prepare.ts` shows them.

## Run

You need Node 22.18 or later, git, and about 6 GB for Paseo's source and packages.

```sh
(cd .. && npm ci)                          # the original daemon and the `paseo` command
npm run prepare-paseo                      # once: gets Paseo's source, and builds its web app
cargo build --locked -p paseo-daemon --manifest-path ../../Cargo.toml
npm test                                   # the files that decide phase 3, on both daemons
npm test -- sidebar-help composer-focus    # only these files
npm test -- --phase 2                      # the files of another phase
npm test -- --original                     # only the original, to check the tests themselves
npm test -- --daemon <program>             # another daemon
```

The end of the output lists what fails, in three parts:

| List | Meaning | Counts |
| --- | --- | --- |
| Fail until a later phase | `docs/scope/later-tests.tsv` moves the test to a phase after the chosen one | No |
| Fail on the original too | The test says nothing about the other daemon. Often it needs the internet, or a program that is not there | No |
| FAIL | The original passes, and the other daemon does not | Yes: the command ends with 1 |

Skipped tests need a setting that Paseo's own setup leaves off too.

Run the tests on a machine with nothing else to do. Many wait for a time limit, so a busy machine makes them fail. Before
you trust a failure, run its file alone.

## What the tests can reach

- Each daemon gets folders and a port of its own, all temporary. Your own Paseo is not touched.
- The `PATH` has `node`, `npm`, `npx` and the system's folders, but none of the providers' programs. This also covers
  the tests that start a daemon in their own way.
- Every real provider is off, unless a test sets it up itself. Paseo's own `mock` provider does the work.
- On a Mac, Codex and OpenCode are on, with the [stand-ins](../daemon-tests/stand-ins) of the daemon tests as their programs.
  The sandbox refuses the installed ones. They make about 25 more tests pass.
- On a Mac, everything runs in [`sandbox.mjs`](../daemon-tests/sandbox.mjs): it reaches nothing but localhost, and not your own
  Paseo or provider sign-ins. On Linux there is no sandbox, so do not run the tests where such sign-ins are.

`npm run test:self` checks the runner.
