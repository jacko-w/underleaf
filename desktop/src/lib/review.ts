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

export function reviewTarget(item: ReviewItem, source: string, cached = false) {
  const text = source.replaceAll("\r\n", "\n");
  return locate(item, text.split("\n"), cached);
}

function locate(item: ReviewItem, lines: string[], cached: boolean) {
  const expected = item.context?.line.replace(/\r$/, "");
  if (cached && !expected) return null;
  if (expected && lines.indexOf(expected) !== lines.lastIndexOf(expected)) return null;
  let line = item.line;
  // A local edit above the passage may have shifted it. Only relocate a unique line.
  if (expected !== undefined && lines[line - 1] !== expected) {
    const index = lines.indexOf(expected);
    if (!expected.trim() || index < 0 || index !== lines.lastIndexOf(expected)) return null;
    line = index + 1;
  }
  const column = item.column;
  if (!lines[line - 1] || column < 1 || column > lines[line - 1].length + 1) return null;

  // Deleted text is absent from the visible Overleaf document.
  if ("kind" in item && item.kind === "delete") {
    if (!expected?.trim()) return null;
    return { line, column, length: 0 };
  }
  const selection = ("selectedText" in item ? item.selectedText : item.text).replaceAll("\r\n", "\n");
  const passage = lines.slice(line - 1, line - 1 + selection.split("\n").length).join("\n");
  if (!selection || !passage.startsWith(selection, column - 1)) return null;
  return { line, column, length: selection.length };
}

export function reviewPassages(items: ReviewItem[], path: string | null, source: string, cached: boolean) {
  const lines = source.split("\n");
  const starts = [0];
  for (const line of lines) starts.push(starts[starts.length - 1] + line.length + 1);
  return items.flatMap(item => {
    if (item.path !== path) return [];
    const target = locate(item, lines, cached);
    if (!target) return [];
    const from = starts[target.line - 1] + target.column - 1;
    const kind = "kind" in item ? item.kind : "comment";
    return [{ key: reviewKey(item), kind, from, to: from + target.length }];
  });
}

export function diagnostic(error: Extract<OverleafError, { kind: "invalidResponse" }>) {
  return [
    `olcli ${error.version ?? "unknown"}`,
    `Command: olcli ${error.command}`,
    `Exit code: ${error.code}`,
    `Invalid response at line ${error.line}, column ${error.column}`,
  ].join("\n");
}
