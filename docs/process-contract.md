# Process contract

What other programs expect of the daemon besides messages: how it starts and stops, the files it leaves,
its web routes, and the variables it reads and passes on. It describes Paseo 0.22.4.

Everything here was read in the source. The section "Checked by running it" says what was also seen on a
running 0.22.4 daemon. The port matches all of it except the points under "Where the port differs".

## Where the port differs

- Data folder `~/.paseo-rs` and address `127.0.0.1:6869`, in place of `~/.paseo` and `127.0.0.1:6767`.
- `paseo-daemon start`, `stop`, `restart` and `status` take the place of the same commands of `paseo daemon`, for a
  daemon on this machine only: `--host` and `PASEO_HOST` are refused, and `--format` has no `yaml`. Without a command,
  `paseo-daemon` does what `paseo daemon run` does.
- `paseo daemon stop`, `restart` and `status` work with the port if `--home` or `PASEO_HOME` names its data folder.
  `paseo daemon start` starts Paseo's own daemon, also on that folder. Paseo's app starts a fixed script inside its own
  package too, so it cannot start the port. It can connect to a port daemon that is already running.
- The messages between supervisor and worker are private to the daemon. The port may use another form, but
  must keep the behaviour described here.
- `paseo-daemon import` copies projects and chats from Paseo's data folder, or from the one after `--from`. It only
  reads there, asks before it copies, and adds only what the port does not have. Both daemons must be stopped.
  A copied workspace uses the same code folder as before, so archiving it in one app can delete the folder for both.
  Don't use one chat in both apps at the same time.
- Windows rules are left out.

## Two processes

The supervisor (title `Paseo Supervisor`) owns the lock file and starts a worker (title `Paseo Daemon`) that
does the work. The worker runs in its own process group.

| Event | Result |
| --- | --- |
| The worker crashes: nonzero exit, or a signal other than SIGTERM | A new worker starts. Terminals stay open |
| The worker exits before it was ever ready | The supervisor exits with 1 |
| The worker exits cleanly without being asked | The supervisor exits with the same code |
| The worker reports a fatal fault | The supervisor exits with 1 and does not start another |
| SIGTERM or SIGINT to the supervisor | Everything stops and terminals close |
| The supervisor loses the lock file to another daemon | It shuts down |
| The worker has not stopped 10 seconds after being asked | Its whole process tree is killed |
| The supervisor dies | The worker exits by itself. It checks each second for a closed channel, a changed parent, or 3.5 seconds without the once-a-second heartbeat |

The worker also ends itself with 1 if its own shutdown takes over 10 seconds.

Options for the worker: `--relay`, `--no-relay`, `--relay-use-tls`, `--no-mcp`, `--no-inject-mcp`,
`--web-ui`, `--no-web-ui`.

## Lock file: `paseo.pid`

JSON in the data folder. The supervisor creates it, and creation fails if the file exists.

| Field | Type |
| --- | --- |
| `pid` | The supervisor's process number, above 0 |
| `startedAt`, `hostname` | text |
| `uid` | number |
| `listen` | text, or null until the worker is ready |
| `ownerEndpoint`, `bootId` | text, optional |
| `serverId` | text or null, optional |
| `desktopManaged` | optional. True when `PASEO_DESKTOP_MANAGED=1` |
| `heartbeat` | only `true`, optional |

- `listen` and `serverId` go back to null, and `ownerEndpoint` is removed, while no worker is ready. So a
  `listen` value means "ready".
- `pid` and `startedAt` together identify one daemon. Both must match before a program signals it.
- With `heartbeat`, the owner refreshes the file's modified time every 30 seconds.
- A lock from an earlier boot is abandoned, even if its process number is in use. Linux compares `bootId`.
  Elsewhere `startedAt` is compared with the boot time, allowing 5 seconds.
- Readers retry 10 times, 50 ms apart. A file that is still empty has no owner.
- A second daemon fails with `Another Paseo daemon is already running (PID …, started …)`.

## Owner socket

- Path: `$XDG_RUNTIME_DIR/paseo/owner-<hash>.sock`, or `<tmp>/paseo-<uid>/owner-<hash>.sock`. The hash is
  the first 16 hex characters of the SHA-256 of the resolved data folder path.
