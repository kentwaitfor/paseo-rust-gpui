# Parity checks

These checks show whether the Rust daemon behaves like the original Paseo daemon, release 0.22.4.
Thirteen scripted scenarios run against a daemon while a recorder saves every message in both
directions. The result is compared with recordings of the original.

Everything runs against Paseo's built-in `mock` provider, in temporary folders with their own home.
Nothing calls a paid model, and your own `~/.paseo` is never read or changed. On a Mac, every daemon runs in a
sandbox that keeps it away from your own Paseo and from the programs of AI providers. The scripts that open Paseo's app
or its web interface run in it as a whole.

## Run

Node 22.18 or later and git are needed. The terminal scenario expects `$` as the shell prompt.

```sh
npm ci
npm run check -- --daemon ../target/debug/paseo-daemon   # a new daemon against the recordings
npm run check                                            # the original against its own recordings
npm test                                                 # the checker itself, and the process contract
npm run capture                                          # record the original again
npm run check -- --runs 10                               # repeat the whole set
npm run speed                                            # start time, reply times and memory
npm run long-conversations -- --data <data> --daemon <program> --out <file>   # see below
npm run app-speed -- --app <path to the Paseo program>    # the desktop app itself, macOS only
npm run port-speed -- --app ../clients/target/release/paseo-app   # the port's app, see below
npm run screens -- web-wide                              # also web-phone; add --only <name> for one
npm run screens -- desktop --app <path to the Paseo program>
```

Linux and macOS have sets of their own, because the original behaves differently on them. A run uses the
set of the system it is on, and the macOS folders end in `-macos`.

Add scenario numbers to run only some, such as `npm run check -- 03 08`.

A daemon under test is configured only through the environment: `PASEO_LISTEN`, `PASEO_HOME` and the
other variables set in `src/daemon.ts`. It also has to offer the same `mock` provider as Paseo's
development mode, with the replies the scenarios use.

`speed`, `app-speed`, `port-speed`, `busy-speed` and `screens` need an otherwise idle machine. `app-speed` opens the app's window once per
repeat, with a profile, home and ports of its own (47630 and 47730). `screens` takes every screen twice, in light and dark,
and reports any that differ. It uses ports 47610 to 47615, and those plus 100 for the desktop app. On a new
machine, run `npx playwright install chromium` first. The pictures are not kept in the repository.

### Speed

`npm run speed` measures one daemon seven times. `npm run speed -- --pairs 10 --daemon <program> --out <file>` measures
the original and another daemon in turn, and changes which one goes first. Without `--daemon` it compares the original
with itself, which shows how much the numbers vary on their own. Add `--skip-terminal` for a daemon without terminals.
The top of `src/speed.ts` lists the other options.

`npm run port-speed` measures the port's app as `app-speed` measures the original: until the first picture and until the
list of workspaces, memory, the time between pictures while a long answer arrives, and how long a letter takes to show.
The app has to be built with `cargo build --release -p paseo-app --features paseo-ui/measure` in `clients`, because no
other build answers the questions of the test. Its window has to stay in front, so start nothing else meanwhile. The
result goes to `speed/`. If the original was measured on the same kind of processor, the two are compared: no middle
value of the port may be higher than the highest one of the original. Measure both on the same day.

`npm run busy-speed -- --app <program>` measures the same app with much open: three long chats, a long answer in markdown,
a large diff, a terminal with much output, a long file, and three panes that all receive an answer. It prints the time
between pictures, the time to draw one, memory, and how long a letter takes to show. Without `--app` it measures Paseo's
web app in a Chromium without a window. That draws in another way, so the two can only be compared roughly. `--only <scene>`
measures one of them. It uses port 47642.

On Linux the daemon runs in a control group of its own. The kernel then also counts the processor time of children that
have ended. Memory is the proportional set size, so shared pages count once. `highestAnonymousMb` is the highest
anonymous memory seen in ten looks a second. It leaves out program files, so it can be below the other values.
systemd has to hand over the control group first:

```sh
systemd-run --user --pipe --wait --same-dir -p Delegate=yes -p DelegateSubgroup=load -E PATH="$PATH" \
  npm run speed -- --pairs 10 --out speed.json
```

`npm run speed-check`, started in the same way, checks this against a program that knows what it used. macOS has no
control groups. The numbers there come from `ps`, which counts shared memory more than once.

### Long conversations

`npm run conversation-data -- --rows 10000 --out <data>` makes a home with one agent and a conversation of so many
rows, about 22 KB each and a quarter of them in the last turn. The original daemon makes the home, and its own storage
code adds the rows. The text is invented and always the same.

`npm run long-conversations -- --data <data> --daemon <program> --out <file>` then takes the original and another daemon
in turn. Each run gets a fresh copy of that home, opens the conversation as Paseo's app does, reads 20 older pages and
opens it 20 more times over new connections. Beside that it asks for the list of agents each second, which shows
whether the daemon still answers. Every page has a `digest`, so equal ones mean that both daemons said the same.

A daemon that crashes, refuses or takes longer than five minutes for a step is a result, and is saved as one. On Linux
start it like the other speed tests. A copy needs as much free space in the temporary folder as the data has.

## What is saved

`captures/paseo-0.22.4/<scenario>/` holds two raw recordings and `expected.json`, the masked result.
`capture` saves a scenario only if both recordings give the same result. `versions.json` lists the
versions used. The machine's name is left out of the recordings.

`npm run screens` writes `screens/`, which Git ignores: the pictures and the position of every named element.
`speed/` holds every measurement and
the machine it was taken on, so compare only with numbers from the same machine.

## What counts as the same

- Every field must match, except the ones listed in `src/rules.ts`. Each rule there names its fields
  and says why they vary. IDs become numbers in order of first use, so the same ID still has to turn
  up in the same places.
- Messages about one agent, one terminal or one request must keep their order. Order between those
  groups is not compared, because the original itself varies there.
- `src/allowances.ts` lets two differences pass, because the original has them on some machines: the kind of
  machine, and Git details in a list of workspaces that the recording was too early for.
- Streamed text and terminal output are joined first, because where they are cut depends on timing.
  Their timeline numbers are adjusted to match in `src/sequence.ts`. A missing piece still shows.

`npm test` damages the recordings on purpose, including one change to every field the daemon sends,
and fails if the checker overlooks any of them.

## Not covered

- A time that is well formed but wrong.
- How long anything takes. `npm run speed` measures it, but nothing compares it yet.
- The contents of the daemon's saved files. Only their names are compared.
- Real providers and the relay.
- The interfaces. `npm run screens` takes pictures of the original, but nothing compares the port with them yet.

`src/process.test.ts` and `src/commands.test.ts` are separate. They start the original daemon and check
`docs/process-contract.md` against it.
