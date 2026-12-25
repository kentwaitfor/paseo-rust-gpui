import { existsSync, mkdtempSync, readdirSync, realpathSync, rmSync, symlinkSync } from "node:fs";
import os from "node:os";
import path from "node:path";

/** Programs of AI providers that Paseo looks for. Some start as soon as a client asks for the list of providers. */
const PROVIDER_PROGRAMS = new Set([
  ...["claude", "codex", "opencode", "copilot", "cursor-agent", "pi", "omp", "agy", "gemini"],
  // These come from Paseo's own plugins.
  ...["goose", "hermes", "vibe-acp", "muse", "fx", "hoplite"],
]);

/** Programs that talk to code hosts with the user's sign-in there. */
const CODE_HOST_PROGRAMS = ["gh", "glab", "tea"];

/** All programs that a daemon under test must not find. */
const HIDDEN_PROGRAMS = new Set([...PROVIDER_PROGRAMS, ...CODE_HOST_PROGRAMS]);

/**
 * Where people install programs. A login shell can add these folders to a PATH that does not have them. HOME can name
 * another home folder, for a test.
 */
const USUAL_FOLDERS = [path.join(os.userInfo().homedir, ".local", "bin"), "/opt/homebrew/bin", "/usr/local/bin"];

/** The files of all hidden programs on this machine, also where links to them lead. */
export function hiddenPrograms(searchPath: string): string[] {
  const folders = [...searchPath.split(path.delimiter).filter((folder) => folder !== ""), ...USUAL_FOLDERS];
  const places = folders.flatMap((folder) => [...HIDDEN_PROGRAMS].map((name) => path.resolve(folder, name)));
  const found = places.filter((place) => existsSync(place));
  return [...new Set(found.flatMap((place) => [place, realpathSync(place)]))];
}

/** Folders that stand in for others, by the folder that they stand for. */
const standIns = new Map<string, string>();

/**
 * The same PATH without the providers' programs and those for code hosts, so that a daemon finds no real one. A folder
 * with such a program is replaced by a folder of links to everything else in it. To a daemon, they are not installed.
 */
export function withoutProviders(searchPath: string): string {
  return searchPath
    .split(path.delimiter)
    .filter((folder) => folder !== "")
    .map((folder) => standIns.get(folder) ?? withoutProvidersIn(folder))
    .join(path.delimiter);
}

function withoutProvidersIn(folder: string): string {
  let names: string[];
  try {
    names = readdirSync(folder);
  } catch {
    // Programs cannot be found in it either.
    return folder;
  }
  if (!names.some((name) => HIDDEN_PROGRAMS.has(name))) return folder;
  const standIn = mkdtempSync(path.join(os.tmpdir(), "without-providers-"));
  process.once("exit", () => rmSync(standIn, { recursive: true, force: true }));
  for (const name of names) {
    if (!HIDDEN_PROGRAMS.has(name)) symlinkSync(path.resolve(folder, name), path.join(standIn, name));
  }
  standIns.set(folder, standIn);
  return standIn;
}
