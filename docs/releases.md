# Versions and releases

The port's version mirrors the Paseo version it matches, with a suffix for the port's own progress. The first one is
**0.22.4-alpha.1**: the first try at matching Paseo 0.22.4. All crates share one version, set in the main `Cargo.toml`.

## How a version is made

| Part | Meaning | When it changes |
| --- | --- | --- |
| `0.22.4` | The Paseo version that the port matches | Only when the port moves to another Paseo version |
| `alpha`, `beta`, `rc` | How far the port is | `alpha` until the daemon is ready for daily use, which is the goal of Phase 3 of [the plan](port-plan.md). `beta` until the clients are ready too. `rc` for a last trial |
| `.1` | The port's own count | With every release. It starts at 1 again when a part before it changes |

- The port never raises a number of `0.22.4` for its own changes, because Paseo may use that version itself. A fix in
  the port is the next `alpha`, and moving to Paseo 0.22.5 would give `0.22.5-alpha.1`.
- A plain `0.22.4` would say that the port matches Paseo 0.22.4 in full. Until the maintainer decides that, every
  version has a suffix.
- The numbers sort in this order in [Semantic Versioning](https://semver.org/#spec-item-11) and in Cargo:
  `0.22.4-alpha.1`, `0.22.4-alpha.2`, `0.22.4-alpha.10`, `0.22.4-beta.1`, `0.22.4-rc.1`, `0.22.4`, `0.22.5-alpha.1`.
- The version doesn't show whether an update breaks something. The changelog says so, under "Breaking".

Write the project's name with the version, as in "paseo-rust-gpui 0.22.4-alpha.1", so that nobody takes it for Paseo's.

## Pull requests

They change neither the version nor `CHANGELOG.md`, so they don't conflict there. The title is what the changelog is
written from later: `feat` is something new, `fix` is a fix, and a `!`, as in `feat!: move the settings file`, marks
something people rely on that stops working.

## Making a release

Only the maintainer decides to release.

1. Read the titles on `main` since the last tag, and write what matters to users into `CHANGELOG.md`, in plain words,
   under the new version and its date. Leave out changes that only matter inside the project.
2. Set the version in the main `Cargo.toml`, and run `cargo check` so that `Cargo.lock` follows.
3. Open a pull request with only that, titled like `build: release 0.22.4-alpha.1`.
4. After the merge and a good nightly run, tag that commit `v0.22.4-alpha.1`. Only the maintainer can make release
   tags, and a published version is never changed. A mistake gets a new version.
5. Make a GitHub release from the tag, with the same text as the changelog. Mark it as a pre-release while the version
   has a suffix.

## Trying a package

`node scripts/package.mjs` makes the packages of the desktop app, Sanpo, for the machine that it runs on, in
`target/package`: a disk image on a Mac with one of Apple's chips, and a `.deb` and a `.tar.gz` on Linux. On Linux it
needs `dpkg-dev`. They are not signed, so they are for trying only. `node scripts/try-package.mjs <folder>` starts the
daemon of one with a made-up home folder.

A program needs at least the C library that it was built with. So the Linux packages that people get have to be made on
Ubuntu 22.04, as Paseo's are, and the script warns on a newer system. GitHub has free runners for that, also with arm64.

A crate that brings no license text stops the script. Take the text from the crate's own repository, at the commit that
its package names, and add it to `licenses`.
