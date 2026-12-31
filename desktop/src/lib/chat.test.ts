import { beforeEach, expect, it, vi } from "vitest";
import { apply, chat, newConversation, prepare, resetChat, send, start, type ChatEvent, type Preview } from "./chat";
import type { Choice } from "./providers";

const choice: Choice = { provider: "claude", model: "haiku", effort: null };

const backend = vi.hoisted(() => ({
  calls: [] as string[],
  channel: undefined as { onmessage: (event: unknown) => void } | undefined,
  plain: false,
}));

vi.mock("@tauri-apps/api/core", () => ({
  Channel: class { onmessage = (_: unknown) => {}; },
  invoke: async (command: string, args?: Record<string, unknown>) => {
    backend.calls.push(command);
    if (command === "visibility_outline") return { sections: [{ id: "a", state: "visible" }, { id: "b", state: "hidden" }] };
    if (command === "chat_prepare") {
      expect(args?.sections).toEqual(["a"]);
      return { id: "1", plain: backend.plain, input: args?.question } as Preview;
    }
    if (command === "chat_send") backend.channel = args?.onEvent as typeof backend.channel;
  },
}));

const event = (value: ChatEvent) => backend.channel!.onmessage(value);
const text = (value: string): ChatEvent => ({ type: "text", text: value, model: null });
const read = (label: string): ChatEvent => ({ type: "read", label, refused: false, target: null });

beforeEach(() => {
  resetChat();
  Object.assign(backend, { calls: [], channel: undefined, plain: false });
});

it("keeps streamed text and reads in order, also once the citations arrive", () => {
  const turn = start("Why?");
  for (const value of [text("Let me "), text("look."), read("Read a.py"), text("\n\nSee [a.py:1-2].")]) apply(turn, value);
  expect(turn.rows.map(r => r.kind === "text" ? r.text : r.label))
    .toEqual(["Let me look.", "Read a.py", "\n\nSee [a.py:1-2]."]);

  const cite = { verified: true, target: null };
  apply(turn, {
    type: "done", model: "m", inputTokens: 1, outputTokens: 2,
    segments: [{ text: "Let me look.\n\nSee ", cite: null }, { text: "[a.py:1-2]", cite }, { text: ".", cite: null }],
  });
  expect(turn.done).toBe(true);
  expect(turn.rows.map(r => r.kind === "text" ? r.segments?.map(s => s.text) : r.label))
    .toEqual([["Let me look."], "Read a.py", ["\n\nSee ", "[a.py:1-2]", "."]]);
});

it("sends a first message only on a second step, and a bare follow-up at once", async () => {
  chat.question = "First";
  await prepare(choice, async () => {});
  expect(chat.preview?.id).toBe("1");
  expect(backend.calls).not.toContain("chat_send");
  await send(choice);
  expect(chat.running).toBe(true);
  event({ type: "done", segments: [], model: "m", inputTokens: 1, outputTokens: 1 });
  expect(chat.running).toBe(false);

  backend.plain = true;
  chat.question = "Second";
  await prepare(choice, async () => {});
  await vi.waitFor(() => expect(chat.turns.map(t => t.question)).toEqual(["First", "Second"]));
});

it("shows why a conversation closed and ignores events of one that was replaced", async () => {
  chat.question = "First";
  await prepare(choice, async () => {});
  await send(choice);
  event({ type: "failed", message: "Closed.", ended: true });
  expect(chat.ended).toBe("Closed.");
  expect(chat.running).toBe(false);

  const late = backend.channel!;
  newConversation();
  late.onmessage(text("late"));
  expect(chat.turns).toEqual([]);
  expect(chat.ended).toBe("");
});
