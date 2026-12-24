import assert from "node:assert/strict";
import { test } from "node:test";
import { deflateSync } from "node:zlib";
import { looksSame } from "./image.ts";

/** A PNG of RGB rows, each with the filter byte it starts with. Checksums are left empty. */
function png(width: number, rows: number[][]): Buffer {
  const chunk = (type: string, body: Buffer): Buffer => {
    const size = Buffer.alloc(4);
    size.writeUInt32BE(body.length);
    return Buffer.concat([size, Buffer.from(type), body, Buffer.alloc(4)]);
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(rows.length, 4);
  header.set([8, 2, 0, 0, 0], 8);
  const data = deflateSync(Buffer.from(rows.flat()));
  return Buffer.concat([Buffer.alloc(8), chunk("IHDR", header), chunk("IDAT", data), chunk("IEND", Buffer.alloc(0))]);
}

// The same two rows, [10 20 30 | 40 50 60] and [13 24 35 | 46 57 68], stored with every filter.
const PLAIN = png(2, [[0, 10, 20, 30, 40, 50, 60], [0, 13, 24, 35, 46, 57, 68]]);
const FILTERED: Record<string, number[][]> = {
  sub: [[1, 10, 20, 30, 30, 30, 30], [1, 13, 24, 35, 33, 33, 33]],
  up: [[2, 10, 20, 30, 40, 50, 60], [2, 3, 4, 5, 6, 7, 8]],
  average: [[3, 10, 20, 30, 35, 40, 45], [3, 8, 14, 20, 20, 20, 21]],
  nearest: [[4, 10, 20, 30, 30, 30, 30], [4, 3, 4, 5, 6, 7, 8]],
};

for (const [name, rows] of Object.entries(FILTERED)) {
  test(`reads the ${name} filter`, () => {
    const image = png(2, rows);
    assert.ok(looksSame(PLAIN, image));
    // Three steps up in the last value must show, so the image was really read.
    const changed = structuredClone(rows);
    (changed[1] as number[])[6] = ((changed[1] as number[])[6] as number) + 3;
    assert.ok(!looksSame(PLAIN, png(2, changed)));
  });
}

test("overlooks two steps of one color, but not three", () => {
  const with60 = (value: number) => png(2, [[0, 10, 20, 30, 40, 50, value], [0, 13, 24, 35, 46, 57, 68]]);
  assert.ok(looksSame(PLAIN, with60(62)));
  assert.ok(!looksSame(PLAIN, with60(63)));
  assert.ok(!looksSame(PLAIN, with60(57)));
});

test("a different size is a difference", () => {
  assert.ok(!looksSame(PLAIN, png(2, [[0, 10, 20, 30, 40, 50, 60]])));
});