- Paths over 103 bytes move to `/tmp/paseo-<uid>/`.
- The folder has mode 0700 and must belong to the user. The socket has mode 0600.
- An old socket is removed only if it refuses connections and is still the same file. Anything there that is
  not a socket is refused.
- Only a connection on this socket counts as the owner. Headers and addresses do not.

## Address

- Forms: `host:port`, a bare port (on `127.0.0.1`), `unix://…`, or a path starting with `/` or `~`.
- More TCP addresses can follow, separated by commas. Each needs a real port, not 0. One that fails is tried again
  every 2 seconds.
- Order: command option, `PASEO_LISTEN`, `daemon.listen` in the config, then `127.0.0.1` with `PORT` or 6767.

## Web routes

Checks run in this order. Paths and answers are the same on every address.

1. **Host name.** 403 `{"error":"Invalid Host header"}` unless it is `localhost`, `*.localhost`, an IP
   address, or allowed by `daemon.hostnames`, `PASEO_HOSTNAMES` or `PASEO_ALLOWED_HOSTS`. `true` allows any.
   A name with a leading dot also covers its subdomains. The owner socket skips this check.
2. **Outside MCP server** at `/mcp` and `/oauth/*`, when enabled. It has its own sign-in.
3. **Origin.** Allowed origins get the CORS headers: the configured ones, `*`, `paseo://app`, the daemon's own
   address, and any loopback name on the same port. Others get no headers. `OPTIONS` always gets 204.
4. **`POST /api/terminal-activity`.** Checked by the terminal's own token.
5. **The web app's files**, when enabled.
6. **Password.** `Authorization: Bearer <password>`. 401 `Unauthorized`, or 429
   `Too many authentication attempts`. Not needed on the owner socket, or for the health and download routes.
   The agents' MCP route does its own check. A password with a space in it never works in this header.

| Route | Answer |
| --- | --- |
| `GET /api/health` | `status: "ok"` and `timestamp` |
| `GET /api/status` | `status: "server_info"`, `serverId`, `hostname`, `version`, optional `machineKind`, `listen`, `passwordConfigured`, `passwordManagedByEnv` |
| `GET /api/files/download?token=` | The file. 400 without a token, 403 for a bad one, 404 if missing. A token works once |
| `POST`, `GET`, `DELETE /_internal/mcp/agents` | Tools for agents. Needs the agent's own token, the owner socket, or the password |

### WebSocket: `/ws`

- 503 while the daemon is starting or stopping, 403 for a host name or origin that is not allowed. A program
  that sends no origin is accepted.
- The password goes in the `Authorization` header or in the subprotocol `paseo.bearer.<password>`.
  Close code 4401 means a wrong password, 1013 means too many attempts.
- Frames the client sends while the password is checked are kept, not lost.

### Password

Two passwords are checked at a time and 16 more wait. Any beyond that get 429 or 1013 at once. After three
wrong ones in a row, each further check waits first: 0.5 seconds, doubling to at most 5. A right password, or
60 seconds without a wrong one, ends the waiting. There is no lockout.

Stored in the config as a bcrypt hash of cost 12. At most 72 bytes. `PASEO_PASSWORD` wins over the config, and
the daemon then reports it as managed by the environment. A `PASEO_PASSWORD` of only spaces stops the start.

## Commands

A failed command writes its error to stderr and exits with 1. `--json` gives the error as JSON with a `code`.

| Command | What it does to the daemon |
| --- | --- |
| `daemon start` | Starts it in the background, in the data folder, and waits up to 600 seconds for `listen`. Reports `started` or `already_running` |
| `daemon run` | The same in the foreground, for services. It keeps the daemon settings in the environment |
| `daemon stop` | SIGTERM to the supervisor, then waits 15 seconds. `--force` then kills the tree and waits 3 more. `--keep-terminals` asks over the connection instead, and cannot be combined with `--force` |
| `daemon restart` | Replaces only the worker, and confirms the new one. Keeps terminals unless `--kill-terminals` |
| `daemon reload` | Reads the config again. Returns `appliedPaths`, `restartRequiredPaths` and `overrideControlledPaths`. A fault in the config is refused with 1, and the daemon runs on |
| `daemon status` | `localDaemon` is `running`, `not_ready` or `stopped`. All three exit with 0. `stop` without a daemon does too, with `not_running` |
| `daemon set-password` | Applies at once |
| `daemon pair` | Works without a running daemon. Exits with 1 and `RELAY_DISABLED` when the relay is off, in a flat JSON object instead of under `error` |

