import type { CommentThread, OverleafError, ReviewAction, TrackedChange } from "./overleaf";

export type ReviewItem = CommentThread | TrackedChange;

export function draftKey(project: string, action: ReviewAction) {
  return action.kind === "add"
    ? JSON.stringify([project, action.kind, action.path, action.position, action.text])
    : JSON.stringify([project, action.kind, action.id]);
}

export function reviewKey(item: ReviewItem) {
  return "threadId" in item ? "thread:" + item.threadId : "change:" + item.id;
}

export function authorName(user: TrackedChange["author"] | null) {
  return user?.name || [user?.first_name, user?.last_name].filter(Boolean).join(" ") || "Reviewer";
}

// Maps each line string to its unique 0-based index, or -1 if it appears more than once.
function buildLineIndex(lines: string[]): Map<string, number> {
  const index = new Map<string, number>();
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    index.set(line, index.has(line) ? -1 : i);
  }
  return index;
}

export function reviewTarget(item: ReviewItem, source: string, cached = false) {
  const text = source.includes("\r\n") ? source.replaceAll("\r\n", "\n") : source;
  const lines = text.split("\n");
  return locate(item, lines, null, cached);
}

function locate(item: ReviewItem, lines: string[], lineIndex: Map<string, number> | null, cached: boolean) {
  const expected = item.context?.line.replace(/\r$/, "");
  if (cached && !expected) return null;
  const uniqueIdx = (s: string) => {
    if (lineIndex) return lineIndex.get(s) ?? -2;
    const first = lines.indexOf(s);
    if (first < 0) return -2;
    return first === lines.lastIndexOf(s) ? first : -1;
  };
  if (expected && uniqueIdx(expected) === -1) return null;
  let line = item.line;
  // A local edit above the passage may have shifted it. Only relocate a unique line.
  if (expected !== undefined && lines[line - 1] !== expected) {
    if (!expected.trim()) return null;
    const index = uniqueIdx(expected);
    if (index < 0) return null;
    line = index + 1;
  }
  const column = item.column;
  if (!lines[line - 1] || column < 1 || column > lines[line - 1].length + 1) return null;

  // Deleted text is absent from the visible Overleaf document.
  if ("kind" in item && item.kind === "delete") {
    if (!expected?.trim()) return null;
    return { line, column, length: 0 };
  }
  const rawSelection = "selectedText" in item ? item.selectedText : item.text;
  const selection = rawSelection.includes("\r\n") ? rawSelection.replaceAll("\r\n", "\n") : rawSelection;
  if (!selection) return null;
  const lineCount = selection.includes("\n") ? selection.split("\n").length : 1;
  const passage = lineCount === 1 ? lines[line - 1] : lines.slice(line - 1, line - 1 + lineCount).join("\n");
  if (!passage.startsWith(selection, column - 1)) return null;
  return { line, column, length: selection.length };
}

export function reviewPassages(items: ReviewItem[], path: string | null, source: string, cached: boolean) {
  if (!path) return [];
  const relevant = items.filter(item => item.path === path);
  if (!relevant.length) return [];
  const lines = source.split("\n");
  const lineIndex = buildLineIndex(lines);
  const starts = new Array<number>(lines.length + 1);
  starts[0] = 0;
  for (let i = 0; i < lines.length; i++) starts[i + 1] = starts[i] + lines[i].length + 1;
  const out: { key: string; kind: "comment" | "insert" | "delete"; from: number; to: number }[] = [];
  for (const item of relevant) {
    const target = locate(item, lines, lineIndex, cached);
    if (!target) continue;
    const from = starts[target.line - 1] + target.column - 1;
    const kind = "kind" in item ? item.kind : "comment";
    out.push({ key: reviewKey(item), kind, from, to: from + target.length });
  }
  return out;
}

export function diagnostic(error: Extract<OverleafError, { kind: "invalidResponse" }>) {
  return [
    `olcli ${error.version ?? "unknown"}`,
    `Command: olcli ${error.command}`,
    `Exit code: ${error.code}`,
    `Invalid response at line ${error.line}, column ${error.column}`,
  ].join("\n");
}
