import { beforeEach, expect, it, vi } from "vitest";

const disk = new Map<string, string>();
const failing = new Set<string>();
vi.mock("./ipc", () => ({
  errorMessage: String,
  ipc: {
    backups: async () => [],
    readFile: async (path: string) => disk.get(path)!,
    writeFile: async (path: string, text: string) => {
      if (failing.has(path)) throw new Error("disk full");
      disk.set(path, text);
    },
  },
}));
vi.mock("./compile", () => ({ scheduleAutoCompile: () => undefined }));
vi.mock("./storage", () => ({ readStored: () => null }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ ask: async () => false }));

import { replaceInProject } from "./files";
import { findMatches } from "./projectSearch";
import { editorBridge, state } from "./state";

const edit = (path: string, text: string) => ({
  path,
  text,
  matches: findMatches(text, "old", { matchCase: true, wholeWord: false }),
});
let editor = "";

beforeEach(() => {
  vi.useFakeTimers();
  disk.clear();
  failing.clear();
  for (const path of ["open.tex", "a.tex", "b.tex"]) disk.set(path, "old");
  editor = "old";
  Object.assign(state, {
    openPath: "open.tex", openKind: "text", content: "old", savedContent: "old", saveState: "saved",
    texts: {}, toasts: [],
  });
  editorBridge.getContent = () => editor;
  editorBridge.applyChanges = (changes) => {
    for (const c of [...changes].reverse()) editor = editor.slice(0, c.from) + c.insert + editor.slice(c.to);
    return true;
  };
});

const run = () => replaceInProject(["open.tex", "a.tex", "b.tex"].map((p) => edit(p, "old")), "new");

it("replaces in the editor and on disk", async () => {
  await run();
  expect([...disk.values()]).toEqual(["new", "new", "new"]);
  expect(editor).toBe("new");
});

it("changes nothing if any file differs from what was searched", async () => {
  disk.set("b.tex", "old, edited");
  await run();
  expect([...disk.values()]).toEqual(["old", "old", "old, edited"]);
  expect(editor).toBe("old");
});

it("changes nothing if the open file differs", async () => {
  editor = state.content = state.savedContent = "old, edited";
  await run();
  expect(disk.get("a.tex")).toBe("old");
  expect(editor).toBe("old, edited");
});

it("says which files changed when a write fails", async () => {
  failing.add("b.tex");
  await run();
  expect(disk.get("a.tex")).toBe("new");
  expect(disk.get("b.tex")).toBe("old");
  expect(state.toasts.at(-1)?.message).toContain("Changed: open.tex, a.tex.");
});