Codes: `DAEMON_NOT_RUNNING`, `DAEMON_REPLACED`, `DAEMON_NOT_READY`, `DAEMON_START_FAILED`,
`DAEMON_STATE_READ_FAILED`, `STOP_NOT_CONFIRMED`, `STOP_NO_GRACEFUL_CHANNEL`, `INVALID_STOP_OPTIONS`,
`RESTART_NOT_CONFIRMED`, `INVALID_TIMEOUT`, `INVALID_OPTIONS`, `REMOVED_LAUNCH_OPTION`, `PASSWORD_*`.

## How the desktop app manages a daemon

- While none runs, it reads the lock file itself. Otherwise it runs `paseo daemon status --home … --json`.
- It starts one with `PASEO_DESKTOP_MANAGED=1` and `PASEO_CLI`, and waits 30 seconds. A slower start is not an
  error.
- It stops only a daemon that it started in this session, or one the user confirmed by process number and
  start time. The exception is an app update or a version mismatch, which replaces any daemon marked
  `desktopManaged`. Only those two keep terminals open.
- It shows the last 100 lines of `<data folder>/daemon.log`, even if the config moves the log.

## Data folder

Found from `PASEO_HOME`, or `~/.paseo`. It is private to the user.

| Path | Holds |
| --- | --- |
| `config.json` | Settings, `version: 1`. A byte order mark is accepted. An unknown key in a checked section stops the start |
| `cli-client-id` | The `paseo` command's own id |
| `server-id` | `srv_` and 12 characters. `PASEO_SERVER_ID` overrides it |
| `daemon-keypair.json` | Relay keys |
| `worker-owner-endpoint.json` | The owner socket, for older supervisors |
| `paseo.db` | SQLite: timelines, message queue, subscriptions, MCP server |
| `agents/<folder>/<id>.json` | One file for each agent |
| `agent-requests/`, `creations/`, `schedules/` | Work in progress and schedules |
| `projects/` | `projects.json`, `workspaces.v2.json`, labels, icons |
| `uploads/`, `paseo-attachments/`, `desktop-attachments/`, `plans/`, `workspaces/`, `worktrees/` | Files users can read back |
| `plugins/`, `plugin-settings/`, `cache/`, `runtime/` | Plugins, provider catalog, helper processes |
| `terminal-worker/`, `terminal-worker.log` | Terminal workers, with their secrets |
| `hosts.json`, `push-tokens.json` | Connected hosts and notification tokens |
| `daemon.log` | The log. It rotates |

Clients may never read `local-credential*`, `daemon-keypair.json*`, `hub-relationship*`,
`hub-credentials.json*`, `hosts.json*` or `terminal-worker/`, not even as the owner. Other files outside the
"read back" row need owner rights.

The log is one JSON object on each line, at level `info`. `PASEO_LOG_FORMAT` and `log.file.path` change that.
Authorization and WebSocket protocol headers are blanked. A failed start writes a fatal line there and to
stderr.

## Environment variables

### Settings the daemon reads

`daemon start` and the desktop app remove these first, so a value in the user's shell has no effect. Only
`daemon run` keeps them. Yes/no values accept `1`, `true`, `yes`, `on` and `0`, `false`, `no`, `off`.

- **Address and access:** `PASEO_LISTEN`, `PORT`, `PASEO_HOSTNAMES`, `PASEO_ALLOWED_HOSTS`,
  `PASEO_CORS_ORIGINS`, `PASEO_TRUSTED_PROXIES`, `PASEO_PASSWORD`, `PASEO_APP_BASE_URL`
- **Relay:** `PASEO_RELAY_ENABLED`, `PASEO_RELAY_ENDPOINT`, `PASEO_RELAY_PUBLIC_ENDPOINT`,
  `PASEO_RELAY_USE_TLS`, `PASEO_RELAY_PUBLIC_USE_TLS`
- **Web app:** `PASEO_WEB_UI_ENABLED`, `PASEO_WEB_UI_DIST_DIR`
- **Log:** `PASEO_LOG`, `PASEO_LOG_LEVEL`, `PASEO_LOG_FORMAT`, `PASEO_LOG_CONSOLE_LEVEL`,
  `PASEO_LOG_CONSOLE_FORMAT`, `PASEO_LOG_FILE_LEVEL`, `PASEO_LOG_FILE_PATH`, `PASEO_LOG_FILE_ROTATE_SIZE`,
  `PASEO_LOG_FILE_ROTATE_COUNT`, `PASEO_LOG_ROTATE_SIZE`, `PASEO_LOG_ROTATE_COUNT`, `MCP_DEBUG`
