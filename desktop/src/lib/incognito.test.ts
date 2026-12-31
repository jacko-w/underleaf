import { expect, it } from "vitest";
import { incognitoLabel, releaseResolutions, type IncognitoStatus } from "./incognito";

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
