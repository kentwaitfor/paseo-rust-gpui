import { afterEach, beforeEach, expect, test } from "vitest";
import { execFileSync } from "node:child_process";
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  realpathSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let ctx: DaemonTestContext;
let root: string;
let cwd: string;

beforeEach(async () => {
  root = realpathSync(mkdtempSync(path.join(tmpdir(), "changing-files-")));
  cwd = path.join(root, "work");
  mkdirSync(cwd);
  ctx = await createDaemonTestContext({ paseoHomeRoot: path.join(root, "home") });
});

afterEach(async () => {
  await ctx?.cleanup();
  rmSync(root, { recursive: true, force: true });
});

const at = (name: string) => path.join(cwd, name);
const text = (name: string) => readFileSync(at(name), "utf8");

function known(name: string) {
  const about = statSync(at(name), { bigint: true });
  return {
    expectedModifiedAt: about.mtime.toISOString(),
    expectedRevision: `${about.dev}:${about.ino}:${about.size}:${about.mtimeNs}`,
  };
}

function git(...args: string[]) {
  const person = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
  return execFileSync("git", [...person, ...args], { cwd, encoding: "utf8" });
}

test("a file is written unless somebody else changed it", async () => {
  writeFileSync(at("a.sh"), "one");
  chmodSync(at("a.sh"), 0o750);
  const first = known("a.sh");
  const write = (content: string, expected = first) =>
    ctx.client.writeFile({ cwd, path: "a.sh", content, ...expected });

  expect(await write("two")).toMatchObject({
    status: "written",
    size: 3,
    revision: known("a.sh").expectedRevision,
  });
  expect(statSync(at("a.sh")).mode & 0o777).toBe(0o750);
  expect(await write("three")).toMatchObject({
    status: "conflict",
    version: { status: "ready", cwd, path: "a.sh", size: 3 },
  });
  expect(text("a.sh")).toBe("two");
  rmSync(at("a.sh"));
  expect(await write("four")).toMatchObject({ status: "conflict", version: { status: "missing" } });
  expect(readdirSync(cwd)).toEqual([]);
});

test("only text of at most one megabyte is written as text", async () => {
  writeFileSync(at("binary"), Buffer.from([0, 1]));
  writeFileSync(at("a.txt"), "a");
  const write = (name: string, content: string, contentEncoding?: "base64") =>
    ctx.client.writeFile({ cwd, path: name, content, contentEncoding, ...known(name) });
  const error = (message: string) => ({ status: "error", error: message });

  expect(await write("binary", "x")).toEqual(error("Binary files cannot be edited"));
  expect(await write("binary", "AAEC", "base64")).toMatchObject({ status: "written", size: 3 });
  expect(await write("a.txt", "é".repeat(524_289))).toEqual(error("File is too large to edit"));
  expect(await write("a.txt", "é".repeat(524_288))).toMatchObject({ status: "written" });
});

test("files and folders are made, renamed, copied and deleted", async () => {
  const made = async (parentPath: string, name: string, kind: "file" | "directory") => {
    const { path, error } = await ctx.client.createFileEntry({ cwd, parentPath, name, kind });
    return error ?? path;
  };
  expect(await made(".", " sub ", "directory")).toBe("sub");
  expect(await made("sub", "a.txt", "file")).toBe("sub/a.txt");
  expect(await made("sub", "a.txt", "file")).toBe('"a.txt" already exists');
  expect(await made("sub", "../b", "file")).toBe("Name cannot contain path separators");
  expect(await made("sub", "..", "file")).toBe("Invalid name");

  writeFileSync(at("sub/a.txt"), "a");
  const renamed = await ctx.client.renameFileEntry({ cwd, path: "sub/a.txt", name: "A.txt" });
  expect(renamed).toMatchObject({ success: true, renamedPath: "sub/A.txt" });
  const copied = async (path: string) => {
    return (await ctx.client.duplicateFileEntry({ cwd, path })).duplicatedPath;
  };
  expect(await copied("sub/A.txt")).toBe("sub/A copy.txt");
  expect(await copied("sub/A.txt")).toBe("sub/A copy 2.txt");
  expect(await copied("sub")).toBe("sub copy");
  expect(text("sub copy/A copy 2.txt")).toBe("a");

  symlinkSync("sub", at("link"));
  for (const path of ["link", "sub copy"]) {
    expect(await ctx.client.deleteFileEntry({ cwd, path })).toMatchObject({ success: true });
  }
  expect(readdirSync(cwd)).toEqual(["sub"]);
  expect(readdirSync(at("sub"))).toHaveLength(3);
  expect(await ctx.client.deleteFileEntry({ cwd, path: "link" })).toMatchObject({
    success: false,
    error: "File or folder no longer exists",
  });
});

test("a renamed file keeps its place in Git", async () => {
  git("init", "-q");
  writeFileSync(at("odd [1].txt"), "a");
  git("add", ".");
  git("commit", "-qm", "one");
  writeFileSync(at("new.txt"), "a");
  await ctx.client.renameFileEntry({ cwd, path: "odd [1].txt", name: "even.txt" });
  await ctx.client.renameFileEntry({ cwd, path: "new.txt", name: "newer.txt" });
  expect(git("status", "--porcelain")).toBe('R  "odd [1].txt" -> even.txt\n?? newer.txt\n');
});

