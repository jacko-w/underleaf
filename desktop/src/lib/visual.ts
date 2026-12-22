import { StateField, type EditorState, type Range } from "@codemirror/state";
import { Decoration, EditorView, WidgetType } from "@codemirror/view";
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
const commands = /\\(title|chapter|section|subsection|subsubsection|textbf|textit|emph|cite|ref|label)\*?\{([^{}\n]+)\}/g;
const math = /\\begin\{(equation\*?)\}(.*?)\\end\{\1\}|\\\[(.*?)\\\]|\\\((.*?)\\\)|(?<![\\$])\$([^$\n]+)\$(?!\$)/gs;

function format(state: EditorState) {
  const ranges: Range<Decoration>[] = [];
  const source = state.doc.toString();
  const selected = (from: number, to: number) =>
    state.selection.ranges.some(r => r.from <= to && r.to >= from);

  // Skip comments and literal examples; preserve source offsets.
  const text = source.replace(/(?<!\\)%[^\n]*|\\begin\{(verbatim|lstlisting|minted)\}.*?\\end\{\1\}/gs,
    match => match.replace(/[^\n]/g, " "));
  for (const m of text.matchAll(math)) {
    const from = m.index;
    const to = from + m[0].length;
    if (selected(from, to) || m[0].includes("\n\n")) continue;
    const tex = (m[2] ?? m[3] ?? m[4] ?? m[5]).replace(/\\label\{[^{}]*\}/g, "").trim();
    ranges.push(Decoration.replace({ widget: new Equation(tex, !!(m[1] || m[3])) }).range(from, to));
  }
  for (const m of text.matchAll(/\\includegraphics(?:\[[^\]\n]*\])?\{([^{}\n]+)\}/g)) {
    const path = m[1];
    const to = m.index + m[0].length;
    if (selected(m.index, to) || fileKind(path) !== "image" || !findNode(path)) continue;
    ranges.push(Decoration.replace({ widget: new Figure(path) }).range(m.index, to));
  }
  for (const m of text.matchAll(commands)) {
    const from = m.index;
    const to = from + m[0].length;
    const start = to - 1 - m[2].length;
    if (selected(from, start - 1) || selected(to, to)) continue;
    ranges.push(
      Decoration.replace({}).range(from, start),
      Decoration.mark({ class: "visual-" + m[1] }).range(start, to - 1),
      Decoration.replace({}).range(to - 1, to),
    );
  }
  return Decoration.set(ranges, true);
}

export const visual = StateField.define({
  create: format,
  update(value, tr) {
    return tr.docChanged || tr.selection ? format(tr.state) : value;
  },
  provide: field => EditorView.decorations.from(field),
});
