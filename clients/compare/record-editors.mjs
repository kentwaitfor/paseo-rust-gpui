// Asks the original app on made-up devices which editors are there and how it opens something in them. It starts none of
// them. The Rust client has to say the same: see paseo-editors/tests/original.rs.
//
//   node record-editors.mjs <Paseo's source, at the version of the port> <file> [--stories 80] [--seed 1]

import { writeFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { buildApp, partly } from "./original-app.mjs";
import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "80" }, seed: { type: "string", default: "1" } },
});
const [source, file] = positionals;
const app = await buildApp(source, `
  export { EDITOR_TARGETS } from "../../desktop/src/features/editor-targets/registry";
  export { createEditorTargetHandlers } from "../../desktop/src/features/editor-targets/handlers";
  export { createEditorTargetRuntime } from "../../desktop/src/features/editor-targets/runtime";
  export { createPreferredEditorPreference, resolvePreferredEditorId } from "@/hooks/use-preferred-editor";
`, {
  "node:path": `module.exports = process.getBuiltinModule("node:path");`,
  "react-native": partly(`Platform: { OS: "web", select: ({ web }) => web }`),
});

const HOME = "/home/me";
const WORKSPACE = "/work/App";
const IDS = app.EDITOR_TARGETS.map(({ id }) => id).filter((id) => id !== "explorer");
const NAMES = [
  "cursor", "trae", "kiro", "code", "code-insiders", "codium", "zed", "zeditor", "dev.zed.Zed", "antigravity-ide", "antigravity", "studio", "studio64",
  ...["idea", "aqua", "clion", "datagrip", "dataspell", "goland", "phpstorm", "pycharm", "rider", "rubymine", "rustrover", "webstorm"].flatMap((name) => [name, `${name}64`]),
];
const APPS = ["Cursor", "Visual Studio Code", "Visual Studio Code - Insiders", "VSCodium", "Zed", "Antigravity IDE", "Antigravity", "Android Studio", "Xcode"];
const IN_APPS = [
  "Cursor.app/Contents/Resources/app/bin/cursor", "Visual Studio Code.app/Contents/Resources/app/bin/code",
  "Visual Studio Code - Insiders.app/Contents/Resources/app/bin/code", "VSCodium.app/Contents/Resources/app/bin/codium",
  "Antigravity IDE.app/Contents/Resources/app/bin/antigravity-ide", "Antigravity.app/Contents/Resources/app/bin/antigravity",
  "Android Studio.app/Contents/MacOS/studio",
];
const IMAGE = "/tmp/.mount_Paseo";

