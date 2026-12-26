// Runs before each test file. What a test starts without an environment of its own gets this one, in which there is no
// program, setting, key or Paseo of the user.
import { mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { systemPrograms } from "../../src/programs.ts";
import { CLOSED_NETWORK } from "./closed-network.ts";

/** The only variables that stay. */
const KEPT =
  /^(TMPDIR|LANG|LC_\w+|TZ|USER|LOGNAME|GIT_ALLOW_PROTOCOL|CI|PARITY_\w+|VITEST\w*|TEST|MODE|NODE_ENV|DEV|PROD|SSR|BASE_URL)$/;

export function takeOwnEnvironment(): void {
  const home = mkdtempSync(path.join(realpathSync(tmpdir()), "paseo-tests-home-"));
  process.once("exit", () => rmSync(home, { recursive: true, force: true }));
  for (const name of Object.keys(process.env)) {
    if (!KEPT.test(name)) delete process.env[name];
  }
  process.env.HOME = home;
  process.env.SHELL = "/bin/sh";
  process.env.PATH = systemPrograms();
  Object.assign(process.env, CLOSED_NETWORK);
}

takeOwnEnvironment();
