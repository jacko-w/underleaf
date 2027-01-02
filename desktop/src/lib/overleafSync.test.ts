import { beforeEach, expect, it, vi } from "vitest";

const calls: { cmd: string; args: Record<string, unknown> }[] = [];
let answers: Record<string, (args: Record<string, unknown>) => unknown> = {};
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args: Record<string, unknown> = {}) => {
    calls.push({ cmd, args });
    return answers[cmd]?.(args) ?? null;
  },
}));

import type { SyncFile } from "./documentSync";
import { choices, compare, flushSyncDraft, noteOf, openSync, resetSync, review, send, settled, sync } from "./overleafSync";
import { session, state } from "./state";

const sent = () => calls.filter(c => c.cmd === "sync_overleaf");
const count = (cmd: string) => calls.filter(c => c.cmd === cmd).length;
const file = (path: string, base: string | null, local: string | null, remote: string | null): SyncFile =>
  ({ path, base, local, remote, version: 1, blocked: null, hasRemote: remote !== null });
let files: SyncFile[];
let disk: string;

beforeEach(() => {
  calls.length = 0;
  session.generation++;
  resetSync();
  disk = "";
  files = [
    file("mine.tex", "a\n", "b\n", "a\n"),
    file("theirs.tex", "a\n", "a\n", "b\n"),
    file("both.tex", "a\n", "b\n", "c\n"),
    file("new.tex", null, "n\n", null),
    { ...file("plot.png", null, null, null), blocked: "Binary", hasRemote: true },
  ];
  state.info = { root: "/paper", overleafName: "Paper" } as unknown as typeof state.info;
  Object.assign(state, { incognito: null, conflict: null, saveState: "saved", lastSavedAt: null, openPath: null });
  answers = {
    compare_overleaf: () => ({ projectId: "id", files: structuredClone(files) }),
    sync_draft: ({ draft }) => draft === null ? disk || null : void (disk = draft as string),
  };
});
const conflict = () => sync.files.find(p => p.file.path === "both.tex")!;
const settle = (text = "both\n") => { conflict().parts.find(p => p.conflict)!.text = text; };

it("sends nothing until every conflict is settled and the list has been confirmed", async () => {
  await openSync();
  expect(settled.value).toBe(false);
  expect(await review()).toBe(false);
  settle();
  expect(noteOf(conflict())).toBe("Combined");
  expect(await review()).toBe(true);
  expect(sent()).toHaveLength(0);

  const confirmed = choices();
  expect(confirmed.map(c => [c.file.path, c.toOverleaf, c.toMac])).toEqual([
    ["mine.tex", true, false], ["theirs.tex", false, true], ["both.tex", true, true],
  ]);
  await send(confirmed);
  expect(sent()).toHaveLength(1);
  expect((sent()[0].args.resolutions as { text: string }[]).map(r => r.text)).toEqual(["b\n", "b\n", "both\n"]);
  expect(sent()[0].args.release).toBe(false);
  // What was left out is still there, and the saved choices are gone.
  expect(sync.files.map(p => p.file.path)).toEqual(["new.tex", "plot.png"]);
  expect(disk).toBe("");
});

it("leaves a file out, and its conflict with it", async () => {
  await openSync();
  conflict().selected = false;
  expect(await review()).toBe(true);
  expect(choices().map(c => c.file.path)).toEqual(["mine.tex", "theirs.tex"]);
});

it("withholds everything if a confirmed file has changed on either side", async () => {
  await openSync();
  settle();
  const confirmed = choices();
  files[1] = { ...files[1], remote: "c\n" };
  await send(confirmed);
  expect(sent()).toHaveLength(0);
  expect(sync.notice).toContain("nothing was sent");
  expect(noteOf(conflict())).toBe("Combined");
});

it("compares again before asking when something was typed since", async () => {
  await openSync();
  conflict().selected = false;
  state.lastSavedAt = Date.now() + 1000;
  files[0] = { ...files[0], local: "typed\n" };
  expect(await review()).toBe(true);
  expect(choices()[0].text).toBe("typed\n");
});

it("never starts an exchange while the project is local only", async () => {
  state.incognito = { since: 0, releaseAt: null, state: "private", reason: null, elsewhere: false };
  await openSync();
  await compare();
  await compare(true);
  await send([{ file: files[0], text: "b\n", toOverleaf: true, toMac: false }]);
  expect(calls.filter(c => c.cmd !== "sync_draft")).toEqual([]);
  expect(await review()).toBe(false);
});

it("drops a comparison, and sends nothing, once a pause has begun", async () => {
  await openSync();
  settle();
  const confirmed = choices();
  answers.compare_overleaf = () => {
    state.incognito = { since: 0, releaseAt: null, state: "private", reason: null, elsewhere: false };
    return { projectId: "id", files: [] };
  };
  await send(confirmed);
  expect(sent()).toHaveLength(0);
  expect(sync.files).toHaveLength(5);
});

it("keeps choices on this Mac and restores them after a relaunch, also offline", async () => {
  await openSync();
  settle("half written");
  await flushSyncDraft();
  expect(disk).toContain("half written");

  session.generation++;
  resetSync();
  await flushSyncDraft();
  expect(disk).toContain("half written");
  answers.compare_overleaf = () => { throw { kind: "timeout" }; };
  await openSync();
  expect(sync.problem?.kind).toBe("offline");
  expect(noteOf(conflict())).toBe("Combined");
  // Restored work is there to read, and can't be sent before a comparison.
  expect(await review()).toBe(false);
  expect(sent()).toHaveLength(0);
});

it("keeps combined text whose conflict has changed", async () => {
  await openSync();
  settle("careful words\n");
  files[2] = { ...files[2], remote: "d\n" };
  await compare();
  expect(settled.value).toBe(false);
  expect(sync.earlier["both.tex"]).toBe("careful words\n");
  await flushSyncDraft();
  expect(disk).toContain("careful words");
});

it("carries on after signing in, without repeating a write", async () => {
  await openSync();
  settle();
  answers.sync_overleaf = () => { throw { kind: "syncInterrupted", completed: 1, reason: { kind: "signInRequired" } }; };
  await send(choices());
  expect(sync.problem).toMatchObject({ kind: "signIn" });
  expect(sync.problem?.message).toContain("1 file was synced");
  expect(sync.ready).toBe(false);
  await compare(true);
  expect([count("overleaf_sign_in"), sent().length, sync.problem, sync.ready]).toEqual([1, 1, null, true]);
  expect(noteOf(conflict())).toBe("Combined");
});

it("waits for edits that are not on disk", async () => {
  state.conflict = { path: "mine.tex", diskText: "" };
  await openSync();
  expect(count("compare_overleaf")).toBe(0);
  expect(sync.problem?.message).toContain("open file");
});
