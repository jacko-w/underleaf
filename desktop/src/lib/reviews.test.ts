import { beforeEach, expect, it, vi } from "vitest";
import type { Review } from "./overleaf";

const api = vi.hoisted(() => ({ cachedReview: vi.fn(), review: vi.fn(), applyReview: vi.fn(), signIn: vi.fn() }));
vi.mock("./overleaf", () => ({ overleaf: api }));

import { canAct, canDraft, groups, post, refresh, resetReview, review } from "./reviews";
import { session, state } from "./state";

const thread = (threadId: string, resolved = false) => ({
  threadId, resolved, docId: "doc", path: "main.tex", position: 0, line: 1, column: 1, context: null, selectedText: "sky", messages: [],
});
const snapshot = (...comments: Review["comments"]): Review => ({ projectId: "one", refreshed: 1, cacheFailed: false, comments, changes: [] });

beforeEach(() => {
  vi.resetAllMocks();
  api.cachedReview.mockResolvedValue(null);
  state.incognito = null;
  resetReview();
});

it("counts each open thread once", async () => {
  api.review.mockResolvedValue(snapshot(thread("a"), thread("a"), thread("b"), thread("c", true)));
  await refresh();
  expect(groups.value.Open).toHaveLength(2);
  expect(groups.value.Resolved).toHaveLength(1);
  expect(canAct.value).toBe(true);
});

it("keeps the saved copy read-only when Overleaf can't be reached", async () => {
  api.cachedReview.mockResolvedValue(snapshot(thread("a")));
  api.review.mockRejectedValue({ kind: "timeout" });
  await refresh();
  expect(groups.value.Open).toHaveLength(1);
  expect([canAct.value, canDraft.value]).toEqual([false, false]);
  await expect(post({ kind: "resolve", id: "a" })).rejects.toBeTruthy();
  expect(api.applyReview).not.toHaveBeenCalled();
});

it("reads and sends nothing while the project is local only", async () => {
  state.incognito = { since: 0, releaseAt: null, state: "private", reason: null, elsewhere: false };
  api.cachedReview.mockResolvedValue(snapshot(thread("a")));
  await refresh();
  expect(api.review).not.toHaveBeenCalled();
  expect([canAct.value, canDraft.value]).toEqual([false, true]);
  await expect(post({ kind: "resolve", id: "a" })).rejects.toBeTruthy();
  expect(api.applyReview).not.toHaveBeenCalled();
});

it("does not show a review that was read before a write", async () => {
  api.review.mockResolvedValue(snapshot(thread("a")));
  await refresh();
  let answer = (_: Review) => {};
  api.review.mockReturnValueOnce(new Promise<Review>(resolve => { answer = resolve; }));
  const reading = refresh();
  await post({ kind: "resolve", id: "a" });
  api.review.mockResolvedValue(snapshot(thread("a", true)));
  answer(snapshot(thread("a")));
  await reading;
  expect(groups.value.Open).toHaveLength(0);
});

it("drops a review that arrives after the project was closed", async () => {
  let answer = (_: Review) => {};
  api.review.mockReturnValueOnce(new Promise<Review>(resolve => { answer = resolve; }));
  const reading = refresh();
  await vi.waitFor(() => expect(api.review).toHaveBeenCalled());
  session.generation++;
  resetReview();
  answer(snapshot(thread("a")));
  await reading;
  expect(review.data).toBeNull();
});
