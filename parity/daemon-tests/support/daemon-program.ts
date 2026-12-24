import { chmod, mkdir, mkdtemp, realpath, rm, symlink, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { Daemon, type DaemonProgram, originalDaemon } from "../../src/daemon.ts";

const STAND_INS = path.join(import.meta.dirname, "..", "stand-ins");
/** Programs that Paseo looks for. Without a stand-in they must not be found, not even the user's own. */
const NOT_INSTALLED = ["claude", "opencode", "copilot", "cursor-agent", "pi", "omp", "agy", "gemini"];

/** The daemon under test: the program in PARITY_DAEMON, or the original. */
export function daemonUnderTest(): DaemonProgram {
  const program = process.env.PARITY_DAEMON;
  if (!program) return originalDaemon();
  return { name: path.basename(program), command: program, args: [], cwd: path.dirname(program) };
}

/** A daemon with a home folder, a port and provider programs of its own. */
export class TestDaemon {
  readonly userHome: string;
  readonly #root: string;
  readonly #daemon: Daemon;

  private constructor(root: string, userHome: string, daemon: Daemon) {
    this.#root = root;
    this.userHome = userHome;
    this.#daemon = daemon;
  }

  static async start(): Promise<TestDaemon> {
    const root = await realpath(await mkdtemp(path.join(os.tmpdir(), "paseo-daemon-tests-")));
    const userHome = path.join(root, "home");
    try {
      const programs = await installStandIns(root);
      await mkdir(userHome);
      const daemon = await Daemon.start(daemonUnderTest(), {
        userHome,
        logFile: path.join(root, "daemon-output.log"),
        env: { PATH: [programs, "/usr/bin", "/bin", "/usr/sbin", "/sbin"].join(path.delimiter) },
      });
      return new TestDaemon(root, userHome, daemon);
    } catch (error) {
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
      if (process.env.PARITY_KEEP) console.log(`Kept ${this.#root}`);
      else await rm(this.#root, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
    }
  }
}

/** A folder for PATH. It hides the real programs, whose sign-ins the tests must never use. */
async function installStandIns(root: string): Promise<string> {
  const folder = path.join(root, "bin");
  await mkdir(folder);
  await symlink(process.execPath, path.join(folder, "node"));
  const script = async (name: string, line: string) => {
    const file = path.join(folder, name);
    await writeFile(file, `#!/bin/sh\n${line}\n`);
    await chmod(file, 0o755);
  };
  await script("codex", `exec "${process.execPath}" "${path.join(STAND_INS, "codex.ts")}" "$@"`);
  for (const name of NOT_INSTALLED) {
    await script(name, `echo "The tests have no stand-in for ${name}" >&2; exit 127`);
  }
  return folder;
}
