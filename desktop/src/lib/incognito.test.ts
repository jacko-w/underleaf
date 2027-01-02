import { expect, it } from "vitest";
import { elapsed, fullTime, incognitoLabel, releaseResolutions, scheduleQuestion, type IncognitoStatus } from "./incognito";

const status = (patch: Partial<IncognitoStatus>): IncognitoStatus =>
  ({ since: 0, releaseAt: null, state: "private", reason: null, elsewhere: false, ...patch });

it("says what the pause is waiting for", () => {
  const now = new Date(2026, 0, 5, 7).getTime();
  const at = new Date(2026, 0, 5, 8).getTime();
  const tomorrow = new Date(2026, 0, 6, 8).getTime();
  expect(incognitoLabel(status({}), now)).toBe("Local only until turned off");
  const today = incognitoLabel(status({ state: "scheduled", releaseAt: at }), now);
  expect(today).toMatch(/^Local only until 0?8/);
  expect(incognitoLabel(status({ state: "scheduled", releaseAt: tomorrow }), now).length).toBeGreaterThan(today.length);
  expect(incognitoLabel(status({ state: "scheduled", releaseAt: at }), at)).toBe("Sync overdue");
  expect(incognitoLabel(status({ state: "overdue", releaseAt: at }), now)).toBe("Sync overdue");
  expect(incognitoLabel(status({ state: "blocked", releaseAt: at }), now)).toBe("Sync needs review");
});

it("leaves conflicts, blocked and remote-only files out of an unattended sync", () => {
  const file = (path: string, base: string | null, local: string | null, remote: string | null, blocked: string | null = null) =>
    ({ path, base, local, remote, blocked, version: remote === null ? null : 1, hasRemote: remote !== null });
  const sent = releaseResolutions([
    file("push.tex", "a\n", "b\n", "a\n"),
    file("conflict.tex", "a\n", "b\n", "c\n"),
    file("remote.tex", null, null, "theirs\n"),
    file("plot.png", null, null, null, "Blocked"),
    // Sent on purpose: Rust sees it is new to Overleaf and stops the whole release.
    file("new.tex", null, "new\n", null),
  ]);
  expect(sent.map(r => [r.file.path, r.text])).toEqual([["push.tex", "b\n"], ["new.tex", "new\n"]]);
});

it("says how long it has been on", () => {
  const minute = 60_000;
  expect([0, minute, 59 * minute, 60 * minute, 47 * 60 * minute, 72 * 60 * minute].map(ms => elapsed(0, ms)))
    .toEqual(["less than a minute", "1 minute", "59 minutes", "1 hour", "47 hours", "3 days"]);
});

it("asks for one named time, project and later edits, and expires with it", () => {
  const at = new Date(2026, 0, 6, 8).getTime();
  let now = at - 3_600_000;
  const question = scheduleQuestion(at, "Estuary notes", () => now);
  // Date, year and time zone are all part of it.
  expect(question.message).toContain(fullTime(at));
  expect(fullTime(at)).toContain("2026");
  expect(question.message).toContain("“Estuary notes”");
  expect(question.message).toContain("including edits you make until then");
  expect(question.still!()).toBe(true);
  now = at - 30_000;
  expect(question.still!()).toBe(false);
});
