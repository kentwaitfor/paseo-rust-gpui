// Stands in for `$` of the package `zx`, as far as Paseo's command line tests use it.
import { execFile } from "node:child_process";
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { withoutProviders } from "../../src/programs.ts";
import { CLI, withoutPaseo } from "./cli.ts";

interface Output {
  exitCode: number;
  stdout: string;
  stderr: string;
}

/** Runs a command in a shell, where `npx paseo` is the published program. Its home folder is a temporary one. */
export function $(pieces: TemplateStringsArray, ...values: unknown[]): { nothrow(): Promise<Output> } {
  const command = pieces.reduce((all, piece, index) => all + quoted(values[index - 1]) + piece);
  const { home, programs } = folders();
  const env = {
    ...withoutPaseo(process.env),
    HOME: home,
    PATH: [programs, withoutProviders(process.env.PATH ?? "")].join(path.delimiter),
  };
  const output = new Promise<Output>((resolve) => {
    execFile("/bin/sh", ["-c", command], { env, timeout: 60_000 }, (error, stdout, stderr) => {
      const code = error?.code;
      resolve({ exitCode: typeof code === "number" ? code : error ? 1 : 0, stdout, stderr });
    });
  });
  return { nothrow: () => output };
}

function quoted(value: unknown): string {
  return `'${String(value).replaceAll("'", String.raw`'\''`)}'`;
}

let made: { home: string; programs: string } | undefined;

function folders(): { home: string; programs: string } {
  if (made) return made;
  const root = mkdtempSync(path.join(tmpdir(), "paseo-test-shell-"));
  process.once("exit", () => rmSync(root, { recursive: true, force: true }));
  const npx = path.join(root, "npx");
  writeFileSync(npx, `#!/bin/sh\n[ "$1" = paseo ] || exit 127\nshift\nexec '${process.execPath}' '${CLI}' "$@"\n`);
  chmodSync(npx, 0o755);
  made = { home: root, programs: root };
  return made;
}
