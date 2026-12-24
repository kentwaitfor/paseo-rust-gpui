import { randomUUID } from "node:crypto";
import { createRequire } from "node:module";
import { chmod, mkdir, mkdtemp, realpath, rm, symlink, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { Daemon, type DaemonProgram, originalDaemon } from "../../src/daemon.ts";
import { claudeEnv, startModel } from "../stand-ins.mjs";

const STAND_INS = path.join(import.meta.dirname, "..", "stand-ins");
/** Programs that Paseo looks for. Without a stand-in they must not be found, not even the user's own. */
const NOT_INSTALLED = ["opencode", "copilot", "cursor-agent", "pi", "omp", "agy", "gemini"];

/** The daemon under test: the program in PARITY_DAEMON, or the original. */
export function daemonUnderTest(): DaemonProgram {
  const program = process.env.PARITY_DAEMON;
  if (!program) return originalDaemon();
  return { name: path.basename(program), command: program, args: [], cwd: path.dirname(program) };
}

export interface TestDaemonOptions {
  /** Whether agents get the daemon's own tools. They do by default. */
  mcpEnabled?: boolean;
  /** A home folder and a folder for the agents that the test keeps and removes itself. */
  paseoHomeRoot?: string;
  workDir?: string;
  /** Install the real `claude`, with a scripted model. */
  claude?: boolean;
  /** The user's settings for providers, as in config.json. */
  providerOverrides?: Record<string, object>;
  /** More variables for the daemon. `undefined` takes one away. */
  env?: Record<string, string | undefined>;
}

/** A daemon with a home folder, a port and provider programs of its own. */
export class TestDaemon {
  readonly userHome: string;
  /** An empty folder for the agents. */
  readonly workDir: string;
  readonly #root: string;
  readonly #daemon: Daemon;
  readonly #model: Model | null;

  private constructor(root: string, userHome: string, workDir: string, daemon: Daemon, model: Model | null) {
    this.#root = root;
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
      const programs = await installStandIns(root, options.claude === true);
      if (options.claude) model = await startModel({ paseoReplies: true, requestLog: path.join(root, "model.jsonl") });
      await mkdir(path.join(userHome, ".paseo"), { recursive: true });
      await mkdir(workDir, { recursive: true });
      if (options.mcpEnabled === false || options.providerOverrides) {
        const config = {
          version: 1,
          ...(options.mcpEnabled === false && { daemon: { mcp: { enabled: false } } }),
          ...(options.providerOverrides && { agents: { providers: options.providerOverrides } }),
        };
        await writeFile(path.join(userHome, ".paseo", "config.json"), JSON.stringify(config));
      }
      const daemon = await Daemon.start(daemonUnderTest(), {
        userHome,
        logFile: path.join(root, "daemon-output.log"),
        env: defined({
          PATH: [programs, "/usr/bin", "/bin", "/usr/sbin", "/sbin"].join(path.delimiter),
          // Daemons that connect to each other need different names.
          PASEO_SERVER_ID: `srv_${randomUUID().replaceAll("-", "").slice(0, 12)}`,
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

  get paseoHome(): string {
    return path.join(this.userHome, ".paseo");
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
function claudeProgram(): string {
  const require = createRequire(import.meta.resolve("@getpaseo/server"));
  const sdk = createRequire(require.resolve("@anthropic-ai/claude-agent-sdk"));
  return sdk.resolve(`@anthropic-ai/claude-agent-sdk-${process.platform}-${process.arch}/claude`);
}

/** A folder for PATH. It hides the real programs, whose sign-ins the tests must never use. */
async function installStandIns(root: string, claude: boolean): Promise<string> {
  const folder = path.join(root, "bin");
  await mkdir(folder);
  await symlink(process.execPath, path.join(folder, "node"));
  const script = async (name: string, line: string) => {
    const file = path.join(folder, name);
    await writeFile(file, `#!/bin/sh\n${line}\n`);
    await chmod(file, 0o755);
  };
  await script("codex", `exec "${process.execPath}" "${path.join(STAND_INS, "codex.ts")}" "$@"`);
  if (claude) await symlink(claudeProgram(), path.join(folder, "claude"));
  for (const name of claude ? NOT_INSTALLED : ["claude", ...NOT_INSTALLED]) {
    await script(name, `echo "The tests have no stand-in for ${name}" >&2; exit 127`);
  }
  return folder;
}
