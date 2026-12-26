// Lets the original desktop app ask made-up shells for their variables, and writes down how it asks and what it makes of
// the answers. No shell starts. The Rust client has to do the same: see paseo-shell-environment/tests/original.rs.
//
//   node record-login-shell.mjs <Paseo's source, at the version of the port> <file> [--stories 120] [--seed 1]

import { writeFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { buildApp } from "./original-app.mjs";
import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "120" }, seed: { type: "string", default: "1" } },
});
const [source, file] = positionals;
const builtin = (name) => `module.exports = process.getBuiltinModule("${name}");`;
const app = await buildApp(source, `
  export { inheritLoginShellEnv } from "../../desktop/src/login-shell-env";
`, {
  "node:child_process": builtin("node:child_process"), "node:crypto": builtin("node:crypto"),
  "node:os": builtin("node:os"), "node:path": builtin("node:path"),
  "electron-log/main": "module.exports = {};",
});

const IMAGE = "/tmp/.mount_Paseo";
const RUNS = `'${process.execPath}' -p `;

function story(seed) {
  const random = randomFrom(seed);
  const chance = (often) => random() < often;
  const pick = (list) => list[Math.floor(random() * list.length)];

  const own = { PATH: pick(["/usr/bin:/bin", `${IMAGE}/usr/bin:/usr/bin`]), HOME: "/home/me" };
  const set = (often, name, ...all) => {
    if (chance(often)) own[name] = pick(all);
  };
  set(0.85, "SHELL", "/bin/zsh", "/bin/bash", "/usr/bin/fish", "/bin/tcsh", "/bin/csh", "/opt/nu", "/usr/bin/xonsh", "/usr/bin/pwsh", "/opt/powershell-preview", "zsh", "");
  set(0.4, "PASEO_SHELL_ENV_TIMEOUT_MS", "1234", "1", " +20 s", "0", "-5", "soon", "2.9", "");
  set(0.3, "XDG_RUNTIME_DIR", "/run/user/1");
  for (const name of ["PASEO_NODE_ENV", "PASEO_DESKTOP_MANAGED", "PASEO_SUPERVISED", "ELECTRON_RUN_AS_NODE", "ELECTRON_NO_ATTACH_CONSOLE", "OWD"]) set(0.2, name, "own", "");
  set(0.3, "APPDIR", IMAGE);
  set(0.3, "APPIMAGE", "/opt/Paseo.AppImage");
  const platform = pick(["darwin", "linux"]);
  const known = pick(["/bin/zsh", "/bin/false", "", null]);

  let time = 1000;
  const asked = [];
  const spawnSync = (shell, args, { argv0, env, timeout }) => {
    const command = args.at(-1);
    const mark = /[0-9a-f]{12}/.exec(command)[0];
    // Without the program itself and the mark, which are never the same.
    const written = command.startsWith("import") ? command.replaceAll(mark, "MARK") : `${command.slice(0, command.indexOf(RUNS))}PRINT`;
    // These two are for Electron.
    const { ELECTRON_RUN_AS_NODE, ELECTRON_NO_ATTACH_CONSOLE, ...variables } = env;

    const said = { ...(chance(0.8) ? variables : {}), PATH: "/tools:/usr/bin", ...(chance(0.4) ? { SAID: pick(["a\nb", "}{", `"ä"`, "\u2028"]) } : {}) };
    for (const name of ["XDG_RUNTIME_DIR", "ELECTRON_RUN_AS_NODE", "ELECTRON_NO_ATTACH_CONSOLE"]) if (chance(0.4)) said[name] = "shell";
    const json = JSON.stringify(said);
    const output = pick([
      ...Array(4).fill(`Welcome\n${mark}${json}${mark}\n`), `${mark}{ ${mark}${json}${mark}`, `$ ${mark}${mark}{}\n${mark}${json}${mark}${mark}`,
      `$ ${mark} ${mark}${json}${mark}`, `${mark}${json}${mark} ${mark}${json}${mark}`,
      `${mark} ${json} ${mark}`, `${mark}{no}${mark}`, `${mark}${json}`, "Welcome\n", "",
    ]);
    const stderr = pick(["", "no terminal\n"]);
    const end = pick([...Array(5).fill("fine"), "late", "missing", "signal", "code"]);
    const took = end === "late" ? timeout : pick([0, 3, 700, 20_000]);
    time += took;
    const result = {
      fine: { status: 0, signal: null }, code: { status: 3, signal: null }, signal: { status: null, signal: "SIGHUP" },
      late: { status: null, signal: "SIGTERM", error: Object.assign(new Error("spawnSync ETIMEDOUT"), { code: "ETIMEDOUT" }) },
      missing: { status: null, signal: null, error: Object.assign(new Error("spawnSync ENOENT"), { code: "ENOENT" }) },
    }[end];
    asked.push({
      shell, name: argv0 ?? null, args: [...args.slice(0, -1), written], variables, time: timeout,
      end, output: output.replaceAll(mark, "MARK"), stderr, took,
    });
    return { ...result, stdout: output, stderr };
  };
  const variables = { ...own };
  const reasons = [];
  let applied = false;
  const logger = {
    info: (what) => (applied ||= what === "[login-shell-env] applied"),
    warn: (what, { reason }) => what.includes("attempt failed") && reasons.push(reason),
  };
  app.inheritLoginShellEnv({
    env: variables, platform, now: () => time, spawnSync, logger,
    userInfo() {
      if (known === null) throw new Error("nobody");
      return { shell: known };
    },
  });
  return { platform, own, known, asked, reasons, applied, variables };
}

const stories = [];
for (let index = 0; index < Number(values.stories); index += 1) stories.push(story(Number(values.seed) * 100_000 + index));
writeFileSync(file, stories.map((one) => `${JSON.stringify(one)}\n`).join(""));
const reasons = stories.flatMap(({ reasons }) => reasons);
console.log(`${stories.length} stories, ${stories.filter(({ applied }) => applied).length} with an answer: ${JSON.stringify(Object.groupBy(reasons, (one) => one), (_, all) => (Array.isArray(all) ? all.length : all))}`);
