// Runs the original daemon for a test, with a home of its own. It says where it listens, restarts
// on the line "restart", and ends when nobody listens to it any more.
//
//   node daemon.ts [password]

import { mkdtemp, realpath, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import { Daemon, originalDaemon } from "../../parity/src/daemon.ts";

const home = await mkdtemp(path.join(await realpath(os.tmpdir()), "paseo-client-test-"));
const password = process.argv[2];
const daemon = await Daemon.start(originalDaemon(), {
  userHome: home,
  logFile: path.join(home, "daemon.log"),
  env: password ? { PASEO_PASSWORD: password } : {},
});
try {
  console.log(daemon.url);
  for await (const line of createInterface({ input: process.stdin })) {
    if (line === "restart") await daemon.restart();
    if (line === "stop") await daemon.stop();
    console.log(daemon.url);
  }
} finally {
  await daemon.stop();
  await rm(home, { recursive: true, force: true });
}
