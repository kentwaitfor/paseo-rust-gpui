// Writes down what Paseo makes of its themes, for the tests of paseo-ui. Its app is in no package,
// so this needs a clone of https://github.com/getpaseo/paseo at the tag v0.22.4.
//
//   node themes.mjs <clone> > ../paseo-ui/tests/original-themes.json

import { existsSync } from "node:fs";
import { registerHooks } from "node:module";
import path from "node:path";
import { pathToFileURL } from "node:url";

const clone = path.resolve(process.argv[2]);
const app = path.join(clone, "packages/app/src");
const file = (name) => ({ url: pathToFileURL(name).href, shortCircuit: true });
const code = (source) => ({ url: `data:text/javascript,${encodeURIComponent(source)}`, shortCircuit: true });

// As the desktop app does it, which is a web page.
registerHooks({
  resolve(name, context, next) {
    if (name === "react-native") return code("export const Platform = { select: (all) => all.web ?? all.default };");
    if (name === "@/constants/platform") return code("export const isWeb = true;");
    if (name === "@getpaseo/highlight/themes") return file(path.join(clone, "packages/highlight/src/colors.ts"));
    if (name.startsWith("@/")) return file(path.join(app, `${name.slice(2)}.ts`));
    if (name.startsWith("./") && context.parentURL?.startsWith("file:")) {
      const near = path.join(path.dirname(new URL(context.parentURL).pathname), name);
      if (existsSync(`${near}.ts`)) return file(`${near}.ts`);
    }
    return next(name, context);
  },
});

const { THEME_OPTIONS } = await import(pathToFileURL(path.join(app, "styles/theme.ts")).href);
const themes = {};
let sizes;
for (const { name, theme } of THEME_OPTIONS) {
  if (!theme) continue;
  // The palette is only the source of other colors. Code is colored by a theme of its own.
  const { palette: _, syntax: __, ...colors } = theme.colors;
  themes[name[0].toUpperCase() + name.slice(1)] = { colorScheme: theme.colorScheme, colors, shadow: theme.shadow };
  const { fontSize, borderRadius, iconSize, spacing } = theme;
  sizes = { fontSize, borderRadius, iconSize, spacing };
}
console.log(JSON.stringify({ themes, sizes }, null, 1));