- **Git and plugins:** `PASEO_GIT_CONCURRENCY`, `PASEO_GIT_MAX_PROCESSES_PER_SECOND`,
  `PASEO_GIT_MAX_PROCESS_CONCURRENCY`, `PASEO_PLUGIN_REGISTRY`
- **Dictation and voice:** `PASEO_DICTATION_*`, `PASEO_VOICE_*`, `PASEO_LOCAL_MODELS_DIR`,
  `OPENAI_STT_BASE_URL`, `OPENAI_TTS_BASE_URL`, `STT_MODEL`, `STT_CONFIDENCE_THRESHOLD`, `TTS_MODEL`,
  `TTS_VOICE`
- **No longer used, with a warning:** `PASEO_SERVICE_PROXY_*`

Always kept: `PASEO_HOME`, `PASEO_SERVER_ID`, `PASEO_CLI`, `PASEO_NODE_ENV`, and the user's provider keys.
Always removed: `PASEO_HOST`.

Without any setting, the relay is on at `relay.paseo.sh:443`, the web app is off, and only loopback is a
trusted proxy.

### Passed on

| To | Variables |
| --- | --- |
| Agents | `PASEO_AGENT_ID`, `PASEO_AGENT_CWD`, `PASEO_WORKSPACE_ID` |
| Terminals | `PASEO_TERMINAL_ID`, `PASEO_ACTIVITY_TOKEN`, `PASEO_TERMINAL_ACTIVITY_URL`, `PASEO_HOOK_CLI`, `PASEO_WORKSPACE_ID` |
| Worktree setup and cleanup | `PASEO_SOURCE_CHECKOUT_PATH`, `PASEO_ROOT_PATH`, `PASEO_WORKTREE_PATH`, `PASEO_BRANCH_NAME`, `PASEO_WORKTREE_PORT` |
| Workspace services | `PASEO_PORT`, `PASEO_URL`, and `PASEO_SERVICE_<NAME>_PORT` and `_URL` for each of the others |
| A service's port script | `PASEO_WORKSPACE_ID`, `PASEO_BRANCH_NAME`, `PASEO_WORKTREE_PATH` |

The hooks that Paseo installs in agent programs run only when `PASEO_TERMINAL_ID` is set.

Never passed on: `PASEO_NODE_ENV`, `PASEO_DESKTOP_MANAGED`, `PASEO_SUPERVISED`, `ELECTRON_RUN_AS_NODE`,
`ELECTRON_NO_ATTACH_CONSOLE`, `ESBUILD_BINARY_PATH`.

## Checked by running it

`process.test.ts` and `commands.test.ts` in `parity/src` check these on a throwaway 0.22.4 daemon, with its own
home folder and a port the system picks. All 18 tests passed on an Apple silicon Mac on 24 December 2026. Linux has not
been tried.

- The lock file's `pid`, `listen`, `serverId` and `heartbeat`, and how `listen` clears while a worker restarts
- The owner socket's name and modes, and that it needs no password
- The routes, the password, host names, origins and WebSocket close code 4401
- A second daemon on one folder, a killed worker, a killed supervisor, an abandoned lock, and SIGTERM
- A `PASEO_PASSWORD` of only spaces
- `start`, `stop`, `restart`, `reload`, `status` and `pair`, with and without a daemon, and refused options
- A terminal and its screen outliving `daemon restart`, and `daemon stop --keep-terminals` followed by a start
- `run` staying in the foreground and taking `PASEO_PASSWORD` from the environment
- `set-password` refusing without a terminal to type in, and while `PASEO_PASSWORD` is set
- Status 429 and close code 1013 when many wrong passwords arrive at once
- `PASEO_LISTEN` from the shell having no effect on `daemon start`
- The variables a terminal gets, except `PASEO_HOOK_CLI`, and three it must not get
- An unknown key in `daemon.relay` stopping the start

Everything else is only read in the source. That includes setting a password, the
desktop app's part, further addresses, and what agents and worktrees are given.
