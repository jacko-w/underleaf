import { readGroup, stripComment, type BibEntry } from "./latex";

const groups = {
  Greek: "αalpha βbeta γgamma δdelta ϵepsilon εvarepsilon ζzeta ηeta θtheta ϑvartheta ιiota κkappa λlambda μmu νnu ξxi πpi ρrho σsigma τtau υupsilon ϕphi φvarphi χchi ψpsi ωomega ΓGamma ΔDelta ΘTheta ΛLambda ΞXi ΠPi ΣSigma ΥUpsilon ΦPhi ΨPsi ΩOmega",
  Operators: "±pm ∓mp ×times ÷div ⋅cdot ∗ast ∘circ ∑sum ∏prod ∫int ∮oint ∂partial ∇nabla ∞infty",
  Relations: "≈approx ≠neq ≤leq ≥geq ≡equiv ∼sim ≃simeq ∝propto ≪ll ≫gg ⊥perp ∥parallel",
  Arrows: "→rightarrow ←leftarrow ↔leftrightarrow ⇒Rightarrow ⇐Leftarrow ⇔Leftrightarrow ↑uparrow ↓downarrow ↦mapsto",
  Sets: "∈in ∉notin ∅emptyset ∩cap ∪cup ⊂subset ⊆subseteq ⊃supset ⊇supseteq ∀forall ∃exists ∧wedge ∨vee ¬neg",
};

const aliases: Record<string, string> = {
  approx: "approximately equal", pm: "plus minus", times: "multiply",
  neq: "not equal", leq: "less than or equal", geq: "greater than or equal",
  infty: "infinity", int: "integral", nabla: "gradient", cdot: "dot product",
  propto: "proportional", Rightarrow: "implies", in: "element of",
};

export const symbols = Object.entries(groups).flatMap(([group, items]) =>
  items.split(" ").map(item => {
    const glyph = item[0];
    const name = item.slice(1);
    const command = "\\" + name;
    const search = [glyph, command, group, aliases[name]].join(" ").toLowerCase();
    return { glyph, command, group, search };
  }),
);

export const symbolGroups = Object.keys(groups);

/** "Lee", "Lee and Ng" or "Lee et al.", from a BibTeX author field. */
export function shortAuthors(author: string) {
  const names = author.split(/\s+and\s+/).map(name =>
    name.includes(",") ? name.split(",")[0].trim() : name.trim().split(/\s+/).at(-1)!).filter(Boolean);
  return names.length > 2 || names.at(-1) === "others" ? names[0] + " et al." : names.join(" and ");
}

/**
 * Arrow keys move between the `[data-pick]` controls inside the listening element, going by where
 * they are drawn. Up from the first row goes to `above`.
 */
export function arrowThrough(event: KeyboardEvent, above?: HTMLElement) {
  if (!event.key.startsWith("Arrow") || event.metaKey || event.altKey || event.ctrlKey) return;
  const items = [...(event.currentTarget as HTMLElement).querySelectorAll<HTMLElement>("[data-pick]")];
  const at = items.indexOf(event.target as HTMLElement);
  if (at < 0) return;
  event.preventDefault();
  if (event.key === "ArrowLeft" || event.key === "ArrowRight") return items[at + (event.key === "ArrowLeft" ? -1 : 1)]?.focus();
  const down = event.key === "ArrowDown";
  const here = items[at].getBoundingClientRect();
  const next = items.map(item => ({ item, box: item.getBoundingClientRect() }))
    .filter(({ box }) => down ? box.top >= here.bottom - 1 : box.bottom <= here.top + 1)
    .sort((a, b) => (down ? a.box.top - b.box.top : b.box.top - a.box.top) ||
      Math.abs(a.box.left - here.left) - Math.abs(b.box.left - here.left))[0];
  if (next) next.item.focus();
  else if (!down) above?.focus();
}

export function matchesCitation(entry: BibEntry, query: string) {
  const text = [entry.key, entry.info, entry.author, entry.year].join(" ").toLowerCase();
  return query.toLowerCase().trim().split(/\s+/).every(word => text.includes(word));
}

// Scan up to the caret so unfinished equations work too. Skip escapes and comments.
export function inMath(before: string) {
  const tokens = /\\(begin|end)\{(?:math|displaymath|equation|align|alignat|gather|multline|eqnarray|flalign)\*?\}|\\verb\*?([^\w\s]).*?\2|\\.|%[^\n]*|\$\$?/g;
  /** "$" or "$$" for what opened it, "\\" for anything else. */
  let math = "";
  for (const [token, env] of before.matchAll(tokens)) {
    if (token.startsWith("$")) {
      // After `$a`, the pair in `$$b` closes that and opens the next.
      if (math !== "$" || token === "$") math = math ? "" : token;
    }
    else if (env === "begin" || token === "\\(" || token === "\\[") math = "\\";
    else if (env === "end" || token === "\\)" || token === "\\]") math = "";
  }
  return !!math;
}

export type MathStyle = "inline" | "display" | "numbered" | "bare";

export function mathSource(tex: string, style: MathStyle, after: string) {
  switch (style) {
    case "inline": return "$" + tex + "$";
    case "display": return "\\[\n" + tex + "\n\\]";
    case "numbered": return "\\begin{equation}\n" + tex + "\n\\end{equation}";
    case "bare": return /\\[a-z]+$/i.test(tex) && /^[a-z]/i.test(after) ? tex + " " : tex;
  }
}

export interface FigureOptions {
  path: string;
  /** Percentage of \linewidth. */
  width: number;
  placement: string;
  caption: string;
  label: string;
}

export function figureSource({ path, width, placement, caption, label }: FigureOptions) {
  const size = width === 100 ? "" : String(width / 100);
  const text = caption.trim();
  return [
    "\\begin{figure}[" + placement + "]",
    "\t\\centering",
    "\t\\includegraphics[width=" + size + "\\linewidth]{" + path + "}",
    ...(text ? ["\t\\caption{" + text + "}"] : []),
    // A label without a caption would point at the section instead.
    ...(text && label ? ["\t\\label{" + label + "}"] : []),
    "\\end{figure}",
  ].join("\n");
}

/** Keeps a block on its own lines, given the characters either side of where it goes. */
export function onOwnLines(block: string, before: string, after: string) {
  return (before && before !== "\n" ? "\n" : "") + block + (after === "\n" ? "" : "\n");
}

/** Why a figure can't be inserted as entered, or "" if it can. */
export function figureProblem(options: FigureOptions, labels: Set<string>, inside: boolean) {
  const { path, caption, label } = options;
  if (inside) return "Move the caret out of the equation.";
  if (/[{}%#\\]/.test(path)) return "Rename the file: its path can't contain { } % # or \\.";
  const group = "{" + caption + "}";
  // An unescaped % would also swallow the closing brace.
  if (readGroup(group, 0) !== caption || readGroup(group.split("\n").map(stripComment).join("\n"), 0) === null) {
    return "Balance the braces in the caption and escape any %.";
  }
  if (/[\s{}%#\\,~]/.test(label)) return "Labels can't contain spaces or { } % # \\ , ~";
  if (labels.has(label)) return "That label is already in use.";
  return "";
}
