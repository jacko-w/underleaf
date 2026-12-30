import { readGroup, stripComment, type BibEntry } from "./latex";

export const writingTools = {
  symbols: "Symbols", equations: "Equations", citations: "Citations", figures: "Figures", references: "References",
  tables: "Tables",
} as const;
export type WritingTool = keyof typeof writingTools;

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

export function matchesCitation(entry: BibEntry, query: string) {
  const text = [entry.key, entry.info, entry.author, entry.year].join(" ").toLowerCase();
  return query.toLowerCase().trim().split(/\s+/).every(word => text.includes(word));
}

// Scan up to the caret so unfinished equations work too. Skip escapes and comments.
export function inMath(before: string) {
  const tokens = /\\(begin|end)\{(?:math|displaymath|equation|align|alignat|gather|multline|eqnarray|flalign)\*?\}|\\verb\*?([^\w\s]).*?\2|\\.|%[^\n]*|\$\$?/g;
  let math = false;
  for (const [token, env] of before.matchAll(tokens)) {
    if (token.startsWith("$")) math = !math;
    else if (env === "begin" || token === "\\(" || token === "\\[") math = true;
    else if (env === "end" || token === "\\)" || token === "\\]") math = false;
  }
  return math;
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
