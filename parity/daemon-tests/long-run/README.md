# The long run

It works a daemon hard for about an hour and looks for what a short test cannot show: what grows, what stays behind,
and what clients see wrongly. It is not part of the usual checks, because it takes long and its numbers need a person.

```bash
cargo build --release -p paseo-daemon
cd parity/daemon-tests
nice node sandbox.mjs "$(which node)" long-run/run.ts --daemon ../../target/release/paseo-daemon --out /tmp/long-run-ours
nice node sandbox.mjs "$(which node)" long-run/run.ts --out /tmp/long-run-original
```

The first run is of this daemon, the second one of the published Paseo 0.22.4. Run one after the other. For a short try, add
`--minutes 2 --round 40`. The same `--seed` gives much the same work, but not in the same order.

Everything is in folders for temporary files, and the agents are stand-ins: no program of an AI provider starts, and the
sandbox lets nothing reach another machine.

## What it does

A round is three minutes of work, and then a rest. During the work, all of this goes on at the same time:

- agents that start, answer, are canceled or interrupted, wait, and are archived or deleted
- three agents that stay for the whole run
- worktrees that are made, used by an agent or a terminal, and archived, some of them in the middle of a turn
- terminals with 40,000 lines of output
- clients that lose their connection in the middle and come back
- changes of files and Git from outside

A few times, the program that holds the terminals is ended, and the daemon is restarted or ended as in a crash. In the first
half of the run the daemon itself is left alone, because growth only shows while one process goes on.

## What it says

`samples.jsonl` has a line for each rest: memory, open files, threads and processes of the daemon, its use of the processor while
nothing happens, the size of what it saved and logged, and how long requests took. Programs of agents are counted apart.

`problems.json` has what must never happen, with its count and first case:

- a client heard something else than what is saved, or text was lost or repeated
- a client that listens all the time knows other agents or workspaces than one that asks
- after a restart or a crash, something else is saved than before
- a request failed, or a turn did not end as it should
- programs or temporary files are left at the end

After a crash, programs of agents that go on are only counted and ended. A daemon ends an OpenCode server that a crash left
behind, but only if it still has the name of the program that was started, and the stand-in has another one.
`leftover-servers.e2e.test.ts` tests that part.

The program exits with 1 if there is any.
