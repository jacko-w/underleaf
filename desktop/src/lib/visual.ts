import { StateField, type EditorState, type Range } from "@codemirror/state";
import { Decoration, EditorView, WidgetType, type DecorationSet } from "@codemirror/view";
import { imagePreview, imageUrl } from "./imagePreview";
import { findNode, fileKind } from "./state";
import katex from "katex";

function editSource(view: EditorView, node: HTMLElement) {
  node.addEventListener("click", () => {
    view.dispatch({ selection: { anchor: view.posAtDOM(node) } });
    view.focus();
  });
}

class Figure extends WidgetType {
  constructor(readonly path: string) { super(); }
  eq(other: Figure) { return this.path === other.path; }

  toDOM(view: EditorView) {
    const image = document.createElement("img");
    image.alt = this.path;
    image.className = "figure-preview";
    image.title = "Preview figure";
    image.tabIndex = 0;
    image.setAttribute("role", "button");
    const inspect = () => {
      imagePreview.value = {
        path: this.path,
        edit: () => {
          if (!image.isConnected) return;
          view.dispatch({ selection: { anchor: view.posAtDOM(image) } });
          view.focus();
        },
      };
    };
    image.addEventListener("click", inspect);
    image.addEventListener("keydown", event => {
      if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        event.stopPropagation();
        inspect();
      }
    });
    imageUrl(this.path).then(url => {
      if (!image.isConnected) return URL.revokeObjectURL(url);
      image.onload = image.onerror = () => {
        URL.revokeObjectURL(url);
        view.requestMeasure();
      };
      image.src = url;
    }).catch(() => { image.alt = "Unavailable: " + this.path; });
    return image;
  }
}

class Equation extends WidgetType {
  constructor(readonly tex: string, readonly display: boolean) { super(); }
  eq(other: Equation) { return this.tex === other.tex && this.display === other.display; }

  toDOM(view: EditorView) {
    const node = document.createElement("span");
    node.className = this.display ? "formula display" : "formula";
    node.title = "Edit equation";
    try {
      katex.render(this.tex, node, { output: "mathml", displayMode: this.display, maxSize: 20, trust: false });
    } catch {
      node.textContent = this.tex;
    }
    editSource(view, node);
    return node;
  }
}

// Only replace complete, simple constructs. The original text stays in CodeMirror,
// including the delimiters that become editable when the cursor enters them.
const SKIP_RE = /(?<!\\)%[^\n]*|\\begin\{(verbatim|lstlisting|minted)\}.*?\\end\{\1\}/gs;
const COMMANDS_RE = /\\(title|chapter|section|subsection|subsubsection|textbf|textit|emph|cite|ref|label)\*?\{([^{}\n]+)\}/g;
const MATH_RE = /\\begin\{(equation\*?)\}(.*?)\\end\{\1\}|\\\[(.*?)\\\]|\\\((.*?)\\\)|(?<![\\$])\$([^$\n]+)\$(?!\$)/gs;
const INCLUDEGRAPHICS_RE = /\\includegraphics(?:\[[^\]\n]*\])?\{([^{}\n]+)\}/g;
const LABEL_STRIP_RE = /\\label\{[^{}]*\}/g;

type VisualToken =
  | { kind: "math"; from: number; to: number; deco: Range<Decoration> }
  | { kind: "figure"; from: number; to: number; path: string; deco: Range<Decoration> }
  | { kind: "command"; from: number; start: number; to: number; decos: [Range<Decoration>, Range<Decoration>, Range<Decoration>] };

const parsedCache = new WeakMap<object, VisualToken[]>();
const hiddenCache = new WeakMap<object, string>();

function parseVisual(doc: EditorState["doc"]): VisualToken[] {
  const cached = parsedCache.get(doc);
  if (cached) return cached;

  const tokens: VisualToken[] = [];
  const source = doc.toString();
  // Skip comments and literal examples; preserve source offsets.
  const text = source.replace(SKIP_RE, match => match.replace(/[^\n]/g, " "));

  for (const m of text.matchAll(MATH_RE)) {
    const from = m.index;
    const to = from + m[0].length;
    if (m[0].includes("\n\n")) continue;
    const tex = (m[2] ?? m[3] ?? m[4] ?? m[5]).replace(LABEL_STRIP_RE, "").trim();
    tokens.push({
      kind: "math",
      from,
      to,
      deco: Decoration.replace({ widget: new Equation(tex, !!(m[1] || m[3])) }).range(from, to),
    });
  }
  for (const m of text.matchAll(INCLUDEGRAPHICS_RE)) {
    const path = m[1];
    const from = m.index;
    const to = from + m[0].length;
    if (fileKind(path) !== "image") continue;
    tokens.push({
      kind: "figure",
      from,
      to,
      path,
      deco: Decoration.replace({ widget: new Figure(path) }).range(from, to),
    });
  }
  for (const m of text.matchAll(COMMANDS_RE)) {
    const from = m.index;
    const to = from + m[0].length;
    const start = to - 1 - m[2].length;
    tokens.push({
      kind: "command",
      from,
      start,
      to,
      decos: [
        Decoration.replace({}).range(from, start),
        Decoration.mark({ class: "visual-" + m[1] }).range(start, to - 1),
        Decoration.replace({}).range(to - 1, to),
      ],
    });
  }

  parsedCache.set(doc, tokens);
  return tokens;
}

function hiddenSignature(tokens: VisualToken[], state: EditorState): string {
  const ranges = state.selection.ranges;
  const selected = (from: number, to: number) =>
    ranges.some(r => r.from <= to && r.to >= from);
  let sig = "";
  for (let i = 0; i < tokens.length; i++) {
    const t = tokens[i];
    const hidden = t.kind === "command"
      ? selected(t.from, t.start - 1) || selected(t.to, t.to)
      : selected(t.from, t.to) || (t.kind === "figure" && !findNode(t.path));
    if (hidden) sig += i + ",";
  }
  return sig;
}

function format(state: EditorState, previous?: DecorationSet) {
  const tokens = parseVisual(state.doc);
  const sig = hiddenSignature(tokens, state);
  if (previous && hiddenCache.get(previous) === sig) return previous;

  const ranges: Range<Decoration>[] = [];
  const selRanges = state.selection.ranges;
  const selected = (from: number, to: number) =>
    selRanges.some(r => r.from <= to && r.to >= from);

  for (const t of tokens) {
    if (t.kind === "command") {
      if (selected(t.from, t.start - 1) || selected(t.to, t.to)) continue;
      ranges.push(t.decos[0], t.decos[1], t.decos[2]);
    } else if (t.kind === "figure") {
      if (selected(t.from, t.to) || !findNode(t.path)) continue;
      ranges.push(t.deco);
    } else {
      if (selected(t.from, t.to)) continue;
      ranges.push(t.deco);
    }
  }
  const set = Decoration.set(ranges, true);
  hiddenCache.set(set, sig);
  return set;
}

export const visual = StateField.define<DecorationSet>({
  create: state => format(state),
  update(value, tr) {
    if (tr.docChanged) return format(tr.state);
    if (tr.selection) return format(tr.state, value);
    return value;
  },
  provide: field => EditorView.decorations.from(field),
});
