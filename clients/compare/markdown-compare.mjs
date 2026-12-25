// Compares what `markdown-pictures.ts` saved of the original with what the example `markdown` of paseo-ui drew into
// the same folder: where each piece of text is, and the pictures. A picture of both and of what differs is saved next
// to them.
//
//   node markdown-compare.mjs <folder> [part of a name] [--all]

import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { crc32, deflateSync, inflateSync } from "node:zlib";

const [folder, only = "", all] = process.argv.slice(2);
const TOLERANCE = 0.13;

for (const file of readdirSync(folder).filter((file) => file.endsWith("-port.json") && file.includes(only)).sort()) {
  const base = path.join(folder, file.replace("-port.json", ""));
  const original = JSON.parse(readFileSync(`${base}.json`, "utf8"));
  const port = JSON.parse(readFileSync(`${base}-port.json`, "utf8"));
  const [differ, count] = comparePlaces(
    original.lines.map(({ text, box }) => [text, box]),
    port.lines,
  );
  const one = read(`${base}-original.png`);
  const two = read(`${base}-port.png`);
  const { share, height } = comparePictures(one, two, `${base}-both.png`);
  console.log(
    `${path.basename(base)}: ${original.height.toFixed(2)} and ${port.height.toFixed(2)} high, ` +
      `${differ.length} of ${count} places differ, ${(share * 100).toFixed(2)}% of the pixels are far off in the first ${height} rows, which both have`,
  );
  for (const line of all ? differ : differ.slice(0, 5)) console.log(`    ${line}`);
}

function comparePlaces(original, port) {
  const plain = (lines) => lines.filter(([text]) => text.trim() !== "");
  const bare = (text) => text.replace(/\s/g, "");
  [original, port] = [plain(original), plain(port)];
  const differ = [];
  let [i, j] = [0, 0];
  while (i < original.length || j < port.length) {
    const [a, b] = [original[i], port[j]];
    if (!a || !b) {
      differ.push(`only one has ${JSON.stringify((a ?? b)[0])}`);
      break;
    }
    let [one, two] = [bare(a[0]), bare(b[0])];
    // Either may have split a line in more pieces.
    [i, j] = [i + 1, j + 1];
    while (one !== two) {
      if (one.length < two.length && two.startsWith(one) && original[i]) one += bare(original[i++][0]);
      else if (two.length < one.length && one.startsWith(two) && port[j]) two += bare(port[j++][0]);
      else break;
    }
    const off = [0, 1, 3].map((at) => Math.round((b[1][at] - a[1][at]) * 100) / 100);
    if (one !== two) differ.push(`${JSON.stringify(a[0])} is ${JSON.stringify(b[0])}`);
    else if (off.some((off) => Math.abs(off) > TOLERANCE)) differ.push(`${JSON.stringify(a[0].slice(0, 40))} is off by ${off}, from ${a[1]}`);
  }
  return [differ, original.length];
}

/** Finds the share of the pixels that anybody would see as different, in the part that both pictures have. */
function comparePictures(one, two, file) {
  const width = Math.max(one.width, two.width);
  const height = Math.max(one.height, two.height);
  const gap = 20;
  const both = { width: width * 3 + gap * 2, height, pixels: Buffer.alloc((width * 3 + gap * 2) * height * 3, 128) };
  let far = 0;
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      let most = 0;
      const row = y * both.width;
      for (let channel = 0; channel < 3; channel++) {
        const a = x < one.width && y < one.height ? one.pixels[(y * one.width + x) * 3 + channel] : 255;
        const b = x < two.width && y < two.height ? two.pixels[(y * two.width + x) * 3 + channel] : 0;
        both.pixels[(row + x) * 3 + channel] = a;
        both.pixels[(row + width + gap + x) * 3 + channel] = b;
        most = Math.max(most, Math.abs(a - b));
      }
      if (most > 80 && x < Math.min(one.width, two.width) && y < Math.min(one.height, two.height)) far++;
      both.pixels.fill(255 - most, (row + (width + gap) * 2 + x) * 3, (row + (width + gap) * 2 + x) * 3 + 3);
    }
  }
  writeFileSync(file, write(both));
  const shared = { width: Math.min(one.width, two.width), height: Math.min(one.height, two.height) };
  return { share: far / (shared.width * shared.height), height: shared.height };
}

/** Reads a PNG with 8 bits per channel. */
function read(file) {
  const data = readFileSync(file);
  const parts = [];
  let [width, height, channels] = [0, 0, 0];
  for (let at = 8; at < data.length; ) {
    const length = data.readUInt32BE(at);
    const kind = data.toString("latin1", at + 4, at + 8);
    const body = data.subarray(at + 8, at + 8 + length);
    if (kind === "IHDR") [width, height, channels] = [body.readUInt32BE(0), body.readUInt32BE(4), body[9] === 6 ? 4 : 3];
    if (kind === "IDAT") parts.push(body);
    at += length + 12;
  }
  const raw = inflateSync(Buffer.concat(parts));
  const stride = width * channels;
  const rows = Buffer.alloc(stride * height);
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)];
    for (let x = 0; x < stride; x++) {
      const at = y * stride + x;
      const left = x >= channels ? rows[at - channels] : 0;
      const up = y > 0 ? rows[at - stride] : 0;
      const corner = x >= channels && y > 0 ? rows[at - stride - channels] : 0;
      rows[at] = raw[y * (stride + 1) + 1 + x] + [0, left, up, (left + up) >> 1, paeth(left, up, corner)][filter];
    }
  }
  const pixels = Buffer.alloc(width * height * 3);
  for (let at = 0; at < width * height; at++) rows.copy(pixels, at * 3, at * channels, at * channels + 3);
  return { width, height, pixels };
}

function paeth(left, up, corner) {
  const guess = left + up - corner;
  const [a, b, c] = [left, up, corner].map((value) => Math.abs(guess - value));
  if (a <= b && a <= c) return left;
  return b <= c ? up : corner;
}

function write({ width, height, pixels }) {
  const rows = Buffer.alloc((width * 3 + 1) * height);
  for (let y = 0; y < height; y++) pixels.copy(rows, y * (width * 3 + 1) + 1, y * width * 3, (y + 1) * width * 3);
  const part = (kind, body) => {
    const named = Buffer.concat([Buffer.from(kind, "latin1"), body]);
    const [length, sum] = [Buffer.alloc(4), Buffer.alloc(4)];
    length.writeUInt32BE(body.length);
    sum.writeUInt32BE(crc32(named));
    return Buffer.concat([length, named, sum]);
  };
  const head = Buffer.alloc(13);
  head.writeUInt32BE(width, 0);
  head.writeUInt32BE(height, 4);
  head.set([8, 2], 8);
  const start = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  return Buffer.concat([start, part("IHDR", head), part("IDAT", deflateSync(rows, { level: 3 })), part("IEND", Buffer.alloc(0))]);
}
