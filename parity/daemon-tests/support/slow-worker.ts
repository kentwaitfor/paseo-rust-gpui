import { execFileSync } from "node:child_process";
import { writeFile } from "node:fs/promises";
import path from "node:path";
import { pathToFileURL } from "node:url";

/**
 * Lets the next worker in this data folder wait before it gets ready. Returns the variables that the start needs.
 *
 * Paseo's worker loads a module that waits. The Rust worker waits at the file with its keys, which is a pipe until this
 * writes to it. What it then reads are no keys, so it makes new ones, in an ordinary file.
 */
export async function becomeSlow(home: string, ms: number): Promise<NodeJS.ProcessEnv> {
  if (process.env.PARITY_DAEMON) {
    const keys = path.join(home, "daemon-keypair.json");
    execFileSync("mkfifo", ["-m", "600", keys]);
    // The folder can be gone by then.
    setTimeout(() => void writeFile(keys, "none", { flag: "r+" }).catch(() => {}), ms).unref();
    return {};
  }
  const preload = path.join(home, "..", "slow-worker.mjs");
  await writeFile(
    preload,
    `if (process.argv[1]?.endsWith("daemon-worker.js")) await new Promise(resolve => setTimeout(resolve, ${ms}));`,
  );
  return { NODE_OPTIONS: `--import=${pathToFileURL(preload).href}` };
}
