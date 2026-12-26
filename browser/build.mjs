#!/usr/bin/env node
// Builds the program that runs Chromium, and puts Chromium's files beside it. On a Mac both become an app bundle.
//
//   node browser/build.mjs
//   --into <folder>    put it there and not in browser/target/paseo-browser-host
//   --test             also run its tests, which start the real Chromium
//   --clipboard        with --test on a Mac: also run those that replace what the person has copied
//   --apparmor         only print the file that Ubuntu needs in /etc/apparmor.d to allow its sandbox

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { createReadStream, createWriteStream, existsSync, readdirSync } from "node:fs";
import { chmod, copyFile, cp, mkdir, rename, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import { Readable } from "node:stream";
import { pipeline } from "node:stream/promises";
import { parseArgs } from "node:util";

const TARGET = path.join(import.meta.dirname, "target");
const PROGRAM = "paseo-browser-host";
const FRAMEWORK = "Chromium Embedded Framework.framework";

/** CEF, which is Chromium as a library, built by its own project. New ones come out about every week. */
const CEF = {
  version: "156.0.35+gee5e2fa+chromium-156.0.8078.149",
  // The `cef` crate takes no newer one than the one it was made for, though CEF keeps later ones of a major version
  // compatible. So it is told this number.
  crate: "156.0.31",
  linux: {
    x64: { name: "linux64", sha256: "97cfc0203daef493db706a177155d45ff086f6f34c6cf7dda9869c11f8cae663" },
    arm64: { name: "linuxarm64", sha256: "0b846011517d8e712add0ecb2b5642c8bc23e10c0885c45eca78819a58e2a575" },
  },
  darwin: {
    arm64: { name: "macosarm64", sha256: "0e5581353f2afa0dcc514a11e64a69e3b168da04d5e85d92b8c820b69847d6fd" },
  },
};

const run = (command, args, options) => execFileSync(command, args, { stdio: "inherit", ...options });

async function sha256(file) {
  const hash = createHash("sha256");
  await pipeline(createReadStream(file), hash);
  return hash.digest("hex");
}

async function download({ name, sha256: expected }) {
  const file = `cef_binary_${CEF.version}_${name}_minimal.tar.xz`;
  const archive = path.join(TARGET, file);
  if (!existsSync(archive)) {
    console.log(`Downloading ${file}`);
    const answer = await fetch(`https://cef-builds.spotifycdn.com/${encodeURIComponent(file)}`);
    if (!answer.ok) throw new Error(`The download failed with ${answer.status}.`);
    await mkdir(TARGET, { recursive: true });
    await pipeline(Readable.fromWeb(answer.body), createWriteStream(`${archive}.part`));
    await rename(`${archive}.part`, archive);
  }
  const found = await sha256(archive);
  if (found !== expected) {
    await rm(archive);
    throw new Error(`${file} is not the expected one: its SHA-256 is ${found}. It was removed.`);
  }
  return archive;
}

/** Gives the folder with CEF as the `cef` crate wants it: on Linux, the libraries and the headers in one place. */
async function unpack(platform) {
  const folder = path.join(TARGET, `cef-${CEF.version}-${platform.name}`);
  if (existsSync(folder)) return folder;
  const archive = await download(platform);
  const fresh = `${folder}.part`;
  await rm(fresh, { recursive: true, force: true });
  await mkdir(fresh, { recursive: true });
  run("tar", ["-xJf", archive, "-C", fresh, "--strip-components=1"]);
  if (process.platform === "linux") await flatten(fresh);
  await writeFile(path.join(fresh, "archive.json"), JSON.stringify({ type: "minimal", name: `cef_binary_${CEF.crate}`, sha1: "" }));
  await rename(fresh, folder);
  await rm(archive);
  return folder;
}

async function flatten(fresh) {
  for (const part of ["Release", "Resources"]) {
    for (const file of readdirSync(path.join(fresh, part))) await rename(path.join(fresh, part, file), path.join(fresh, file));
    await rm(path.join(fresh, part), { recursive: true });
  }
  // The debugging symbols are four fifths of it, and the crate copies it around.
  run("strip", ["--strip-unneeded", path.join(fresh, "libcef.so")]);
}

/** What Chromium needs to run, and whose work is in it. The helper for old kernels, which would need root, stays out. */
const isNeeded = (file) => /\.(so(\.\d+)?|pak|dat|bin)$|^(locales|vk_swiftshader_icd\.json|CREDITS\.html)$/.test(file);

/** Where the program is in its folder. */
const programIn = (folder) =>
  process.platform === "darwin" ? path.join(folder, `${PROGRAM}.app/Contents/MacOS`, PROGRAM) : path.join(folder, PROGRAM);

async function assemble(cef, folder) {
  await mkdir(folder, { recursive: true });
  for (const file of readdirSync(cef).filter(isNeeded)) {
    // A program that still runs keeps its old file this way.
    await rm(path.join(folder, file), { recursive: true, force: true });
    await cp(path.join(cef, file), path.join(folder, file), { recursive: true });
  }
  await copyFile(path.join(cef, "LICENSE.txt"), path.join(folder, "CEF-LICENSE.txt"));
  const program = programIn(folder);
  await rm(program, { force: true });
  await copyFile(path.join(TARGET, "release", PROGRAM), program);
  await chmod(program, 0o755);
  return program;
}

const infoPlist = (name, identifier) => `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>${name}</string>
  <key>CFBundleIdentifier</key><string>${identifier}</string>
  <key>CFBundleName</key><string>${name}</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${CEF.version.split("+")[0]}</string>
  <key>CFBundleVersion</key><string>${CEF.version.split("+")[0]}</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSUIElement</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
</dict>
</plist>
`;

/** Chromium starts a helper of its own for each kind of work, and finds it by its name. */
// Chromium has one more, for notifications. It is not confined, and pages get no notifications.
const HELPERS = ["", " (GPU)", " (Plugin)", " (Renderer)"];

/** The same as `assemble` for a Mac, which finds libraries and helpers only in the folders of an app bundle. */
async function bundle(cef, folder) {
  const app = path.join(folder, `${PROGRAM}.app`);
  const identifier = "io.github.kentwaitfor.paseo-rust-gpui.browser-host";
  // One that still runs keeps its old files this way.
  await rm(app, { recursive: true, force: true });
  const add = async (place, name, from, id) => {
    await mkdir(path.join(place, "Contents/MacOS"), { recursive: true });
    await writeFile(path.join(place, "Contents/Info.plist"), infoPlist(name, id));
    await copyFile(path.join(TARGET, "release", from), path.join(place, "Contents/MacOS", name));
  };
  await add(app, PROGRAM, PROGRAM, identifier);
  const inside = path.join(app, "Contents/Frameworks");
  await cp(path.join(cef, "Release", FRAMEWORK), path.join(inside, FRAMEWORK), { recursive: true, verbatimSymlinks: true });
  for (const kind of HELPERS) {
    const name = `${PROGRAM} Helper${kind}`;
    await add(path.join(inside, `${name}.app`), name, "paseo-browser-helper", `${identifier}.helper`);
  }
  const resources = path.join(app, "Contents/Resources");
  await mkdir(resources);
  await copyFile(path.join(cef, "CREDITS.html"), path.join(resources, "CREDITS.html"));
  await copyFile(path.join(cef, "LICENSE.txt"), path.join(resources, "CEF-LICENSE.txt"));
  // Only for this machine. A Mac starts nothing without any signature.
  run("codesign", ["--force", "--deep", "--sign", "-", app]);
  return programIn(folder);
}

const appArmor = (program) => `abi <abi/4.0>,
include <tunables/global>

profile ${PROGRAM} "${program}" flags=(unconfined) {
  userns,
}
`;

async function main() {
  const { values: options } = parseArgs({
    options: {
      into: { type: "string", default: path.join(TARGET, PROGRAM) },
      test: { type: "boolean", default: false },
      clipboard: { type: "boolean", default: false },
      apparmor: { type: "boolean", default: false },
    },
  });
  const folder = path.resolve(options.into);
  if (options.apparmor) {
    process.stdout.write(appArmor(path.join(folder, PROGRAM)));
    return;
  }
  const platform = CEF[process.platform]?.[process.arch];
  if (!platform) throw new Error(`There is no way yet to build it for ${process.platform} on ${process.arch}.`);
  const cef = await unpack(platform);
  const cargo = (args, cwd = import.meta.dirname) =>
    run("cargo", args, {
      cwd,
      env: { ...process.env, CEF_PATH: cef, CARGO_TARGET_DIR: TARGET, PASEO_BROWSER_HOST: programIn(folder) },
    });
  cargo(["build", "--locked", "--release"]);
  console.log(`Built ${await (process.platform === "darwin" ? bundle : assemble)(cef, folder)}`);
  // Each test starts a Chromium of its own.
  if (options.test) {
    cargo(["test", "--locked", "--release", "--", "--test-threads=4"]);
    // These share one clipboard, so they can't run side by side.
    if (options.clipboard) cargo(["test", "--locked", "--release", "--", "--ignored", "--test-threads=1"]);
    const clients = path.join(import.meta.dirname, "..", "clients");
    cargo(["test", "--locked", "-p", "paseo-browser-program", "--test", "real", "--", "--ignored"], clients);
  }
}

try {
  await main();
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
