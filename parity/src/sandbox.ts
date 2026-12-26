import { spawnSync } from "node:child_process";
import { accessSync, constants } from "node:fs";
import os from "node:os";
import path from "node:path";
import type { DaemonProgram } from "./daemon.ts";
import { hiddenPrograms } from "./programs.ts";

/** The home folder of the user, also if HOME names one for a test. */
export const HOME = os.userInfo().homedir;

/** What macOS allows in the sandbox of the tests. `port` is that of the user's own Paseo. The port has another one. */
export function sandboxRules(searchPath: string, port = 6767): string {
  const at = (...parts: string[]) => JSON.stringify(path.join(HOME, ...parts));
  const installed = hiddenPrograms(searchPath).map((program) => `(literal ${JSON.stringify(program)})`);
  return `(version 1)
(allow default)
(deny network-outbound (remote tcp "*:*"))
(allow network-outbound (remote tcp "localhost:*"))
(deny network-outbound (remote tcp "localhost:${port}"))
(deny network-outbound (remote tcp "localhost:6869"))
(allow process-exec (with no-sandbox) (literal "/bin/ps"))
(deny file-write* (subpath ${at()}))
(deny file-read* (subpath ${at(".paseo")}) (subpath ${at(".claude")}) (subpath ${at(".codex")})
  (subpath ${at("Library", "Keychains")}) (literal ${at(".claude.json")}))
${installed.length > 0 ? `(deny process-exec ${installed.join(" ")})` : ""}`;
}

/**
 * For a browser that shows Paseo's app: without a known host, the app asks for one at the port of the user's Paseo. This
 * makes the browser find nothing there, by any name or address, also outside the sandbox and on other systems.
 */
export const BROWSER_KEEPS_AWAY = "--host-resolver-rules=MAP *:6767 ~NOTFOUND, MAP *:6869 ~NOTFOUND";

/** Whether this process is in the sandbox of the tests, where nobody can write to the user's home folder. */
export function isInSandbox(): boolean {
  if (process.platform !== "darwin") return false;
  try {
    accessSync(HOME, constants.W_OK);
    return false;
  } catch {
    return true;
  }
}

/**
 * The same program in the sandbox of the tests, with everything that it starts. Only macOS has one, and it cannot start
 * another one inside. There, a program is safe already.
 */
export function sandboxed<Program extends Pick<DaemonProgram, "command" | "args">>(
  program: Program,
  searchPath = process.env.PATH ?? "",
): Program {
  if (process.platform !== "darwin" || isInSandbox()) return program;
  const args = ["-p", sandboxRules(searchPath), program.command, ...program.args];
  return { ...program, command: "/usr/bin/sandbox-exec", args };
}

/**
 * Starts this script again in the sandbox, and ends with its result. For scripts that open Paseo's own app, also in a
 * browser: without a known host, it asks for one at the port of the user's Paseo. Only `results`, the folder for what
 * the script makes, can be written in the user's home folder.
 */
export function continueInSandbox(results: string): void {
  if (process.platform !== "darwin" || isInSandbox()) return;
  if (process.env.PASEO_PARITY_SANDBOX) throw new Error("The sandbox does not work, so nothing starts");
  const rules = `${sandboxRules(process.env.PATH ?? "")}\n(allow file-write* (subpath ${JSON.stringify(path.resolve(results))}))`;
  const args = ["-p", rules, process.execPath, ...process.execArgv, ...process.argv.slice(1)];
  const env = { ...process.env, PASEO_PARITY_SANDBOX: "1" };
  process.exit(spawnSync("/usr/bin/sandbox-exec", args, { stdio: "inherit", env }).status ?? 1);
}
