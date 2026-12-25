// After Paseo 0.22.4, packages/server/src/server/test-utils/cli.ts. The command line program is the published one.
import { spawn } from "node:child_process";
import path from "node:path";
import type { TestDaemon } from "./daemon-program.ts";

const CLI = path.join(import.meta.dirname, "../../node_modules/@getpaseo/cli/bin/paseo");

interface CliOptions {
  daemon: Pick<TestDaemon, "port" | "paseoHome">;
  args: string[];
}

interface CliResult {
  exitCode: number | null;
  stdout: string;
  stderr: string;
}

export function runPaseoCli({ daemon, args }: CliOptions): Promise<CliResult> {
  return new Promise((resolve, reject) => {
    const child = spawn(process.execPath, [CLI, "--host", `127.0.0.1:${daemon.port}`, ...args], {
      env: {
        ...Object.fromEntries(Object.entries(process.env).filter(([key]) => !key.startsWith("PASEO_"))),
        PASEO_HOME: daemon.paseoHome,
      },
      stdio: ["ignore", "pipe", "pipe"],
      timeout: 20_000,
      killSignal: "SIGKILL",
    });
    let stdout = "";
    let stderr = "";
    child.stdout.on("data", (chunk: Buffer) => (stdout += chunk.toString()));
    child.stderr.on("data", (chunk: Buffer) => (stderr += chunk.toString()));
    child.once("error", reject);
    child.once("close", (exitCode, signal) => {
      if (signal) reject(new Error(`CLI exited on ${signal}:\n${stdout}\n${stderr}`));
      else resolve({ exitCode, stdout, stderr });
    });
  });
}
