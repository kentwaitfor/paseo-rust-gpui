// What Paseo 0.22.4 does with the files that a client sends, seen from outside. Paseo's own tests for this look into
// its upload store (packages/server/src/server/file-upload/index.test.ts).
import { appendFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { encodeFileTransferFrame, FileTransferOpcode } from "@getpaseo/protocol/binary-frames/index";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

type Frame = Parameters<typeof encodeFileTransferFrame>[0];
type Answer = { requestId: string; error: string | null; file: { path: string } | null };

/** The client sends these itself, but only whole files. */
interface Raw {
  sendSessionMessageStrict(message: object): void;
  sendBinaryFrame(bytes: Uint8Array): unknown;
}

let ctx: DaemonTestContext;
let raw: Raw;
let answers: Answer[];

beforeEach(async () => {
  ctx = await createDaemonTestContext({});
  raw = ctx.client as unknown as Raw;
  answers = [];
  ctx.client.on("file.upload.response", (message) => answers.push(message.payload as Answer));
});

afterEach(() => ctx?.cleanup());

const modifiedAt = "2026-01-01T00:00:00.000Z";
const folder = () => path.join(ctx.daemon.paseoHome, "uploads");
const kept = () => (existsSync(folder()) ? readdirSync(folder()) : []);

function ask(requestId: string, fileName = "a.txt"): void {
  const about = { fileName, mimeType: "text/plain", size: 5, modifiedAt, requestId };
  raw.sendSessionMessageStrict({ type: "file.upload.request", ...about });
}

/** `(` begins the file, `)` ends it, and the rest are its bytes. */
function send(requestId: string, parts: string[]): void {
  const metadata = { mime: "text/plain", size: 5, encoding: "binary", modifiedAt, fileName: "a.txt" } as const;
  for (const part of parts) {
    let frame: Frame = { opcode: FileTransferOpcode.FileChunk, requestId, payload: Buffer.from(part) };
    if (part === "(") frame = { opcode: FileTransferOpcode.FileBegin, requestId, metadata };
    if (part === ")") frame = { opcode: FileTransferOpcode.FileEnd, requestId };
    raw.sendBinaryFrame(encodeFileTransferFrame(frame));
  }
}

async function answerTo(requestId: string): Promise<Answer> {
  return expect.poll(() => answers.find((answer) => answer.requestId === requestId), { timeout: 10_000 })
    .toBeDefined()
    .then(() => answers.find((answer) => answer.requestId === requestId)!);
}

test("an upload keeps its name, except for what a disk cannot hold", async () => {
  const names = {
    "日本 (1).png": "日本 (1).png",
    "a/b/c.txt": "c.txt",
    'a\\b:c*?.t|<>"': "a_b_c__.t____",
    "x\u0001y\u0085z": "x_y_z",
    "  x  ": "x",
    "..": "upload",
    "/": "upload",
    [`${"日".repeat(120)}.png`]: `${"日".repeat(83)}.png`,
    [`a.${"e".repeat(300)}`]: `a.${"e".repeat(253)}`,
  };
  for (const [fileName, saved] of Object.entries(names)) {
    const { file, error } = await ctx.client.uploadFile({ fileName, mimeType: "text/plain", bytes: Buffer.from("hello") });
    expect({ error, name: file?.fileName }).toEqual({ error: null, name: saved });
    expect(path.basename(file!.path)).toBe(saved);
    expect(readFileSync(file!.path, "utf8")).toBe("hello");
  }
});

test.each([
  { parts: ["(", "("], error: "Upload begin frame repeated." },
  { parts: ["(", "he", "(", ")"], error: "Upload begin frame repeated." },
  { parts: ["hello", "(", ")"], error: "Upload chunks arrived before file begin." },
  { parts: [")"], error: "Upload ended before file begin." },
  { parts: ["(", "hello", "!", ")"], error: "Upload exceeded declared size: expected 5, received 6." },
  { parts: ["(", "hel", ")"], error: "Upload size mismatch: expected 5, received 3." },
])("$parts is refused, and nothing of it stays", async ({ parts, error }) => {
  ask("wrong");
  send("wrong", parts);
  expect(await answerTo("wrong")).toEqual({ requestId: "wrong", file: null, error });
  await expect.poll(kept).toEqual([]);
});

test.each([
  { what: "was deleted", change: (file: string) => rmSync(file), error: "Uploaded file is missing on disk." },
  {
    what: "grew",
    change: (file: string) => appendFileSync(file, "!!"),
    error: "Uploaded file size mismatch: expected 5, found 7 on disk.",
  },
  {
    what: "became a folder",
    change: (file: string) => {
      rmSync(file);
      mkdirSync(file);
    },
    error: "Uploaded file is not a regular file.",
  },
  {
    what: "became a link",
    change: (file: string) => {
      rmSync(file);
      writeFileSync(`${file}.other`, "hello");
      symlinkSync(`${file}.other`, file);
    },
    error: "Uploaded file is not a regular file.",
  },
])("an upload is refused if its file $what before the end", async ({ change, error }) => {
  ask("changed");
  send("changed", ["(", "hello"]);
  const file = () => path.join(folder(), kept()[0] ?? "none", "a.txt");
  await expect.poll(() => existsSync(file()) && readFileSync(file(), "utf8")).toBe("hello");
  change(file());
  send("changed", [")"]);
  expect(await answerTo("changed")).toEqual({ requestId: "changed", file: null, error });
  await expect.poll(kept).toEqual([]);
});

test("asking again replaces the first upload, and pieces that nobody expects do nothing", async () => {
  ask("twice");
  send("twice", ["(", "old"]);
  ask("twice", "b.txt");
  send("twice", ["(", "hello", ")", "more", ")", "("]);
  send("unknown", ["(", "hello", ")"]);
  const { file } = await answerTo("twice");
  expect(path.basename(file!.path)).toBe("b.txt");
  await ctx.client.uploadFile({ fileName: "later", mimeType: "text/plain", bytes: new Uint8Array() });
  expect(answers).toHaveLength(2);
  expect(readFileSync(file!.path, "utf8")).toBe("hello");
  await expect.poll(() => kept().length).toBe(2);
});
