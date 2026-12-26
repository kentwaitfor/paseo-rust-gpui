// Asks the original app for the commands that go on with an agent's chat in a terminal. The Rust client has to write the
// same: see paseo-client/src/resume.rs.
//
//   node record-resume.mjs <Paseo's source, at the version of the port> <file>

import { writeFileSync } from "node:fs";

import { buildApp } from "./original-app.mjs";

const [source, file] = process.argv.slice(2);
const app = await buildApp(source, `export { buildProviderCommand } from "@/utils/provider-command-templates";`, {});

const settings = {
  work: { extends: "claude", env: { CLAUDE_CONFIG_DIR: "/data/my work", PLAIN: "a/b:c=1@x%+-_.", EMPTY: "" } },
  night: { extends: "work", env: { PLAIN: "it's $HOME", LAST: "ä", "NOT-A-NAME": "x", "9TH": "x", NUMBER: 9 } },
  claude: { env: { LAST: "claude's", OWN: "1" } },
  codex: { env: "none" },
  loop: { extends: "pool", env: { A: "1" } },
  pool: { extends: "loop" },
  itself: { extends: "itself" },
  empty: { extends: "" },
  odd: { extends: 7 },
  lost: { extends: "gone" },
  pi: { extends: "claude", env: ["x"] },
  far: { extends: "opencode", env: null },
};
const lines = [];
for (const provider of ["claude", "codex", "hermes", "pi", "omp", "opencode", "copilot", "", ...Object.keys(settings)]) {
  for (const own of [{}, settings]) {
    const session = "0b-7 $1";
    const command = app.buildProviderCommand({ provider, id: "resume", sessionId: session, providers: own });
    lines.push(`${JSON.stringify({ provider, session, settings: own, command })}\n`);
  }
}
writeFileSync(file, lines.join(""));
