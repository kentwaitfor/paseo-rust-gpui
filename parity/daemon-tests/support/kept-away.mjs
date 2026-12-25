// Loaded into each `paseo` command of the tests. It must not reach the user's own Paseo or open the user's programs.
import childProcess from "node:child_process";
import { syncBuiltinESMExports } from "node:module";
import net from "node:net";
import path from "node:path";
import { refuseRealOnes, refuseWithoutAddress } from "../../src/programs.ts";

/** Where Paseo and the port listen when nobody says otherwise. */
const USUAL_PORTS = [6767, 6869];
const OPENERS = ["open", "xdg-open"];

refuseRealOnes(process.env);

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
    if (args.some((arg) => arg.includes("supervisor-entrypoint"))) refuseWithoutAddress(rest[1]?.env ?? process.env);
    return start.call(this, program, ...rest);
  };
}
syncBuiltinESMExports();
