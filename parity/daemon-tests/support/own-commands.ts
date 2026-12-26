import { refuseRealOnes, refuseWithoutAddress } from "../../src/programs.ts";
import { PASEO } from "./cli.ts";

const NAMES = ["start", "stop", "restart", "status"];
/** With one of these a start is refused, so it needs no address. */
const REFUSED = ["--port", "--foreground", "--no-relay", ""];

/**
 * How to run a command of `paseo` in `env`. With `own`, the Rust daemon itself does what it can: `start`, `stop`,
 * `restart` and `status` of a daemon on this machine.
 */
export function localCommand(args: string[], env: NodeJS.ProcessEnv, own: boolean): { command: string; args: string[] } {
  const isJson = args[0] === "--json";
  const [name, ...rest] = args.slice(isJson ? 1 : 0).filter((arg, at) => at > 0 || arg !== "daemon");
  const program = process.env.PARITY_DAEMON;
  if (!own || !program || !name || !NAMES.includes(name) || rest.includes("--host")) {
    return { command: process.execPath, args: [...PASEO, ...args] };
  }
  const home = rest.includes("--home") ? rest[rest.indexOf("--home") + 1] : env.PASEO_HOME;
  if (home === undefined) throw new Error("Not started: the command names no data folder of its own");
  const all = { ...env, PASEO_HOME: home || env.PASEO_HOME };
  refuseRealOnes(all);
  if (name === "start" && !rest.some((arg) => REFUSED.includes(arg))) {
    refuseWithoutAddress({ ...all, PASEO_LISTEN: undefined });
  }
  return { command: program, args: [name, ...rest, ...(isJson ? ["--json"] : [])] };
}
