// Runs a command so that a mistake in a test cannot reach an installed Paseo or a real account.
// Only for macOS. Usage: node sandbox.mjs <command> [arguments...]
//
// The command and everything it starts can reach localhost only, and not port 6767. It cannot write
// to the home folder of the user, nor read the settings of Paseo, Claude and Codex there. So its
// test folders must be somewhere else, such as in the system's folder for temporary files.
//
// It also cannot start a program of an AI provider or for a code host that is installed on this machine, not even from a login
// shell, which has a PATH of its own.
import { spawn } from "node:child_process";
import { homedir } from "node:os";
import path from "node:path";
import { hiddenPrograms } from "../src/programs.ts";

const home = homedir();
const at = (...parts) => JSON.stringify(path.join(home, ...parts));
const installed = hiddenPrograms(process.env.PATH ?? "").map((program) => `(literal ${JSON.stringify(program)})`);
const rules = `(version 1)
(allow default)
(deny network-outbound (remote tcp "*:*"))
(allow network-outbound (remote tcp "localhost:*"))
(deny network-outbound (remote tcp "localhost:6767"))
(allow process-exec (with no-sandbox) (literal "/bin/ps"))
(deny file-write* (subpath ${at()}))
(deny file-read* (subpath ${at(".paseo")}) (subpath ${at(".claude")}) (subpath ${at(".codex")})
  (subpath ${at("Library", "Keychains")}) (literal ${at(".claude.json")}))
${installed.length > 0 ? `(deny process-exec ${installed.join(" ")})` : ""}`;

const command = process.argv.slice(2);
if (process.platform !== "darwin" || command.length === 0) {
  console.error("usage, on macOS only: node sandbox.mjs <command> [arguments...]");
  process.exit(2);
}
const child = spawn("/usr/bin/sandbox-exec", ["-p", rules, ...command], { stdio: "inherit" });
for (const signal of ["SIGINT", "SIGTERM"]) process.on(signal, () => child.kill(signal));
child.on("exit", (code) => process.exit(code ?? 1));
