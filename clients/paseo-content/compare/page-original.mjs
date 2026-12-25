// What Paseo's page of changes is like while somebody uses it, in the form of `tests/common/page.rs`.

/** Widths of a made-up font that joins some letters. */
function measure(text) {
  let width = 0;
  let before = "";
  for (const letter of text) {
    const code = letter.codePointAt(0);
    const isArabic = code >= 0x600 && code < 0x700;
    if (code < 0x300) width += 7.25;
    else if (isArabic) width += before >= "\u0600" && before < "\u0700" ? 4 : 6;
    else if (code < 0x370 || code === 0x200d) width += 0;
    else width += 13.5;
    if ("=->:+".includes(before) && before && "=>:+-".includes(letter)) width -= 0.5;
    before = letter;
  }
  return width;
}

export async function originalPage(load) {
  const folder = "app/src/git/diff-document";
  const [model, headers, hits, gestures, words, shaping] = await Promise.all(
    ["model", "header-layout", "hit-testing", "pointer-gesture", "word-boundaries", "text-measurement"].map((name) => load(`${folder}/${name}`)),
  );
  const single = shaping.createAdditiveAdvances(measure);
  // As `createWebTextMeasurer` makes it.
  const measureText = {
    measure,
    measureAdvances: shaping.createMeasuredAdvances(measure),
    measureWidth: shaping.createChunkedWidthMeasurer((letters) => {
      const text = letters.join("");
      return shaping.requiresShaping(text) ? measure(text) : (single(letters).at(-1) ?? 0);
    }),
  };

  return ({ files, split, wraps, width, size, view, actions }) => {
    const all = files.map(([path, hunks]) => ({
      path, isNew: false, isDeleted: false, additions: 0, deletions: 0,
      hunks: Array.isArray(hunks)
        ? hunks.map(([oldStart, oldCount, newStart, newCount, lines]) => ({
            oldStart, oldCount, newStart, newCount, lines: lines.map(([type, content]) => ({ type, content })),
          }))
        : [],
      status: Array.isArray(hunks) ? "ok" : hunks,
    }));
    const state = { files: all, collapsed: new Set(), layout: split ? "split" : "unified", wraps, width, size };
    let [current, models, key, scroll, selection] = [null, undefined, "", 0, null];
    const settle = () => {
      const now = JSON.stringify([state.layout, state.wraps, state.width, state.size]);
      if (now !== key) models = undefined;
      key = now;
      let window = null;
      // As the view does it, until nothing moves any more.
      while (window !== headers.diffInteractionWindowTop(scroll, view)) {
        window = headers.diffInteractionWindowTop(scroll, view);
        const next = model.buildDiffDocumentModel({
          files: state.files,
          collapsedFilePaths: state.collapsed,
          layout: state.layout,
          wrapLines: state.wraps,
          viewportWidth: state.width,
          typography: { family: "", size: state.size, lineHeight: Math.round(state.size * 1.5) },
          measureText,
          palette: { syntax: {} },
          labels: { binary: "", tooLarge: "" },
          materializationWindow: headers.diffMaterializationWindow(window, view),
          materializationAnchor: current && model.captureScrollAnchor(current, scroll),
          reuseFrom: models,
        });
        if (current) scroll = model.resolveRelayoutScrollTop(current, next, scroll);
        current = next;
        models = model.retainReusableModels(models, next);
      }
    };
    const hit = ([x, y]) => hits.hitTestDiffDocument({ model: current, x, documentY: y, horizontalOffset: 7, scrollTop: scroll });
    const place = ({ fileIndex, rowIndex, cellIndex, sourceOffset }) =>
      [fileIndex, rowIndex - current.files[fileIndex].rowStart, cellIndex, sourceOffset];
    const select = (kind, from, to) => {
      const [start, end] = [hit(from), hit(to)];
      if (start?.kind !== "cell" || end?.kind !== "cell") return [start, end].map((hit) => hit && (hit.path ?? place(hit.position)));
      const cell = ({ position }) => current.rows[position.rowIndex].cells[position.cellIndex];
      const word = (hit) => ({
        position: { ...hit.position, sourceOffset: hit.graphemeOffset },
        word: words.wordRangeAtOffset(cell(hit).content, hit.graphemeOffset),
      });
      const line = (hit) => ({ position: hit.position, end: cell(hit).content.length });
      if (kind === "letter") selection = { anchor: start.position, focus: end.position };
      else if (kind === "word") selection = gestures.wordSelectionForDrag({ anchor: word(start), focus: word(end) });
      else selection = gestures.lineSelectionForDrag({ anchor: line(start), focus: line(end) });
      return "selected";
    };
    const selected = () => {
      if (!selection) return null;
      const marks = hits.selectionRectangles({ model: current, selection });
      return [
        place(selection.anchor), place(selection.focus), hits.selectedSourceText(current, selection),
        marks.map(({ fileIndex, x, y, width, clipX, clipWidth }) => [fileIndex, x, y, width, clipX, clipWidth]),
      ];
    };
    const cell = (cell) => cell && [
      cell.type, cell.lineNumber, cell.content,
      cell.fragments.map(({ start, end, text, width, graphemes }) => [start, end, text, width, graphemes.map((letter) => [letter.start, letter.width])]),
    ];
    const shown = () => {
      const { sticky } = headers.resolveVisibleFileSections({ files: current.files, scrollTop: scroll, viewportHeight: view, overscan: 0 });
      const visible = model.visibleRowRange(current.rows, scroll, view);
      const files = current.files.map((file) => [
        file.path, file.top, file.bottom, file.gutterWidth, file.contentWidth - current.viewportWidth,
        current.rows.slice(file.rowStart, file.rowEnd).map((row) => [row.top, row.height, row.kind === "line" ? row.cells.map(cell) : null]),
      ]);
      const header = sticky && [sticky.file.fileIndex, sticky.y];
      return [scroll, current.height, header, visible.start < visible.end ? [visible.start, visible.end] : null, files, selected()];
    };
    const results = [];
    settle();
    results.push(shown());
    for (const [kind, ...more] of actions) {
      const file = state.files[more[0] % state.files.length];
      let result = null;
      if (kind === "select") {
        const [unit, from, to, near] = more;
        const at = ([x, y]) => [x % state.width, scroll + (y % view)];
        result = select(unit, at(from), near < 40 ? [at(from)[0] + near, at(from)[1] + near] : at(to));
      } else if (kind === "all") {
        const near = more[0] && hit([more[0][0] % state.width, scroll + (more[0][1] % view)]);
        selection = hits.selectAllSource(current, near?.position);
      } else if (kind === "scroll") {
        scroll = Math.round(more[0] * Math.max(0, current.height - view));
      } else {
        // What was selected is not any more, unless only lines wrap in other places.
        if (kind === "toggle" && file) state.collapsed = new Set(state.collapsed.has(file.path) ? [...state.collapsed].filter((path) => path !== file.path) : [...state.collapsed, file.path]);
        else if (kind === "leave out" && file) state.files = state.files.length < all.length ? all : state.files.filter((other) => other !== file);
        else if (kind === "arrange") state.layout = state.layout === "split" ? "unified" : "split";
        else if (kind === "size") state.size = more[0];
        if (kind === "wrap") state.wraps = !state.wraps;
        else if (kind === "width") state.width = more[0];
        else selection = null;
      }
      settle();
      results.push([result, shown()]);
    }
    return results;
  };
}
