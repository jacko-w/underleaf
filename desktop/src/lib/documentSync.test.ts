import { describe, expect, it } from "vitest";
import { propose, result, sameInputs, type SyncFile } from "./documentSync";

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
});
