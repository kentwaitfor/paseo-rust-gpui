// Gets the source of Paseo 0.22.4, with its browser tests, and builds its web app. This takes about 6 GB.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

const SOURCE = "https://github.com/getpaseo/paseo.git";
const TAG = "v0.22.4";
export const PASEO = path.join(import.meta.dirname, "paseo");
/** Paseo's helper that starts a daemon for a test. */
const HELPER = "packages/app/e2e/support/helpers/isolated-host-daemon.ts";
/**
 * The three changes to that helper. The daemon and the program that stops it come from outside, and so do the providers
 * that are off unless a test sets them itself.
 */
const CHANGES: [string, string][] = [
  [
    `path.resolve(__dirname, "../../../../cli/dist/index.js"),`,
    `process.env.SUITE_CLI ?? path.resolve(__dirname, "../../../../cli/dist/index.js"),`,
  ],
  [
    `const spawned = useBuiltSupervisor`,
    `const suite = !publishedPackageRoot && process.env.SUITE_DAEMON ? (JSON.parse(process.env.SUITE_DAEMON) as string[]) : null;
    const spawned = suite
      ? spawn(suite[0]!, suite.slice(1), spawnOptions)
      : useBuiltSupervisor`,
  ],
  [
    `  const serverDir = publishedPackageRoot`,
    `  if (process.env.SUITE_PROVIDERS_OFF) {
    const file = path.join(paseoHome, "config.json");
    const saved = existsSync(file) ? JSON.parse(await (await import("node:fs/promises")).readFile(file, "utf8")) : { version: 1 };
    const off = Object.fromEntries(process.env.SUITE_PROVIDERS_OFF.split(",").map((id) => [id, { enabled: false }]));
    saved.agents = { ...saved.agents, providers: { ...off, ...saved.agents?.providers } };
    await writeFile(file, JSON.stringify(saved));
  }
  const serverDir = publishedPackageRoot`,
  ],
];

/** Makes the changes, unless they are there already. */
export function change(text: string): string {
  for (const [from, to] of CHANGES) {
    if (text.includes(to)) continue;
    if (text.split(from).length !== 2) throw new Error(`Paseo's helper is not as expected. It should have once: ${from}`);
    text = text.replace(from, () => to);
  }
  return text;
}

function main(): void {
  const run = (folder: string, program: string, ...args: string[]): void => {
    console.log(`> ${program} ${args.join(" ")}`);
    execFileSync(program, args, { cwd: folder, stdio: "inherit", env: { ...process.env, CI: "1" } });
  };
  if (!existsSync(PASEO)) run(import.meta.dirname, "git", "clone", "--depth", "1", "--branch", TAG, SOURCE, PASEO);
  run(PASEO, "npm", "ci");
  run(PASEO, "npm", "run", "build:app-deps");
  run(path.join(PASEO, "packages", "app"), "npx", "expo", "export", "--platform", "web");
  run(PASEO, "npx", "playwright", "install", "chromium");
  const helper = path.join(PASEO, HELPER);
  writeFileSync(helper, change(readFileSync(helper, "utf8")));
  console.log("\nReady. Now: npm test");
}

if (import.meta.main) main();
