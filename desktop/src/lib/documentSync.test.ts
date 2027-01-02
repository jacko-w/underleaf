import { describe, expect, it } from "vitest";
import { propose, renew, result, sameInputs, segments, type SyncFile } from "./documentSync";

const file: SyncFile = {
  path: "main.tex", base: "First\nMiddle\nLast\n", local: "Local\nMiddle\nLast\n",
  remote: "First\nMiddle\nRemote\n", blocked: null, version: 3, hasRemote: true,
};

describe("document sync", () => {
  it("uses the common text to determine the direction", () => {
    const local = propose({ ...file, remote: file.base });
    expect(local.label).toBe("Push");
    expect(result(local)).toBe(file.local);
    const remote = propose({ ...file, local: file.base });
    expect(remote.label).toBe("Pull");
    expect(result(remote)).toBe(file.remote);
  });

  it("combines independent edits without changing the last newline", () => {
    expect(result(propose(file))).toBe("Local\nMiddle\nRemote\n");
    expect(result(propose({ ...file, remote: file.remote!.trimEnd() }))).toBe("Local\nMiddle\nRemote");
  });

  it("requires a decision on every overlap, including an intentional deletion", () => {
    const proposal = propose({ ...file, local: "A\nMiddle\nB\n", remote: "C\nMiddle\nD\n" });
    const parts = proposal.parts.filter(p => p.conflict);
    expect(parts).toHaveLength(2);
    expect(result(proposal)).toBeNull();
    parts[0].text = "Revised";
    expect(result(proposal)).toBeNull();
    parts[1].text = "";
    expect(result(proposal)).toBe("Revised\nMiddle\n");
  });

  it("does not select additions, missing files or unsafe differences by default", () => {
    expect(propose({ ...file, local: null }).selected).toBe(false);
    expect(propose({ ...file, remote: null }).selected).toBe(false);
    expect(result(propose({ ...file, blocked: "No shared version" }))).toBeNull();
  });

  it("only reuses resolutions for unchanged inputs", () => {
    expect(sameInputs(file, { ...file, version: 4 })).toBe(true);
    expect(sameInputs(file, { ...file, remote: "another edit" })).toBe(false);
    expect(sameInputs(file, { ...file, base: null })).toBe(false);
  });

  const overlap = { ...file, base: "First\nMiddle\nLast\nEnd\n", local: "Mine\nMiddle\nLast\nOur end\n", remote: "Theirs\nMiddle\nAdded\nLast\nEnd\n" };

  it("puts every conflict in its place against either copy", () => {
    const proposal = propose(overlap);
    for (const side of ["local", "remote"] as const) {
      const all = segments(proposal, side);
      expect(all.map(s => s.before).join("")).toBe(overlap[side]);
      expect(all.map(s => !!s.part)).toEqual([true, false]);
      expect(all[1]).toMatchObject({ beforeLine: 2, afterLine: 2 });
    }
    proposal.parts[0].text = "Mine\nTheirs\n";
    const all = segments(proposal, "remote");
    expect(all.map(s => s.after).join("")).toBe(result(proposal));
    expect(all[1].afterLine).toBe(3);
  });

  it("compares a file without conflicts as one stretch", () => {
    expect(segments(propose({ ...file, remote: file.base }), "remote")).toEqual([
      { before: file.base, after: file.local, beforeLine: 1, afterLine: 1, part: undefined },
    ]);
    expect(segments(propose({ ...file, remote: null }), "remote")).toMatchObject([{ before: "", after: file.local }]);
  });

  it("keeps decisions only about text that is still the same", () => {
    const old = propose(overlap);
    old.parts[0].text = "Both\n";
    const moved = renew(old, { ...overlap, local: overlap.local + "More\n" });
    expect(moved.parts.find(p => p.conflict)?.text).toBe("Both\n");
    expect(result(moved)).toContain("More\n");
    const changed = renew(old, { ...overlap, remote: "Theirs again\nMiddle\nLast\nEnd\n" });
    expect(result(changed)).toBeNull();
  });

  it("keeps a file out of the sync, and never adds one by itself", () => {
    const push = { ...file, remote: file.base };
    const out = { ...propose(push), selected: false };
    expect(renew(out, { ...push, local: "More\n" }).selected).toBe(false);
    expect(renew(out, file).selected).toBe(false);
    expect(renew({ ...propose(push), selected: true }, { ...push, remote: null }).selected).toBe(false);
  });
});
