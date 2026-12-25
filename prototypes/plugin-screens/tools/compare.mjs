// Compares pictures of the port with the original's, and where each text is.
//
//   node tools/compare.mjs <folder of the original> <folder of the port> [<x>,<y>,<width>,<height>]
//
// Only what is in the given part of the window is looked at. ImageMagick has to be there.

import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const [original, port, part = "0,0,1100,800"] = process.argv.slice(2);
const [left, top, width, height] = part.split(",").map(Number);
const isIn = ({ box: [x, y, w, h], text }) => text && w && h && x >= left && y >= top && x < left + width && y < top + height;
const read = (folder, name) =>
  readFileSync(join(folder, `${name}.json`), "utf8").trim().split("\n").map((line) => JSON.parse(line)).filter(isIn);

for (const file of readdirSync(original).filter((file) => file.endsWith(".png"))) {
  const name = file.slice(0, -4);
  if (!existsSync(join(port, file))) {
    console.log(`${name}: the port has no such picture`);
    continue;
  }
  const [wanted, found] = [read(original, name), read(port, name)];
  const far = [];
  const gone = [];
  for (const { text, box } of wanted) {
    const distance = (other) => Math.max(Math.abs(other.box[0] - box[0]), Math.abs(other.box[1] - box[1]));
    const best = found.filter((other) => other.text === text).sort((a, b) => distance(a) - distance(b))[0];
    if (!best) gone.push(text.slice(0, 30));
    else if (distance(best) > 1) far.push(`${text.slice(0, 30)}: ${box.slice(0, 2)} is at ${best.box.slice(0, 2)}`);
  }
  const crop = ["-crop", `${width}x${height}+${left}+${top}`, "+repage"];
  const differ = (fuzz) => {
    const { stderr } = spawnSync("compare", ["-metric", "AE", "-fuzz", fuzz, ...crop, join(original, file), join(port, file), join(port, `${name}.diff-image`)], { encoding: "utf8" });
    return `${((100 * Number.parseFloat(stderr)) / (width * height)).toFixed(2)} %`;
  };
  console.log(`${name}: ${wanted.length} texts, ${far.length} more than a pixel away, ${gone.length} not there; ${differ("2%")} of pixels differ, ${differ("20%")} clearly`);
  for (const line of [...far.slice(0, 12), ...gone.slice(0, 12).map((text) => `not there: ${text}`)]) console.log(`    ${line}`);
}
