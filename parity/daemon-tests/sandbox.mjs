// Runs a command so that a mistake in a test cannot reach an installed Paseo or a real account.
// Only for macOS. Usage: node sandbox.mjs <command> [arguments...]
//
// The command and everything it starts can reach localhost only, and not the ports 6767 and 6869. It cannot write
// to the home folder of the user, nor read the settings of Paseo, Claude and Codex there. So its
// test folders must be somewhere else, such as in the system's folder for temporary files.
//
// It also cannot start a program of an AI provider or for a code host that is installed on this machine, not even from a login
// shell, which has a PATH of its own.
import { spawn } from "node:child_process";
import { sandboxRules } from "../src/sandbox.ts";

const command = process.argv.slice(2);
if (process.platform !== "darwin" || command.length === 0) {
  console.error("usage, on macOS only: node sandbox.mjs <command> [arguments...]");
  process.exit(2);
}
const child = spawn("/usr/bin/sandbox-exec", ["-p", sandboxRules(process.env.PATH ?? ""), ...command], { stdio: "inherit" });
for (const signal of ["SIGINT", "SIGTERM"]) process.on(signal, () => child.kill(signal));
child.on("exit", (code) => process.exit(code ?? 1));
