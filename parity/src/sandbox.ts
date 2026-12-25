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

/** The same program in the sandbox of the tests, with everything that it starts. Only macOS has one. */
export function sandboxed(program: DaemonProgram, searchPath = process.env.PATH ?? ""): DaemonProgram {
  if (process.platform !== "darwin") return program;
  const args = ["-p", sandboxRules(searchPath), program.command, ...program.args];
  return { ...program, command: "/usr/bin/sandbox-exec", args };
}
