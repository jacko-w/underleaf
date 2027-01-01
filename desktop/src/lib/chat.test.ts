import { beforeEach, expect, it, vi } from "vitest";
import {
  apply, attach, chat, newConversation, refresh, resetChat, send, start, startsNew, stop, touch,
  type ChatEvent, type Sources,
} from "./chat";
import type { Choice } from "./providers";

const claude: Choice = { provider: "claude", model: "haiku", effort: null };
const codex: Choice = { provider: "codex", model: "luna", effort: null };

const backend = vi.hoisted(() => ({
  prepared: [] as Record<string, any>[],
  sent: [] as Record<string, any>[],
  channel: undefined as { onmessage: (event: unknown) => void } | undefined,
  /** What the attached lines say now. */
  text: "",
  /** Holds chat_prepare back until it is called. */
  hold: undefined as Promise<void> | undefined,
  refuse: "",
}));

vi.mock("@tauri-apps/api/core", () => {
  const sources = (attachments: unknown[]): Sources => ({
    sections: [{ id: "a", title: "Methods", text: "We fit a line." }],
    folders: [], attached: attachments.map(() => ({ text: backend.text })), withheld: 0,
  });
  return {
    Channel: class { onmessage = (_: unknown) => {}; },
    invoke: async (command: string, args: Record<string, any>) => {
      if (command === "visibility_outline") return { sections: [{ id: "a", state: "visible" }, { id: "b", state: "hidden" }] };
      if (command === "chat_sources") return sources(args.attachments);
      if (command === "chat_prepare") {
        await backend.hold;
        backend.prepared.push(args);
        return { id: String(backend.prepared.length), fresh: args.fresh, sources: sources(args.attachments) };
      }
      if (command === "chat_send") {
        if (backend.refuse) throw new Error(backend.refuse);
        backend.sent.push(args);
        backend.channel = args.onEvent;
      }
    },
  };
});

const event = (value: ChatEvent) => backend.channel!.onmessage(value);
const done: ChatEvent = { type: "done", segments: [] };
const save = async () => {};
const selection = { kind: "selection", path: "main.tex", from: 0, to: 4 } as const;

async function ask(question: string, choice = claude) {
  chat.question = question;
  await send(choice, save);
}

beforeEach(async () => {
  resetChat();
  Object.assign(backend, { prepared: [], sent: [], channel: undefined, text: "Line one", hold: undefined, refuse: "" });
  await refresh();
});

it("keeps streamed text and reads in order, also once the citations arrive", () => {
  const turn = start("Why?");
  const text = (value: string): ChatEvent => ({ type: "text", text: value, model: null });
  const read: ChatEvent = { type: "read", label: "Read a.py", refused: false, target: null };
  for (const value of [text("Let me "), text("look."), read, text("\n\nSee [a.py:1-2].")]) apply(turn, value);
  expect(turn.rows.map(r => r.kind === "text" ? r.text : r.label))
    .toEqual(["Let me look.", "Read a.py", "\n\nSee [a.py:1-2]."]);

  const cite = { verified: true, target: null };
  apply(turn, {
    type: "done",
    segments: [{ text: "Let me look.\n\nSee ", cite: null }, { text: "[a.py:1-2]", cite }, { text: ".", cite: null }],
  });
  expect(turn.done).toBe(true);
  expect(turn.rows.map(r => r.kind === "text" ? r.segments?.map(s => s.text) : r.label))
    .toEqual([["Let me look."], "Read a.py", ["\n\nSee ", "[a.py:1-2]", "."]]);
});

it("sends once on one click, and sends what is attached only with the first message", async () => {
  attach("main.tex:1-1", selection);
  await refresh();
  chat.question = "First";
  // A second click while the message is being built does nothing.
  await Promise.all([send(claude, save), send(claude, save)]);
  expect(backend.sent).toHaveLength(1);
  expect(backend.prepared[0]).toMatchObject({ question: "First", sections: ["a"], fresh: true, attachments: [selection] });
  expect(chat.question).toBe("");
  event(done);
  expect(chat.running).toBe(false);

  await ask("Second");
  expect(backend.prepared[1]).toMatchObject({ fresh: false, attachments: [] });
  expect(chat.turns.map(t => t.question)).toEqual(["First", "Second"]);
});

it("sends once after the model changes, as a new chat", async () => {
  await ask("First");
  event(done);
  expect(startsNew(claude)).toBe(false);

  // Choosing sends nothing.
  touch();
  expect(startsNew(codex)).toBe(true);
  expect(backend.sent).toHaveLength(1);

  await ask("Second", codex);
  expect(backend.sent).toHaveLength(2);
  expect(backend.prepared[1]).toMatchObject({ fresh: true, choice: codex });
  expect(chat.turns.map(t => t.question)).toEqual(["Second"]);
  expect(startsNew(codex)).toBe(false);
});

it("holds a message whose text is not what was shown, until the next click", async () => {
  attach("main.tex:1-1", selection);
  await refresh();
  backend.text = "Line two";
  await ask("Why?");
  expect(backend.sent).toEqual([]);
  expect(chat.changed).toBe(true);
  expect(chat.question).toBe("Why?");
  expect(chat.shown?.attached).toEqual([{ text: "Line two" }]);

  await send(claude, save);
  expect(backend.sent).toHaveLength(1);
  expect(chat.changed).toBe(false);
});

it("says so when what was chosen reads differently, not when the author chooses", async () => {
  attach("main.tex:1-1", selection);
  await refresh();
  expect(chat.changed).toBe(false);

  backend.text = "Line two";
  await refresh();
  expect(chat.changed).toBe(true);
});

it("drops a message that is stopped or changed before it goes", async () => {
  for (const interrupt of [stop, touch, newConversation]) {
    let release = () => {};
    backend.hold = new Promise<void>(resolve => { release = resolve; });
    chat.question = "Never mind";
    const sending = send(claude, save);
    expect(chat.preparing).toBe(true);
    interrupt();
    release();
    await sending;
    expect(chat.preparing).toBe(false);
    expect(chat.question).toBe("Never mind");
  }
  expect(backend.sent).toEqual([]);
  expect(chat.turns).toEqual([]);
});

it("keeps the draft and what was typed since, and asks again without touching it", async () => {
  backend.refuse = "Claude limit reached.";
  await ask("First");
  expect(chat.turns).toEqual([]);
  expect(chat.question).toBe("First");
  expect(chat.error).toBe("Claude limit reached.");

  backend.refuse = "";
  await ask("First");
  chat.question = "Half typed";
  event({ type: "failed", message: "Stopped.", ended: false });
  expect(chat.turns[0]!.failed).toBe("Stopped.");

  // The first message may not have arrived, so asking again starts over.
  await send(claude, save, "First");
  expect(backend.prepared.at(-1)).toMatchObject({ question: "First", fresh: true });
  expect(chat.question).toBe("Half typed");
});

it("starts over after a conversation closed and ignores events of one that was replaced", async () => {
  await ask("First");
  event(done);
  event({ type: "failed", message: "Closed.", ended: true });
  expect(chat.ended).toBe(true);
  expect(startsNew(claude)).toBe(true);

  await ask("Second");
  const late = backend.channel!;
  newConversation();
  late.onmessage({ type: "text", text: "late", model: null });
  expect(chat.turns).toEqual([]);
  expect(chat.ended).toBe(false);
});