test("nothing outside of the folder and nothing of the daemon changes", async () => {
  writeFileSync(path.join(root, "outside.txt"), "a");
  symlinkSync("..", at("up"));
  const outside = "Access outside of workspace is not allowed";
  for (const name of ["../outside.txt", "up/outside.txt"]) {
    expect(await ctx.client.deleteFileEntry({ cwd, path: name })).toMatchObject({ error: outside });
    expect(await ctx.client.duplicateFileEntry({ cwd, path: name })).toMatchObject({ error: outside });
    expect(await ctx.client.renameFileEntry({ cwd, path: name, name: "b" })).toMatchObject({
      error: outside,
    });
  }
  for (const what of ["rename", "duplicate", "delete"] as const) {
    const input = { cwd, path: ".", name: "b" };
    const answer = await {
      rename: () => ctx.client.renameFileEntry(input),
      duplicate: () => ctx.client.duplicateFileEntry(input),
      delete: () => ctx.client.deleteFileEntry(input),
    }[what]();
    expect(answer.error).toBe(`Cannot ${what} the workspace root`);
  }
  const home = ctx.daemon.paseoHome;
  const own = await ctx.client.deleteFileEntry({ cwd: home, path: "daemon-keypair.json" });
  expect(own.error).toBe("Access to Paseo daemon state is not allowed");
  expect(existsSync(path.join(home, "daemon-keypair.json"))).toBe(true);
  expect(readdirSync(root).sort()).toEqual(["home", "outside.txt", "work"]);
});

test("a file is downloaded once, under its own name", async () => {
  writeFileSync(at("été (1).txt"), "summer");
  const offer = await ctx.client.requestDownloadToken(cwd, "été (1).txt");
  expect(offer).toMatchObject({ fileName: "été (1).txt", mimeType: "text/plain", size: 6 });
  const get = (token: string | null) =>
    fetch(`http://127.0.0.1:${ctx.daemon.port}/api/files/download?token=${token}`);
  const file = await get(offer.token);
  expect(file.status).toBe(200);
  expect(file.headers.get("content-type")).toBe("text/plain");
  expect(file.headers.get("content-length")).toBe("6");
  expect(file.headers.get("content-disposition")).toBe(
    "attachment; filename=\"?t? (1).txt\"; filename*=UTF-8''%C3%A9t%C3%A9%20%281%29.txt",
  );
  expect(await file.text()).toBe("summer");
  const again = await get(offer.token);
  expect([again.status, await again.json()]).toEqual([403, { error: "Invalid or expired token" }]);

  const gone = await ctx.client.requestDownloadToken(cwd, "été (1).txt");
  rmSync(at("été (1).txt"));
  expect((await get(gone.token)).status).toBe(404);
});

test("an error names the part of a folder that cannot be deleted", async () => {
  const names = () => readdirSync(at("in"), { recursive: true }).sort();
  const remove = async (locked: string, mode: number) => {
    chmodSync(at(locked), mode);
    const answer = await ctx.client.deleteFileEntry({ cwd, path: "in" });
    chmodSync(at(locked), 0o755);
    return answer.error;
  };
  mkdirSync(at("in/deep"), { recursive: true });
  mkdirSync(at("in/other"));
  for (const name of ["in/deep/file", "in/other/file", "in/plain"]) writeFileSync(at(name), "");
  const all = names();

  expect(await remove(".", 0o555)).toBe(`EACCES: permission denied, rmdir '${at("in")}'`);
  expect(names()).toEqual(all);
  // The rest is deleted all the same.
  expect(await remove("in/deep", 0o555)).toBe(`EACCES: permission denied, unlink '${at("in/deep/file")}'`);
  expect(names()).toEqual(["deep", "deep/file"]);
  expect(await remove("in/deep", 0o000)).toBe(`EACCES: permission denied, scandir '${at("in/deep")}'`);
  expect(await remove("in", 0o555)).toBe(`EACCES: permission denied, rmdir '${at("in/deep")}'`);
  expect(names()).toEqual(["deep", "deep/file"]);
  expect(await ctx.client.deleteFileEntry({ cwd, path: "in" })).toMatchObject({ error: null });
  expect(readdirSync(cwd)).toEqual([]);
});

test("a name with a zero byte is refused in the words of Node.js", async () => {
  writeFileSync(at("a.txt"), "");
  const refused = (shown: string) =>
    `The argument 'path' must be a string, Uint8Array, or URL without null bytes. Received ${shown}`;
  for (const kind of ["file", "directory"] as const) {
    const answer = await ctx.client.createFileEntry({ cwd, parentPath: ".", name: "x\0'y", kind });
    expect(answer.error).toBe(refused(`"${cwd}/x\\x00'y"`));
  }
  const renamed = await ctx.client.renameFileEntry({ cwd, path: "a.txt", name: "b\0" });
  expect(renamed.error).toBe(refused(`'${cwd}/b\\x00'`));
  for (const answer of [
    await ctx.client.deleteFileEntry({ cwd, path: "c\0" }),
    await ctx.client.duplicateFileEntry({ cwd, path: "c\0" }),
  ]) {
    expect(answer.error).toBe(refused(`'${cwd}/c\\x00'`));
  }
  expect(readdirSync(cwd)).toEqual(["a.txt"]);
});
