# Scope list

**Status: approved by the maintainer on 24 December 2026.** Agents writing port code may not change it. Any change
needs the maintainer's approval.

[`scope.tsv`](scope.tsv) gives every one of the 777 end-to-end test files in Paseo 0.22.4 a phase, or
leaves it out with a reason. `upstream-e2e-files.txt` is the plain list it was made from. The sorting
comes from reading each file's name and test titles, and searching its code. The tests were not run.

## Columns

- **daemon**: the phase in which the Rust daemon must pass the test. Phase numbers are those of
  `docs/port-plan.md`.
- **client**: the phase in which the GPUI client must show the same behavior.
- **how**: the work needed before the test can check the port.
- **note**: the reason, or a limit.

In the two phase columns, `out` means the port leaves it out, and `-` means the column does not apply.

| `how` | Meaning |
| --- | --- |
| `as is` | The test talks to a separate daemon. Changing the helper that starts it should be enough |
| `adapter` | The test starts the daemon inside its own process. It needs an adapter that starts a program, and stand-in agent programs |
| `rewrite` | The test also reaches into TypeScript objects. Keep the scenario, write the setup again |
| `live` | The test needs a paid provider, a GitHub account or the hosted relay. It never decides whether a phase is done |
| `script` | A desktop or phone script. The scenario is repeated against the GPUI app |

## The Rust daemon

| Phase | Files that decide the phase | Live files |
| --- | --- | --- |
| 1. First agent | 107 | 33 |
| 2. Providers | 62 | 43 |
| 3. Daily use | 222 | 8 |
| 3.5. More of the daemon | 61 | 1 |
| 7. Breadth | 24 | 13 |

Some files have single tests which need more than the phase of the file builds.
[`later-tests.tsv`](later-tests.tsv) moves these tests to the phase that builds what they need. A test that passes
earlier is taken off that list. The other tests of those files still decide the phase of the file. No test was dropped.

OpenCode 1 is left out for now, by the maintainer's decision of 25 December 2026. The port runs OpenCode 2 only, so tests
that Paseo runs with both versions count with OpenCode 2.

| From | To Phase 3.5 | To Phase 7 |
| --- | --- | --- |
| Phase 1 | 25 | 3 |
| Phase 2 | 7 | 16 |

Browser tests that need nothing special from the daemon are in Phase 3, because that is when it first
serves Paseo's web app every day.

Switching an agent to another provider stays in Phase 2. The browser tests of
`packages/app/e2e/browser/provider-switching.spec.ts` are in Phase 3.5 only because their setup needs a plugin.
`packages/server/src/server/provider-switching.e2e.test.ts` still decides Phase 2, and the port adds a
test of switching in the app that needs no plugin.

## The GPUI client

| Phase | Files |
| --- | --- |
| 4. Shared screens and desktop | 291 |
| 5. iOS | 55 |
| 6. Browser only | 3 |
| 7. Breadth | 55 |

Screens for narrow widths are in Phase 4, because the shared screens are built for them from the start.

## Left out

118 files have no phase at all:

- 49 Android scripts, 17 website files, and 1 Windows test
- 26 notes, pictures and fixtures, and 1 empty placeholder, which are not tests
- 6 checks of how React Native draws the terminal, and 5 tests of Electron itself or its package
- 8 tests of the `paseo` command's own code, which the port keeps as it is
- 3 tests of a client against a daemon older than 0.22.4
- 2 that only concern Paseo's Expo developer tools

## Choices this makes

The plan already settled these: voice, Hub, outside MCP access and other providers wait until Phase 7, and the Claude
and Codex usage meters are left out because they reuse sign-in tokens.

The in-app browser of the desktop app was in Phase 7 at first. The maintainer moved it to Phase 4. Schedules were in
Phase 7 too. The maintainer moved the daemon's part to Phase 3, and their screens stay in Phase 7. The Node host for
Paseo's built-in plugins was in Phase 3 at first. The maintainer moved it to Phase 7, because Phases 1 to 3 work
without it.

On 26 December 2026 the maintainer moved a part of the daemon's work forward from Phase 7 to Phase 3.5, which follows
Phase 3. It is built in this order: connected hosts, the Node host with first the built-in and then the third-party
plugins, and tools with which agents use the browser of Paseo's desktop app. The screens of the port's own apps for them
stay where they were.

The plan did not mention these at first. The maintainer chose Phase 7 for all of them, and later moved 1
and 5 to Phase 3.5:

1. **Connected hosts**: reaching one daemon through another, and network tunnels such as Tailscale.
2. **App languages other than English.**
3. **In-app updates** and release channels.
4. **Updates of the daemon** that it installs itself.
5. **Tools with which agents use a browser.**
6. **Usage of accounts**, as the providers' plans count it.

Plugin screens stay open until decision 6 is made. They are in Phase 7 until then.
