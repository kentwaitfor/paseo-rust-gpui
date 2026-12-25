// The way Paseo prepares markdown before its reader sees it, from a checkout of Paseo 0.22.4 whose packages are
// installed with `npm ci`. `packages` names another folder with them, for a checkout without.

import { existsSync, readFileSync } from "node:fs";
import { registerHooks, stripTypeScriptTypes } from "node:module";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

import { originalReader, short } from "./original.mjs";
import { originalPage } from "./page-original.mjs";

/** Finds the files that Paseo's bundler finds, without the part of its app that draws, and `package:` names. */
function findSources(checkout, packages) {
  const inPaseo = path.join(checkout, "packages");
  const app = path.join(inPaseo, "app/src");
  const file = (name) => {
    const found = [".ts", "/index.ts"].map((end) => name + end).find(existsSync);
    return found && pathToFileURL(found).href;
  };
  const find = (name, parent) => {
    if (name === "@/assistant-file-links") return file(path.join(app, "assistant-file-links/parse"));
    // Only for a name that no step needs, and it needs most of the app.
    if (name === "@/types/stream") return "data:text/javascript,export const generateMessageId = null;";
    if (name.startsWith("@/")) return file(path.join(app, name.slice(2)));
    if (name.startsWith("@getpaseo/protocol/")) return file(path.join(inPaseo, "protocol/src", name.slice(19)));
    if (name.startsWith(".")) return file(fileURLToPath(new URL(name.replace(/\.js$/, ""), parent)));
  };
  const outside = pathToFileURL(path.join(packages, "any.js")).href;
  registerHooks({
    resolve(name, context, next) {
      if (name.startsWith("package:")) return next(name.slice(8), { ...context, parentURL: outside });
      const parent = context.parentURL;
      if (!parent?.startsWith("file:") || !fileURLToPath(parent).startsWith(inPaseo + path.sep)) return next(name, context);
      const url = find(name, parent);
      if (url) return { url, format: "module-typescript", shortCircuit: true };
      return next(name, { ...context, parentURL: outside });
    },
    load(url, context, next) {
      if (!url.startsWith("file:") || !url.endsWith(".ts")) return next(url, context);
      // Node leaves out types, but does not know enums.
      const source = stripTypeScriptTypes(readFileSync(fileURLToPath(url), "utf8"), { mode: "transform" });
      return { format: "module", source, shortCircuit: true };
    },
  });
  return (name) => import(file(path.join(inPaseo, name)));
}

const none = (value) => value ?? null;

/** The parts of a node of mdast that matter, in the form of `tests/common/preparation.rs`. */
const DETAILS = {
  list: (node) => [node.ordered, none(node.start)],
  heading: (node) => node.depth,
  code: (node) => node.value,
  inlineCode: (node) => node.value,
  html: (node) => node.value,
  text: (node) => node.value,
  definition: (node) => [node.identifier, node.url, none(node.title)],
  link: (node) => [node.url, none(node.title)],
  image: (node) => [node.alt, node.url, none(node.title)],
  linkReference: (node) => node.identifier,
  imageReference: (node) => [node.alt, node.identifier],
};

function outline(node) {
  const value = [node.type, node.position.start.offset, node.position.end.offset];
  if (DETAILS[node.type]) value.push(DETAILS[node.type](node));
  if (node.children?.length) value.push(node.children.map(outline));
  return value;
}

/** A line of a change, and which parts of it are marked. */
function changedLine({ type, content, segments }) {
  let at = 1;
  const parts = (segments ?? []).map(({ text, changed }) => [changed, at, (at += text.length)]);
  return [type, content, parts.filter(([changed]) => changed).map(([, ...range]) => range)];
}

/** What Paseo's `forgeReferencePattern` is for a host with these signs, such as `#12` or `team/project!3`. */
function forgeReferences(sigils) {
  if (!sigils) return undefined;
  const project = String.raw`[A-Za-z0-9_.-]+(?:/[A-Za-z0-9_.-]+)+`;
  return String.raw`(?<![A-Za-z0-9_./@#!&-])(?:${project})?[${sigils}][1-9][0-9]{0,8}(?![A-Za-z0-9_])`;
}

