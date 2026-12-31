import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

import {
  choiceLabel, choiceProblem, loadProviders, providers, savedChoices, signIn, withModel,
  type Choice, type ProviderInfo,
} from "./providers";

const info = (changes: Partial<ProviderInfo> = {}): ProviderInfo => ({
  provider: "codex", installed: true, version: "0.179.0", signedIn: true, plan: "pro", limits: [], chat: true,
  problem: null,
  models: [
    { id: "gpt-test", name: "GPT Test", efforts: ["low", "medium"], problem: null },
    { id: "gpt-full", name: "GPT Full", efforts: ["low"], problem: "Codex limit reached." },
  ],
  ...changes,
});
const choice: Choice = { provider: "codex", model: "gpt-test", effort: "medium" };

describe("saved choices", () => {
  it("carries an older Claude model over to every place", () => {
    const claude = { provider: "claude", model: "opus", effort: null };
    expect(savedChoices({ aiModel: "opus" })).toEqual({ grammar: claude, verify: claude, research: claude });
    expect(savedChoices({}).grammar.model).toBe("sonnet");
  });

  it("keeps what was saved, even if it is no longer offered, and ignores nonsense", () => {
    const gone = { provider: "antigravity", model: "gemini-gone", effort: "max" };
    const saved = savedChoices({ aiModel: "haiku", aiChoice: { grammar: gone, verify: { provider: "other" } } });
    expect(saved.grammar).toEqual(gone);
    expect(saved.verify).toEqual({ provider: "claude", model: "haiku", effort: null });
  });
});

describe("a choice", () => {
  it("is usable only as reported", () => {
    expect(choiceProblem([info()], choice, "grammar")).toBe("");
    expect(choiceProblem([info()], { ...choice, model: "gpt-gone" }, "grammar")).toContain("Choose again");
    expect(choiceProblem([info()], { ...choice, effort: "max" }, "verify")).toContain("effort");
    expect(choiceProblem([info()], { ...choice, model: "gpt-full", effort: null }, "grammar"))
      .toBe("Codex limit reached.");
    expect(choiceProblem([info({ installed: false })], choice, "grammar")).toContain("not installed");
    expect(choiceProblem([info({ problem: "Sign in." })], choice, "research")).toBe("Sign in.");
  });

  it("cannot hold a conversation with Antigravity", () => {
    const list = [info({ provider: "antigravity", chat: false })];
    const agy: Choice = { ...choice, provider: "antigravity" };
    expect(choiceProblem(list, agy, "research")).toContain("Grammar and Verify only");
    expect(choiceProblem(list, agy, "grammar")).toBe("");
  });

  it("is named by provider, model and effort", () => {
    expect(choiceLabel([info()], choice)).toBe("Codex · GPT Test · Medium");
    expect(choiceLabel(undefined, { provider: "claude", model: "sonnet", effort: null })).toBe("Claude · sonnet");
  });

  it("keeps the effort only where the new model has it", () => {
    const [test, full] = info().models;
    expect(withModel(choice, "codex", full!)).toEqual({ provider: "codex", model: "gpt-full", effort: null });
    expect(withModel({ ...choice, effort: "low" }, "codex", test!).effort).toBe("low");
  });
});

describe("status", () => {
  beforeEach(() => {
    invoke.mockReset();
    providers.list = undefined;
  });

  it("is checked once until asked again", async () => {
    invoke.mockResolvedValue([info()]);
    await Promise.all([loadProviders(), loadProviders()]);
    await loadProviders();
    expect(invoke).toHaveBeenCalledTimes(1);
    await loadProviders(true);
    expect(invoke).toHaveBeenCalledTimes(2);
  });

  it("is read again after signing in, and a cancelled sign-in is not an error", async () => {
    invoke.mockImplementation((command: string) =>
      command === "ai_sign_in" ? Promise.reject("Stopped.") : Promise.resolve([info()]));
    await signIn("codex");
    expect(providers.signingIn).toBeNull();
    expect(providers.signInError).toBe("");
    expect(invoke.mock.calls.map(call => call[0])).toEqual(["ai_sign_in", "ai_providers"]);
  });
});
