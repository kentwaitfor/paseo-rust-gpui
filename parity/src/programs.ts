import { existsSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, symlinkSync } from "node:fs";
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

/** Settings that turn the providers of Paseo off. A question for the providers starts the programs of those that are on. */
export const PROVIDERS_OFF = Object.fromEntries(
  ["claude", "codex", "copilot", "opencode", "pi", "omp", "antigravity", "mistral-vibe", "muse"].map((id) => [id, { enabled: false }]),
);

/** All programs that a daemon under test must not find. */
export const HIDDEN_PROGRAMS = new Set([...PROVIDER_PROGRAMS, ...CODE_HOST_PROGRAMS]);

/** The home folder of the person who runs the tests, whatever `HOME` says. */
const REAL_HOME = os.userInfo().homedir;

/** Where people install programs. A login shell can add these folders to a PATH that does not have them. */
const USUAL_FOLDERS = [path.join(REAL_HOME, ".local", "bin"), "/opt/homebrew/bin", "/usr/local/bin"];

/** The files of all hidden programs on this machine, also where links to them lead. */
export function hiddenPrograms(searchPath: string): string[] {
  const folders = [...searchPath.split(path.delimiter).filter((folder) => folder !== ""), ...USUAL_FOLDERS];
  const places = folders.flatMap((folder) => [...HIDDEN_PROGRAMS].map((name) => path.resolve(folder, name)));
  const found = places.filter((place) => existsSync(place));
  return [...new Set(found.flatMap((place) => [place, realpathSync(place)]))];
}

/** Where Paseo and the port listen when nobody says otherwise. */
const USUAL_PORTS = ["6767", "6869"];

/**
 * Refuses to start a daemon or a command that could find a real provider program or the user's own Paseo. Stand-ins are
 * in temporary folders, so a program with the name of a real one must not be anywhere else.
 */
export function refuseRealOnes(env: Readonly<Record<string, string | undefined>>): void {
  const refuse = (why: string) => {
    throw new Error(`Not started, to protect what belongs to the user: ${why}`);
  };
  if (!env.HOME || resolved(env.HOME) === resolved(REAL_HOME)) refuse("HOME is not a folder of the tests");
  const own = env.PASEO_HOME && path.relative(resolved(REAL_HOME), resolved(env.PASEO_HOME));
  if (own && /^\.paseo/.test(own)) refuse("PASEO_HOME is the user's");
  for (const address of [env.PASEO_LISTEN, env.PASEO_HOST]) {
    const port = address?.match(/(?:^|:)(\d+)\/?$/)?.[1];
    if (port && USUAL_PORTS.includes(port)) refuse(`${port} is the port of the user's Paseo`);
  }
  const temporary = resolved(os.tmpdir()) + path.sep;
  for (const folder of (env.PATH ?? "").split(path.delimiter)) {
    if (`${resolved(folder)}${path.sep}`.startsWith(temporary)) continue;
    const real = [...HIDDEN_PROGRAMS].find((name) => existsSync(path.join(folder, name)));
    if (real) refuse(`PATH leads to a real ${real}`);
  }
}

/** Refuses to start a daemon that would listen at the usual address, because neither its variables nor its settings say more. */
export function refuseWithoutAddress(env: Readonly<Record<string, string | undefined>>): void {
  const settings = path.join(env.PASEO_HOME || path.join(env.HOME ?? "", ".paseo"), "config.json");
  let listen = env.PASEO_LISTEN;
  try {
    listen ||= JSON.parse(readFileSync(settings, "utf8")).daemon?.listen;
  } catch {
    // No settings, or damaged ones, name no address.
  }
  if (!listen) throw new Error("Not started: the test gives this daemon no address of its own");
  refuseRealOnes({ ...env, PASEO_LISTEN: String(listen) });
}

/** Without links, if it is there and the sandbox lets the tests look at it. */
function resolved(file: string): string {
  try {
    return realpathSync(file);
  } catch {
    return path.resolve(file);
  }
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

let node: string | undefined;

/**
 * A PATH with Node and the programs of the system, and nothing that the user installed, whatever its name or folder.
 * Only the programs of providers and code hosts are missing from the system's folders.
 */
export function systemPrograms(): string {
  if (!node) {
    const folder = mkdtempSync(path.join(os.tmpdir(), "only-node-"));
    process.once("exit", () => rmSync(folder, { recursive: true, force: true }));
    for (const name of ["node", "npm", "npx"]) {
      const program = path.join(path.dirname(process.execPath), name);
      if (existsSync(program)) symlinkSync(realpathSync(program), path.join(folder, name));
    }
    node = folder;
  }
  return [node, withoutProviders("/usr/bin:/bin:/usr/sbin:/sbin")].join(path.delimiter);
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
