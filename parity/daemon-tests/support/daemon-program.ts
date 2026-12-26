import { createHash } from "node:crypto";
import { existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { chmod, mkdir, mkdtemp, realpath, rm, symlink, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { Daemon, type DaemonProgram, originalDaemon } from "../../src/daemon.ts";
import { withoutProviders } from "../../src/programs.ts";
import { claudeEnv, startModel } from "../stand-ins.mjs";
import { CLOSED_NETWORK } from "./closed-network.ts";
import { CodexStandIn, isRunning } from "./codex-stand-in.ts";
import { HostProgramStandIn } from "./host-program-stand-in.ts";

const STAND_INS = path.join(import.meta.dirname, "..", "stand-ins");
/** Programs that Paseo looks for. Without a stand-in they must not be found, not even the user's own. */
const NOT_INSTALLED = ["opencode", "copilot", "cursor-agent", "pi", "omp", "agy", "gemini"];

/** Each start of `claude`, with its process id and arguments. */
const CLAUDE_STARTS = "claude-starts.log";
/** The same for the real `opencode`. */
const OPENCODE_STARTS = "opencode-starts.log";
/** Each Git command of the daemon: its folder, a tab and its arguments. */
const GIT_COMMANDS = "git-commands.log";
/** The programs of code hosts. */
const HOST_PROGRAMS = ["gh", "glab", "tea"] as const;
/** While this file exists, `git fetch` of the daemon does not begin. */
const HELD_FETCH = "hold-git-fetch";

/** The daemon under test: the program in PARITY_DAEMON, or the original. */
export function daemonUnderTest(): DaemonProgram {
  const program = process.env.PARITY_DAEMON;
  if (!program) return originalDaemon();
  return { name: path.basename(program), command: program, args: [], cwd: path.dirname(program) };
}

function withOpenFiles(program: DaemonProgram, limit: number): DaemonProgram {
  const script = 'ulimit -Sn "$0" && exec "$@"';
  return { ...program, command: "/bin/sh", args: ["-c", script, String(limit), program.command, ...program.args] };
}

export interface TestDaemonOptions {
  /** Start the original, whatever the daemon under test is. */
  original?: boolean;
  /** Whether agents get the daemon's own tools. They do by default. */
  mcpEnabled?: boolean;
  /** A home folder and a folder for the agents that the test keeps and removes itself. */
  paseoHomeRoot?: string;
  workDir?: string;
  /** Install the real `claude`, with a scripted model. */
  claude?: boolean;
  /** Settings for agents, as in config.json. */
  agentSettings?: { resumeOnStartup?: boolean; resumePrompt?: string };
  /** The user's settings for providers, as in config.json. */
  providerOverrides?: Record<string, object>;
  /** Install the plugin in stand-ins/timeline-plugin, which is also a provider. */
  timelinePlugin?: boolean;
  /** More settings for config.json. */
  config?: { daemon?: object; [key: string]: unknown };
  /** Install the real `codex` in PARITY_CODEX, with this as its config.toml. It has to name a scripted model. */
  codexSettings?: string;
  /** Install the real `opencode` in PARITY_OPENCODE. The provider's settings have to name a scripted model. */
  realOpenCode?: boolean;
  /** Install a stand-in for `opencode`. */
  opencode?: boolean;
  /** Install a stand-in for GitHub's `gh`. Without it there is none, not even the user's own. */
  gh?: boolean;
  /** The same for GitLab's `glab`. */
  glab?: boolean;
  /** The same for `tea` of Gitea, Forgejo and Codeberg. */
  tea?: boolean;
  /** Keep a list of the Git commands that the daemon runs. */
  logsGit?: boolean;
  /** Listen on all interfaces, not only for this machine. */
  everywhere?: boolean;
  /** More variables for the daemon. `undefined` takes one away. */
  env?: Record<string, string | undefined>;
  /** More options for the daemon's command line. */
  args?: string[];
  /** How many files it may have open at first. */
  openFiles?: number;
}

export interface GitCall {
  /** Where it ran, without symbolic links. */
  folder: string;
  /** Its arguments, with a space between them. */
  args: string;
}

/** A daemon with a home folder, a port and provider programs of its own. */
export class TestDaemon {
  readonly userHome: string;
  /** An empty folder for the agents. */
  readonly workDir: string;
  /** Only with the option `gh`. */
  readonly gh: HostProgramStandIn;
  /** Only with the option `glab`. */
  readonly glab: HostProgramStandIn;
  /** Only with the option `tea`. */
  readonly tea: HostProgramStandIn;
  readonly #root: string;
  readonly #daemon: Daemon;
  readonly #model: Model | null;

  private constructor(root: string, userHome: string, workDir: string, daemon: Daemon, model: Model | null) {
    this.#root = root;
    this.gh = new HostProgramStandIn(path.join(root, "gh"));
    this.glab = new HostProgramStandIn(path.join(root, "glab"));
    this.tea = new HostProgramStandIn(path.join(root, "tea"));
    this.userHome = userHome;
    this.workDir = workDir;
    this.#daemon = daemon;
    this.#model = model;
  }

  static async start(options: TestDaemonOptions = {}): Promise<TestDaemon> {
    const root = await realpath(await mkdtemp(path.join(os.tmpdir(), "paseo-daemon-tests-")));
    const userHome = options.paseoHomeRoot ?? path.join(root, "home");
    const workDir = options.workDir ?? path.join(root, "work");
    let model: Model | null = null;
    try {
      const programs = await installStandIns(root, userHome, options);
      if (options.claude) model = await startModel({ paseoReplies: true, requestLog: path.join(root, "model.jsonl") });
      await mkdir(path.join(userHome, ".paseo"), { recursive: true });
      await mkdir(workDir, { recursive: true });
      if (options.codexSettings !== undefined) {
        await mkdir(path.join(userHome, ".codex"), { recursive: true });
        await writeFile(path.join(userHome, ".codex", "config.toml"), options.codexSettings);
      }
      const { config: more, mcpEnabled, providerOverrides, agentSettings, timelinePlugin } = options;
      if (mcpEnabled === false || providerOverrides || agentSettings || timelinePlugin || more) {
        const plugin = { source: "directory", path: path.join(STAND_INS, "timeline-plugin"), enabled: true };
        const config = {
          version: 1,
          ...more,
          ...(timelinePlugin && { pluginsEnabled: true, plugins: { "timeline-items": plugin } }),
          ...(mcpEnabled === false && { daemon: { ...more?.daemon, mcp: { enabled: false } } }),
          agents: { ...agentSettings, providers: providerOverrides },
        };
        await writeFile(path.join(userHome, ".paseo", "config.json"), JSON.stringify(config));
      }
      const program = options.original ? originalDaemon() : daemonUnderTest();
      program.args = [...program.args, ...(options.args ?? [])];
      const daemon = await Daemon.start(options.openFiles ? withOpenFiles(program, options.openFiles) : program, {
        userHome,
        logFile: path.join(root, "daemon-output.log"),
        everywhere: options.everywhere,
        env: defined({
          PATH: [programs, withoutProviders("/usr/bin:/bin:/usr/sbin:/sbin")].join(path.delimiter),
          // Daemons that connect to each other need different names, and one that restarts needs the same.
          PASEO_SERVER_ID: `srv_${createHash("sha256").update(userHome).digest("hex").slice(0, 12)}`,
          ...CLOSED_NETWORK,
          // Git reaches no other machine, whatever the address of a remote is.
          GIT_ALLOW_PROTOCOL: "file",
          // No message for a phone leaves this machine. The original does not know this variable, so a test that
          // registers a phone needs a PushRecorder.
          PASEO_PUSH_URL: "http://127.0.0.1:9/",
          ...(model && claudeEnv(model, path.join(userHome, ".claude"))),
          ...options.env,
        }),
      });
      return new TestDaemon(root, userHome, workDir, daemon, model);
    } catch (error) {
      await model?.stop();
      if (!process.env.PARITY_KEEP) await rm(root, { recursive: true, force: true });
      throw error;
    }
  }

  get port(): number {
    return this.#daemon.port;
  }

  get url(): string {
    return this.#daemon.url;
  }

  get codex(): CodexStandIn {
    return new CodexStandIn(this.userHome);
  }

  /** The `claude` programs that were started for agents. Those for short questions of the daemon save no session. */
  claudeSessions(): { pid: number; resumed: boolean }[] {
    const log = path.join(this.userHome, CLAUDE_STARTS);
    if (!existsSync(log)) return [];
    return readFileSync(log, "utf8")
      .split("\n")
      .filter((line) => line.includes("--input-format stream-json") && !line.includes("--no-session-persistence"))
      .map((line) => ({ pid: Number.parseInt(line, 10), resumed: line.includes("--resume=") }));
  }

  /** The arguments of each start of the real `opencode`. */
  openCodeStarts(): string[] {
    const log = path.join(this.userHome, OPENCODE_STARTS);
    const lines = existsSync(log) ? readFileSync(log, "utf8").split("\n").filter(Boolean) : [];
    return lines.map((line) => line.slice(line.indexOf(" ") + 1));
  }

  /** The arguments of each Git command so far, with `logsGit`. */
  gitCommands(): string[] {
    return this.gitCalls().map((call) => call.args);
  }

  /** Each Git command so far, with `logsGit`. */
  gitCalls(): GitCall[] {
    const log = path.join(this.#root, GIT_COMMANDS);
    const lines = existsSync(log) ? readFileSync(log, "utf8").split("\n").slice(0, -1) : [];
    return lines.map((line) => {
      const tab = line.indexOf("\t");
      return { folder: line.slice(0, tab), args: line.slice(tab + 1) };
    });
  }

  /** From now on, `git fetch` of the daemon waits until the function that this returns is called. Needs `logsGit`. */
  holdGitFetch(): () => void {
    const file = path.join(this.#root, HELD_FETCH);
    writeFileSync(file, "");
    return () => rmSync(file, { force: true });
  }

  get paseoHome(): string {
    return path.join(this.userHome, ".paseo");
  }

  /** Where everything that the daemon writes to its output goes. */
  get logFile(): string {
    return path.join(this.#root, "daemon-output.log");
  }

  /** What the daemon wrote about its work so far. */
  log(): string {
    return readFileSync(this.logFile, "utf8");
  }

  /** The process that was started. Its children do part of the work. */
  get pid(): number {
    return this.#daemon.pid;
  }

  /** Stops the daemon and starts it again, with everything that it saved. */
  async restart(): Promise<void> {
    await this.#daemon.restart();
  }

  /** The same, but the daemon and its helpers end at once, as in a crash. */
  async crash(): Promise<void> {
    await this.#killAll();
    await this.#daemon.restart();
  }

  /** Ends the daemon and its helpers at once, as a crash does. */
  async kill(): Promise<void> {
    await this.#killAll();
    await this.close();
  }

  async #killAll(): Promise<void> {
    const { pid } = this.#daemon;
    process.kill(-pid, "SIGKILL");
    while (isRunning(pid)) await delay(10);
  }

  /** PARITY_KEEP=1 keeps the folder, with the daemon's log and what the stand-ins were asked. */
  async close(): Promise<void> {
    try {
      await this.#daemon.stop();
    } finally {
      await this.#model?.stop();
      if (process.env.PARITY_KEEP) console.log(`Kept ${this.#root}`);
      else await rm(this.#root, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
    }
  }
}

type Model = Awaited<ReturnType<typeof startModel>>;

function defined(env: Record<string, string | undefined>): Record<string, string> {
  return Object.fromEntries(
    Object.entries(env).filter((entry): entry is [string, string] => entry[1] !== undefined),
  );
}

/** The program that comes with the Agent SDK of the original daemon. */
export function claudeProgram(): string {
  const require = createRequire(import.meta.resolve("@getpaseo/server"));
  const sdk = createRequire(require.resolve("@anthropic-ai/claude-agent-sdk"));
  return sdk.resolve(`@anthropic-ai/claude-agent-sdk-${process.platform}-${process.arch}/claude`);
}

/** A folder for PATH. It hides the real programs, whose sign-ins the tests must never use. */
async function installStandIns(
  root: string,
  userHome: string,
  { claude = false, codexSettings, realOpenCode = false, logsGit, ...options }: TestDaemonOptions,
): Promise<string> {
  const folder = path.join(root, "bin");
  await mkdir(folder);
  await symlink(process.execPath, path.join(folder, "node"));
  const script = async (name: string, line: string) => {
    const file = path.join(folder, name);
    await writeFile(file, `#!/bin/sh\n${line}\n`);
    await chmod(file, 0o755);
  };
  const codex = `exec "${process.execPath}" "${path.join(STAND_INS, "codex.ts")}" "$@"`;
  // The settings folder is given to `codex` itself, so that it can never use another one.
  const realCodex = `CODEX_HOME="${path.join(userHome, ".codex")}" exec "${process.env.PARITY_CODEX}" "$@"`;
  await script("codex", codexSettings === undefined ? codex : realCodex);
  for (const name of HOST_PROGRAMS.filter((name) => options[name])) {
    const standIn = path.join(STAND_INS, "host-program.ts");
    await script(name, `exec "${process.execPath}" "${standIn}" "${path.join(root, name)}" "$@"`);
  }
  if (logsGit) {
    const note = `printf '%s\\t%s\\n' "$(pwd -P)" "$*" >> "${path.join(root, GIT_COMMANDS)}"`;
    const hold = `case " $* " in *" fetch "*) while [ -e "${path.join(root, HELD_FETCH)}" ]; do sleep 0.05; done ;; esac`;
    await script("git", `${note}\n${hold}\nexec /usr/bin/git "$@"`);
  }
  if (claude) {
    const args = `$(printf '%s ' "$@" | tr '\\n' ' ')`;
    const note = `echo "$$ ${args}" >> "${path.join(userHome, CLAUDE_STARTS)}"`;
    await script("claude", `${note}\nexec "${claudeProgram()}" "$@"`);
  }
  if (realOpenCode) {
    // It neither updates itself nor looks for models on the web.
    const quiet = "OPENCODE_DISABLE_AUTOUPDATE=true OPENCODE_DISABLE_MODELS_FETCH=true";
    const note = `echo "$$ $*" >> "${path.join(userHome, OPENCODE_STARTS)}"`;
    await script("opencode", `${note}\n${quiet} exec "${process.env.PARITY_OPENCODE}" "$@"`);
  }
  if (options.opencode) await script("opencode", `exec "${process.execPath}" "${path.join(STAND_INS, "opencode.ts")}" "$@"`);
  const installed = [claude && "claude", (options.opencode || realOpenCode) && "opencode"];
  for (const name of ["claude", ...NOT_INSTALLED].filter((name) => !installed.includes(name))) {
    await script(name, `echo "The tests have no stand-in for ${name}" >&2; exit 127`);
  }
  return folder;
}
