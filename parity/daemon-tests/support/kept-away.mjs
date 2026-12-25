// Loaded into each `paseo` command of the tests. It must not reach the user's own Paseo or open the user's programs, and
// where it starts Paseo's daemon, it starts the program in PARITY_DAEMON instead.
import childProcess from "node:child_process";
import { syncBuiltinESMExports } from "node:module";
import net from "node:net";
import path from "node:path";
import { refuseHostedRelay, refuseRealOnes, refuseWithoutAddress } from "../../src/programs.ts";

/** Where Paseo and the port listen when nobody says otherwise. */
const USUAL_PORTS = [6767, 6869];
const OPENERS = ["open", "xdg-open"];

refuseRealOnes(process.env);
if (process.argv.includes("--relay")) {
  const at = process.argv.indexOf("--home");
  refuseHostedRelay({ ...process.env, ...(at > 0 && { PASEO_HOME: process.argv[at + 1] }) });
}

const connect = net.Socket.prototype.connect;
net.Socket.prototype.connect = function (...args) {
  const [first] = args.flat();
  const port = Number(typeof first === "object" ? first?.port : first);
  if (!USUAL_PORTS.includes(port)) return connect.apply(this, args);
  const error = new Error(`connect ECONNREFUSED: the tests keep away from port ${port}`);
  return this.destroy(Object.assign(error, { code: "ECONNREFUSED" }));
};

for (const name of ["spawn", "spawnSync", "execFile", "execFileSync"]) {
  const start = childProcess[name];
  childProcess[name] = function (program, ...rest) {
    if (OPENERS.includes(path.basename(program)) || /Paseo\.app|[/\\]Paseo$/.test(program)) {
      throw new Error(`The tests must not open ${program}`);
    }
    // The daemon of `paseo start`, `paseo daemon run` or `paseo` alone.
    const args = Array.isArray(rest[0]) ? rest[0].map(String) : [];
    const entry = args.findIndex((arg) => arg.includes("supervisor-entrypoint"));
    if (entry >= 0) {
      refuseWithoutAddress(rest[1]?.env ?? process.env);
      const daemon = process.env.PARITY_DAEMON;
      if (daemon) return start.call(this, daemon, args.slice(entry + 1), ...rest.slice(1));
    }
    return start.call(this, program, ...rest);
  };
}
syncBuiltinESMExports();
