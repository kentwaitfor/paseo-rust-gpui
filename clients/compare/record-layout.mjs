// Writes down how the original app divides random windows, for the tests of paseo-ui. Its app is in
// no package, so this needs a clone of https://github.com/getpaseo/paseo at the tag v0.22.4.
//
//   node record-layout.mjs <clone> [--windows 300] [--seed 1] > ../paseo-ui/tests/original-layouts.jsonl

import { existsSync } from "node:fs";
import { createRequire, registerHooks } from "node:module";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { windows: { type: "string", default: "300" }, seed: { type: "string", default: "1" } },
});
const clone = path.resolve(positionals[0]);
const app = path.join(clone, "packages/app/src");
const file = (name) => ({ url: pathToFileURL(name).href, shortCircuit: true });
const code = (source) => ({ url: `data:text/javascript,${encodeURIComponent(source)}`, shortCircuit: true });

const parity = createRequire(new URL("../../parity/package.json", import.meta.url));

// Only the calculations are wanted, and nothing of React. As the desktop app does it, with a mouse.
registerHooks({
  resolve(name, context, next) {
    if (name === "react-native") return code("export const Platform = { select: (all) => all.web ?? all.default };");
    if (name === "zod") return { url: pathToFileURL(parity.resolve(name)).href, shortCircuit: true };
    if (name === "@/constants/platform" || (name === "./platform" && context.parentURL?.endsWith("/constants/layout.ts")))
      return code("export const isWeb = true, isNative = false, getIsElectron = () => false, getIsElectronMac = getIsElectron;");
    if (name === "@/hooks/pointer-capabilities") return code("export const hasTouchPrimaryPointer = () => false;");
    if (name === "@/shell-layout/viewport-context") return code("export const useIsCompactViewport = () => false;");
    if (name === "@getpaseo/highlight/themes") return file(path.join(clone, "packages/highlight/src/colors.ts"));
    if (name.startsWith("@/")) return file(path.join(app, `${name.slice(2)}.ts`));
    if (name.startsWith("./") && context.parentURL?.startsWith("file:")) {
      const near = path.join(path.dirname(new URL(context.parentURL).pathname), name);
      if (existsSync(`${near}.ts`)) return file(`${near}.ts`);
    }
    return next(name, context);
  },
});
const { solveShellLayout } = await import(pathToFileURL(path.join(app, "shell-layout/solver.ts")).href);

const random = randomFrom(Number(values.seed));
const chance = (share) => random() < share;
/** In halves, which every kind of number can hold exactly. */
const between = (least, most) => least + Math.floor(random() * (most - least) * 2) / 2;
const insets = (share) => {
  const [top, right, bottom, left] = [60, 60, 40, 60].map((most) => (chance(share) ? between(0, most) : 0));
  return { top, right, bottom, left };
};

function aWindow() {
  const width = chance(0.15) ? [599, 599.5, 600, 920, 960][Math.floor(random() * 5)] : between(320, chance(0.5) ? 1100 : 2560);
  const height = between(300, 1500);
  const hinge = () => ({ x: between(100, width), y: chance(0.8) ? 0 : height + 1, width: between(0, 40), height: chance(0.8) ? height : 10 });
  const corner = (x) => ({ x, y: chance(0.9) ? 0 : 20, width: between(0, 160), height: between(0, 50) });
  const atEnd = corner(0);
  return {
    width,
    height,
    safeArea: insets(chance(0.5) ? 0.6 : 0),
    topBand: chance(0.1) ? { top: 0, trailingObstruction: chance(0.6) ? { width: between(0, 120), height: 40 } : null } : null,
    divisions: chance(0.15) ? [hinge(), ...(chance(0.2) ? [hinge()] : [])] : [],
    verticalBarEdge: "none",
    verticalBar: null,
    ...(chance(0.1) && { verticalBarEdge: chance(0.8) ? "trailing" : "leading", verticalBar: { x: 0, y: 0, width: 50, height } }),
    occlusions: [...(chance(0.3) ? [corner(0)] : []), ...(chance(0.3) ? [{ ...atEnd, x: width - atEnd.width }] : [])],
    fontScale: chance(0.7) ? 1 : between(0, 6) / 2 + 0.5,
  };
}

const anIntent = () => ({
  chromeEnabled: chance(0.9),
  focusMode: chance(0.15),
  leadingWantedDocked: chance(0.7),
  leadingPreferredWidth: between(100, 700),
  trailingWantedOpen: chance(0.5),
  trailingPreferredWidth: between(100, 1200),
  trailingMinWidth: chance(0.5) ? 0 : between(100, 500),
  centerMinWidth: chance(0.7) ? 0 : 720,
  activeOverlay: ["none", "leading", "trailing"][Math.floor(random() * 3)],
  floatingHeaderEligible: chance(0.5),
  hasTopLeftWindowControls: chance(0.4),
  leadingMounted: chance(0.9),
  touchPrimaryPointer: chance(0.4),
  consumesWideTopInset: chance(0.5),
});

for (let count = Number(values.windows); count > 0; count--) {
  const [viewport, intent] = [aWindow(), anIntent()];
  const { viewport: _, ...layout } = solveShellLayout(viewport, intent);
  console.log(JSON.stringify({ viewport, intent, layout }));
}
