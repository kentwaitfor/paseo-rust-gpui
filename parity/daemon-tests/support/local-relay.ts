// Runs Paseo's own relay on this machine, with a folder and a port of its own. It has no account and contacts nobody.
import { type ChildProcess, spawn } from "node:child_process";
import { once } from "node:events";
import { existsSync } from "node:fs";
import { mkdir, mkdtemp, readFile, realpath, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";

const HERE = path.join(import.meta.dirname, "..", "..", "relay");
const WRANGLER = path.join(HERE, "node_modules", "wrangler", "bin", "wrangler.js");
const START_LIMIT = 60_000;

export class LocalRelay {
  readonly port: number;
  readonly #program: ChildProcess;
  readonly #folder: string;
  #log = "";

  private constructor(port: number, program: ChildProcess, folder: string) {
    this.port = port;
    this.#program = program;
    this.#folder = folder;
    for (const output of [program.stdout, program.stderr]) output?.on("data", (part) => (this.#log += part));
  }

  /** What the relay wrote since it listens. */
  log(): string {
    return this.#log;
  }

  /** `port` is for a relay that comes back at the same place. */
  static async start(port = 0): Promise<LocalRelay> {
    if (!existsSync(WRANGLER)) throw new Error("The relay is not installed. Run this first: npm --prefix parity/relay ci");
    const folder = await mkdtemp(path.join(await realpath(tmpdir()), "paseo-relay-"));
    const home = path.join(folder, "home");
    await mkdir(home);
    // It writes next to its settings.
    const settings = await readFile(path.join(HERE, "wrangler.toml"), "utf8");
    const packages = path.join(HERE, "..", "node_modules");
    await writeFile(path.join(folder, "wrangler.toml"), settings.replace("../node_modules", packages));
    const options = ["--local", "--ip", "127.0.0.1", "--port", String(port), "--live-reload=false"];
    // Its port for debuggers is always the same one otherwise, so that only one relay could run.
    options.push("--inspector-port", "0");
    const program = spawn(
      process.execPath,
      [WRANGLER, "dev", ...options, "--show-interactive-dev-session=false"],
      {
        cwd: folder,
        env: {
          PATH: "/usr/bin:/bin",
          HOME: home,
          TMPDIR: folder,
          CI: "1",
          NO_COLOR: "1",
          DO_NOT_TRACK: "1",
          WRANGLER_SEND_METRICS: "false",
          // Otherwise it asks its makers for a new version, and for data about this machine's network.
          WRANGLER_HIDE_BANNER: "true",
          CLOUDFLARE_CF_FETCH_ENABLED: "false",
        },
        stdio: ["ignore", "pipe", "pipe"],
      },
    );
    try {
      return new LocalRelay(await listening(program), program, folder);
    } catch (error) {
      await end(program, folder);
      throw error;
    }
  }

  async stop(): Promise<void> {
    await end(this.#program, this.#folder);
  }
}

async function end(program: ChildProcess, folder: string): Promise<void> {
  if (program.exitCode === null && program.signalCode === null) {
    const closed = once(program, "close");
    program.kill("SIGTERM");
    await closed;
  }
  await rm(folder, { recursive: true, force: true });
}

function listening(program: ChildProcess): Promise<number> {
  return new Promise((resolve, reject) => {
    let output = "";
    const fail = (why: string) => reject(new Error(`The relay ${why}:\n${output.slice(-4000)}`));
    const timer = setTimeout(() => fail("did not start in time"), START_LIMIT);
    const read = (part: Buffer) => {
      output += part.toString();
      const port = /Ready on http:\/\/127\.0\.0\.1:(\d+)/.exec(output)?.[1];
      if (!port) return;
      clearTimeout(timer);
      resolve(Number(port));
    };
    program.stdout?.on("data", read);
    program.stderr?.on("data", read);
    program.once("close", (code) => {
      clearTimeout(timer);
      fail(`ended with ${code}`);
    });
  });
}