async function story(seed) {
  const random = randomFrom(seed);
  const chance = (often) => random() < often;
  const pick = (list) => list[Math.floor(random() * list.length)];
  const some = (often, list) => list.filter(() => chance(often));
  const platform = pick(["darwin", "linux"]);
  const often = pick([0.03, 0.1, 0.3]);

  const env = {};
  const set = (often, name, ...all) => {
    if (chance(often)) env[name] = pick(all);
  };
  const lists = (name) => some(0.6, [IMAGE, `${IMAGE}/usr/${name}`, `${IMAGE}//a/../b/`, `${IMAGE}-other`, "/usr/bin", `/opt/${name}`, "", "bin", "~/bin"]).join(":");
  set(0.95, "PATH", "/usr/bin:/opt/bin", "/opt/bin::/usr/bin:", "/usr/bin", "", lists("PATH"));
  set(0.8, "HOME", HOME, HOME, "/other", "");
  set(0.3, "XDG_DATA_HOME", "/data", "");
  for (const name of ["PASEO_NODE_ENV", "PASEO_DESKTOP_MANAGED", "PASEO_SUPERVISED", "ELECTRON_RUN_AS_NODE", "ELECTRON_NO_ATTACH_CONSOLE", "PASEO_DESKTOP_SANDBOX_REASON", "ESBUILD_BINARY_PATH", "ARGV0", "OWD", "APPIMAGE_LIBRARY_PATH", "PASEO_HOME"]) set(0.3, name, "1");
  set(0.4, "CHROME_DESKTOP", "Paseo.desktop", "paseo-desktop.desktop", "other.desktop");
  set(0.4, "APPIMAGE", "/home/me/Paseo.AppImage", "");
  set(0.5, "APPDIR", IMAGE, `${IMAGE}/`, `/tmp/x/..//.mount_Paseo`, "", "mount");
  set(0.5, "LD_LIBRARY_PATH", lists("lib"), lists("lib").replaceAll(":", ";"), "/usr/lib;/opt/lib", "/usr/lib;/opt/lib", "");
  set(0.5, "XDG_DATA_DIRS", lists("share"));
  set(0.3, "GSETTINGS_SCHEMA_DIR", `${IMAGE}/usr/share/glib-2.0/schemas`, "/usr/share");

  const folders = ["/usr/bin", "/opt/bin", ...(platform === "linux" ? ["/data/flatpak/exports/bin", `${HOME}/.local/share/flatpak/exports/bin`, "/var/lib/flatpak/exports/bin"] : [])];
  const roots = ["/Applications", `${HOME}/Applications`, "/other/Applications", "/System/Applications"];
  const two = pick(NAMES.filter((name) => NAMES.includes(`${name}64`)));
  const paths = [
    ...some(0.3, [`/usr/bin/${two}`]), ...some(0.3, [`/opt/bin/${two}64`]),
    ...folders.flatMap((folder) => some(often, NAMES).map((name) => `${folder}/${name}`)),
    ...(platform === "darwin" || chance(0.2) ? roots.flatMap((root) => some(often, [...APPS.map((name) => `${name}.app`), ...IN_APPS]).map((name) => `${root}/${name}`)) : []),
    // Xcode opens only some workspaces, which needs more turns.
    ...some(0.8, platform === "darwin" ? ["/Applications/Xcode.app"] : []),
    ...some(0.9, [WORKSPACE, `${WORKSPACE}/`, `${WORKSPACE}/src/main.rs`, `${WORKSPACE}/a b`, HOME, `${HOME}/notes.md`, "/work", "/"]),
  ];
  const names = ["1.xcworkspace", "1.xcodeproj", "App.xcworkspace", "Other.xcworkspace", "App.xcodeproj", "Zeta.xcodeproj", "Äh.xcodeproj", "beta.xcodeproj", "work.xcodeproj", "Package.swift", "main.rs"];
  const listed = pick([...Array(9), "EACCES", "ENOTDIR", "EIO"]);
  const entries = some(pick([0.15, 0.4]), pick([names, names, names.slice(-3), names.slice(4)])).map((name) => ({
    name, kind: chance(0.85) ? (/xc/.test(name) ? "directory" : "file") : pick(["file", "directory", "other"]),
  }));

  let did;
  const child = {
    once(event, handler) {
      if (event === "spawn") queueMicrotask(handler);
      return child;
    },
    unref() {},
  };
  const runtime = app.createEditorTargetRuntime({
    platform, env, homeDirectory: HOME, pathExists: (path) => paths.includes(path),
    readDirectory() {
      if (listed) throw Object.assign(new Error("It can't be read"), { code: listed });
      return entries;
    },
    spawn(command, args, options) {
      if (!options.detached || options.shell || options.stdio !== "ignore") throw new Error("the story knows no such way");
      did = { start: command, args, env: options.env };
      return child;
    },
    async openPath(path) {
      did = { open: path };
      return "";
    },
    revealPath: (path) => (did = { reveal: path }),
    loadIcon: async (name) => ({ kind: "image", name }),
  });
  const handlers = app.createEditorTargetHandlers({ runtime });
  const attempt = async (act) => {
    did = null;
    try {
      const said = await act();
      return did ?? said;
    } catch ({ message }) {
      return { error: message };
    }
  };
  const offered = [];
  for (const workspace of [null, pick([WORKSPACE, `${WORKSPACE}/`, `${WORKSPACE}//`, "/", ` ${WORKSPACE} `, "work/App", "~/x"])]) {
    const is = await attempt(() => handlers.listTargets(workspace === null ? undefined : { workspacePath: workspace }));
    offered.push({ workspace, is });
  }
  const own = Array.isArray(offered[1].is) ? offered[1].is.map(({ id }) => id) : [];
  const opened = [];
  for (let turn = 0; turn < 8; turn += 1) {
    const ask = {
      editorId: turn === 0 && platform === "darwin" ? "xcode" : chance(0.75) && own.length > 0 ? pick(own) : pick([...IDS, "other", ` ${pick(IDS)} `]),
      workspacePath: turn === 0 || chance(0.85) ? WORKSPACE : pick([`${WORKSPACE}/`, "~", "~/", "~/../me/", "~\\notes.md", "work", ` ${WORKSPACE}\ufeff`, "/gone"]),
      ...(chance(0.7) ? { filePath: turn === 0 || chance(0.85) ? `${WORKSPACE}/${pick(["src/main.rs", "a b"])}` : pick(["~/notes.md", "~/./x/../notes.md", "~other", "src/main.rs", "/gone"]) } : {}),
      ...(chance(0.5) ? { line: pick([1, 42]) } : {}), ...(chance(0.4) ? { column: pick([1, 7]) } : {}),
    };
    opened.push({ ask, is: await attempt(() => handlers.openTarget(ask)) });
  }
  const path = pick([`${WORKSPACE}/src/main.rs`, "~/notes.md", "notes.md", "/gone"]);
  const byDefault = { path, is: await attempt(() => handlers.openDefaultApp({ path })) };

  const [host, project] = [pick(["h", `h"1`]), pick(["p", "remote:github.com/a/b", "Ä\\\u2028"])];
  const id = () => pick([...IDS.slice(0, 4), " zed ", "", " ", "gone"]);
  const key = `@paseo:preferred-editor:${JSON.stringify([host, project])}`;
  const kept = { ...(chance(0.6) ? { [key]: id() } : {}), ...(chance(0.5) ? { "@paseo:preferred-editor": id() } : {}) };
  const storage = {
    getItem: async (key) => kept[key] ?? null,
    setItem: async (key, value) => { written.push([key, value]); },
    removeItem: async () => {},
  };
  const before = { ...kept };
  const written = [];
  const preference = app.createPreferredEditorPreference({ scope: { serverId: host, projectId: project }, storage, queryClient: { setQueryData() {} } });
  const wants = await preference.queryOptions.queryFn();
  await preference.update("zed");
  const choice = { host, project, kept: before, wants, key: written[0][0], offered: own, chosen: app.resolvePreferredEditorId(own, wants) };
  return { platform, env, paths, entries, listed, offered, opened, byDefault, choice };
}

const stories = [];
for (let index = 0; index < Number(values.stories); index += 1) stories.push(await story(Number(values.seed) * 100_000 + index));
writeFileSync(file, stories.map((one) => `${JSON.stringify(one)}\n`).join(""));
const opened = stories.flatMap(({ opened }) => opened).map(({ is }) => (is.error ? is.error.replace(/[:/].*/, "") : Object.keys(is)[0]));
console.log(`${stories.length} stories: ${JSON.stringify(opened.reduce((all, what) => ({ ...all, [what]: (all[what] ?? 0) + 1 }), {}))}`);
