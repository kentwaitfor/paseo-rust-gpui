import { inflateSync } from "node:zlib";

/** The Mac's text drawing varies by this much, out of 255, in a few pixels of an unchanged screen. */
const INVISIBLE = 2;

/** Whether two screenshots look the same: equal size, and no color value further apart than INVISIBLE. */
export function looksSame(a: Buffer, b: Buffer): boolean {
  if (a.equals(b)) return true;
  const [first, second] = [decode(a), decode(b)];
  if (first.width !== second.width || first.pixels.length !== second.pixels.length) return false;
  return first.pixels.every((value, at) => Math.abs(value - (second.pixels[at] as number)) <= INVISIBLE);
}

/** Reads the one kind of PNG that Chromium writes: 8 bits a channel, not interlaced. */
function decode(png: Buffer): { width: number; pixels: Uint8Array } {
  const width = png.readUInt32BE(16);
  const height = png.readUInt32BE(20);
  const [depth, color, , , interlace] = png.subarray(24, 29);
  const channels = { 2: 3, 6: 4 }[color ?? 0];
  if (depth !== 8 || !channels || interlace !== 0) throw new Error("Unexpected kind of PNG");
  const parts: Buffer[] = [];
  for (let at = 8; at < png.length; at += png.readUInt32BE(at) + 12) {
    if (png.toString("latin1", at + 4, at + 8) === "IDAT") parts.push(png.subarray(at + 8, at + 8 + png.readUInt32BE(at)));
  }
  const data = inflateSync(Buffer.concat(parts));
  const stride = width * channels;
  const pixels = new Uint8Array(stride * height);
  for (let row = 0; row < height; row++) {
    const filter = data[row * (stride + 1)];
    const from = row * (stride + 1) + 1;
    const to = row * stride;
    for (let x = 0; x < stride; x++) {
      const left = x >= channels ? (pixels[to + x - channels] as number) : 0;
      const up = row > 0 ? (pixels[to + x - stride] as number) : 0;
      const corner = x >= channels && row > 0 ? (pixels[to + x - stride - channels] as number) : 0;
      const guess = [0, left, up, (left + up) >> 1][filter ?? 0] ?? nearest(left, up, corner);
      pixels[to + x] = (data[from + x] as number) + guess;
    }
  }
  return { width, pixels };
}

/** PNG's fourth filter: whichever neighbour is closest to left + up - corner. */
function nearest(left: number, up: number, corner: number): number {
  const [a, b, c] = [Math.abs(up - corner), Math.abs(left - corner), Math.abs(left + up - 2 * corner)];
  if (a <= b && a <= c) return left;
  return b <= c ? up : corner;
}
