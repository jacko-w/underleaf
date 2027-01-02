import { beforeEach, expect, it, vi } from "vitest";

const disk = new Map<string, string>();
const commands: string[] = [];
let edits: unknown[] = [];
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (command: string) => {
    commands.push(command);
    return edits;
  },
}));
vi.mock("./ipc", () => ({
  errorMessage: (error: Error) => error.message,
  ipc: {
    backups: async () => [],
    readFile: async (path: string) => disk.get(path)!,
    writeFile: async (path: string, text: string) => void disk.set(path, text),
  },
}));
vi.mock("./compile", () => ({ scheduleAutoCompile: () => commands.push("compile") }));
vi.mock("./storage", () => ({ readStored: () => null }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ ask: async () => false }));

import type { Label } from "./references";
import { editorBridge, state } from "./state";
import { applyUpdates, figureImage, keepVisible, sentText, shown, textChanged, verify, type Claim, type Run } from "./verify";

const change = (path: string, expected: string, insert: string) => ({ path, from: 0, to: expected.length, expected, insert });
const run = (): Run => ({
  provider: "claude",
  report: {
    claims: [{ id: 0, path: "a.tex" }, { id: 1, path: "b.tex" }] as Claim[],
    findings: [], discarded: 0, outline: [], checked: 1, total: 1,
  },
  usage: { inputTokens: 0, outputTokens: 0 },
  sections: ["s1"], texts: { "a.tex": "1.0 K" }, applied: [], changed: false,
});

let editor = "";
let undoSteps: string[] = [];

beforeEach(() => {
  vi.useFakeTimers();
  disk.clear();
  disk.set("main.tex", "main");
  disk.set("a.tex", "1.0 K");
  disk.set("b.tex", "2.0 K");
  commands.length = 0;
  undoSteps = [];
  editor = "main";
  Object.assign(state, {
    openPath: "main.tex", openKind: "text", content: "main", savedContent: "main", saveState: "saved",
    conflict: null, texts: { "a.tex": "1.0 K" }, toasts: [],
  });
  editorBridge.getContent = () => editor;
  editorBridge.setContent = (text) => void (editor = text);
  editorBridge.applyChanges = (changes) => {
    if (changes.some(c => editor.slice(c.from, c.to) !== c.expected)) return false;
    for (const c of [...changes].reverse()) editor = editor.slice(0, c.from) + c.insert + editor.slice(c.to);
    undoSteps.push(`${state.openPath}:${changes.length}`);
    return true;
  };
});

it("applies each file as one undo step, saves it and does nothing else", async () => {
  edits = [change("a.tex", "1.0", "1.5"), change("b.tex", "2.0", "2.5")];
  const current = run();
  await applyUpdates(current, [0, 1]);
  expect([disk.get("a.tex"), disk.get("b.tex")]).toEqual(["1.5 K", "2.5 K"]);
  expect(undoSteps).toEqual(["a.tex:1", "b.tex:1"]);
  expect(current.applied).toEqual([0, 1]);
  expect(current.changed).toBe(true);
  expect(state.openPath).toBe("main.tex");
  // No sync, AI request or build.
  expect(commands).toEqual(["verify_apply"]);
});

it("stops at a file that changed and says which were changed", async () => {
  edits = [change("a.tex", "1.0", "1.5"), change("b.tex", "2.0", "2.5")];
  disk.set("b.tex", "2.1 K");
  const current = run();
  await expect(applyUpdates(current, [0, 1])).rejects.toThrow("b.tex was not changed: its text differs from what was checked. Changed: a.tex.");
  expect(disk.get("b.tex")).toBe("2.1 K");
  expect(current.applied).toEqual([0]);
  expect(state.openPath).toBe("main.tex");
});

it("marks edited text and drops a report on more than AI may now read", () => {
  verify.paper = run();
  expect(textChanged(verify.paper)).toBe(false);
  state.texts["a.tex"] = "1.1 K";
  expect(textChanged(verify.paper)).toBe(true);
  keepVisible(["s1", "s2"]);
  expect(verify.paper).not.toBeNull();
  keepVisible(["s2"]);
  expect(verify.paper).toBeNull();
});

it("finds the file a labelled figure includes", () => {
  const text = [
    "\\graphicspath{{plots/}}",
    "\\begin{figure}",
    "% \\includegraphics{old}",
    "\\includegraphics[width=\\linewidth]{warming}",
    "\\caption{Warming.}\\label{fig:warming}",
    "\\end{figure}",
  ].join("\n");
  const label = { key: "fig:warming", path: "paper/body.tex", from: text.indexOf("\\label") } as Label;
  const texts = { "paper/body.tex": text };
  expect(figureImage(label, texts, ["paper/plots/warming.pdf", "paper/plots/old.pdf"], "paper/main.tex"))
    .toBe("paper/plots/warming.pdf");
  expect(figureImage(label, texts, [], "paper/main.tex")).toBeNull();
});

it("turns what would be sent into text to read, keeping all of it", () => {
  const input = "Manuscript:\n[REDACTED] notice\n[Section: Results]\nThe coast was 2.5 degrees warmer.\n\nLinked results:\n"
    + JSON.stringify({ id: "r1", name: "Difference", figure: null, units: "K", filters: [["region", "north"]] })
    + "\n\nAttached:\n" + JSON.stringify({ attachment: "selection", path: "main.tex", text: "two\nlines" }) + "\nnot json";
  const sent = sentText(input);
  expect(sent.sections).toEqual([
    { title: "", text: "[REDACTED] notice" }, { title: "Results", text: "The coast was 2.5 degrees warmer." },
  ]);
  expect(sent.linked).toEqual(["name: Difference\nunits: K\nfilters: region, north"]);
  expect(sent.attached).toEqual(["attachment: selection\npath: main.tex\ntext: two\nlines", "not json"]);
});

it("shows a value without floating point noise", () => {
  expect([14.2 * 3, 0.1 + 0.2, -1 / 3, 2].map(shown).map(String)).toEqual(["42.6", "0.3", "-0.333333333333", "2"]);
  // A count is exact however large, and a small number keeps its digits.
  expect(shown(1234567890123456)).toBe(1234567890123456);
  expect(shown(1.23456e-9)).toBe(1.23456e-9);
});
