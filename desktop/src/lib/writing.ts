import type { BibEntry } from "./latex";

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