/** Does a step as `run` in `tests/common/preparation.rs`. */
export async function originalPreparation(checkout, packages = checkout) {
  const load = findSources(path.resolve(checkout), path.resolve(packages));
  const markdown = "app/src/components/markdown";
  const [math, html, source, streaming, reveal, links, preview, assistant, { recognizeTextLinks }, changes] = await Promise.all([
    load(`${markdown}/math`),
    load(`${markdown}/html`),
    load(`${markdown}/source`),
    load(`${markdown}/streaming`),
    load("app/src/agent-stream/text-reveal"),
    load("app/src/assistant-file-links/parse"),
    load(`${markdown}/image-source`),
    load("app/src/utils/assistant-image-source"),
    load("react-native-enriched-markdown/src/web/recognizeTextLinks"),
    load("app/src/utils/tool-call-parsers"),
  ]);
  const [{ fromMarkdown }, { gfmTable }, { gfmTableFromMarkdown }] = await Promise.all([
    import("package:mdast-util-from-markdown"),
    import("package:micromark-extension-gfm-table"),
    import("package:mdast-util-gfm-table"),
  ]);
  const read = await originalReader(checkout, (tree) => tree);
  const page = await originalPage(load);

  const places = (ranges) => ranges.map(({ start, end }) => [start, end === Infinity ? null : end]);
  const target = ({ raw, path, lineStart, lineEnd }) => [raw, path, none(lineStart), none(lineEnd)];
  const prepare = (text, { workspace, commands = [], sigils, https, hidesSvg }) =>
    source.prepareMarkdownSource(text, workspace ?? undefined, {
      supportsSvg: !hidesSvg,
      commandNames: new Set(commands),
      forgeReferencePattern: forgeReferences(sigils),
      destinations: https ? "https" : "host",
    });
  const render = ({ images, render }) => {
    const withRest = (rest) => images.map((image) => image.source).filter((name) => Buffer.byteLength(name) % 4 === rest);
    return render(new Map(withRest(1).map((name) => [name, "blob:x y"])), new Set(withRest(3)), new Set(withRest(2)))
      .replaceAll(source.PENDING_MARKDOWN_IMAGE, "PENDING");
  };

  const steps = {
    outline(text, options) {
      const extensions = [
        ...(options.tables ? [gfmTable()] : []),
        ...(options.html ? [] : [{ disable: { null: ["htmlFlow", "htmlText"] } }]),
      ];
      return outline(fromMarkdown(text, { extensions, mdastExtensions: options.tables ? [gfmTableFromMarkdown()] : [] }));
    },
    math(text) {
      const adapted = math.adaptMarkdownMath(text);
      return [adapted.source, places(adapted.mathRanges)];
    },
    blocks: (text) => places(math.findBlockMathSpans(text)),
    html: (text) => html.normalizeMarkdownHtml(text),
    find: (text, options) =>
      [...text.matchAll(prepare("", options).linkRecognition.text)].map((match) => [match.index, match.index + match[0].length]),
    classify(text, options) {
      const link = links.classifyAssistantFileLink(text, {
        workspaceRoot: options.workspace ?? undefined,
        relativePathBase: options.folder ?? undefined,
        explicitLink: options.written,
        decodeHref: options.address,
      });
      const kind = link && { external: "external", directFile: "file" }[link.kind] || "maybe";
      return [
        !link ? null : kind === "external" ? kind : [kind, target(link.target)],
        links.isFileLookingAssistantToken(text),
      ];
    },
    picture(text, { workspace, folder }) {
      const workspaceRoot = workspace ?? undefined;
      const source = preview.resolveMarkdownPreviewImageSource({ source: text, markdownPath: folder ?? "", workspaceRoot });
      const found = source && assistant.resolveAssistantImageSource({ source, workspaceRoot });
      return !found ? null : found.kind === "direct" ? found.uri : [found.cwd, found.path];
    },
    source(text, options) {
      const prepared = prepare(text, options);
      return [render(prepared), prepared.images.map((image) => [image.source, image.alt, image.title || null])];
    },
    show(text, options) {
      const prepared = prepare(text, options);
      const { text: inText, inlineCode } = prepared.linkRecognition;
      return short(recognizeTextLinks(read(render(prepared), "soft"), inText, inlineCode));
    },
    // As `useRevealedText` does it, with frames at given times.
    reveal(text, { lumps }) {
      const characters = [...text];
      const shown = [];
      let state = reveal.beginTextReveal("");
      let lastFrame = null;
      let [count, now] = [0, 0];
      const show = () => shown.push(reveal.visibleRevealedText(state, { streaming: true }));
      for (const [lump, frames] of lumps) {
        count += lump;
        const next = characters.slice(0, count).join("");
        const isNew = next !== state.target;
        state = reveal.retargetTextReveal(state, next);
        if (isNew && reveal.isTextRevealSettled(state)) lastFrame = null;
        show();
        for (const wait of frames) {
          now += wait;
          const frame = !reveal.isTextRevealSettled(state) && reveal.nextTextRevealFrame(lastFrame, now);
          if (frame) {
            lastFrame = frame.frameAtMs;
            state = reveal.advanceTextReveal(state, frame.elapsedMs);
          }
          show();
        }
      }
      return [...shown, text];
    },
    page: (_, options) => page(options),
    unified: (text) => changes.parseUnifiedDiff(text).map(changedLine),
    compared: (text) => changes.buildLineDiff(...text.split("\0")).map(changedLine),
    stream(text) {
      const split = streaming.createStreamingMarkdownSplitter();
      const [whole, tail] = [streaming.createStreamingMarkdownStabilizer(), streaming.createStreamingMarkdownStabilizer()];
      const characters = [...text];
      const step = Buffer.byteLength(text) > 2000 ? 97 : 1;
      const texts = [];
      let grown = "";
      characters.forEach((character, index) => {
        grown += character;
        if (index % step === 0) texts.push(grown);
      });
      return [...texts, text, text.slice(characters[0]?.length ?? 0)].map((text) => {
        const parts = split(text);
        return [whole.stabilize(text), parts.head, tail.stabilize(parts.tail)];
      });
    },
  };
  return ([step, options, text]) => steps[step](text, options);
}
