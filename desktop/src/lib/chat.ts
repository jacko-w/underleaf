// The research conversation (src-tauri/src/ai/chat.rs). Only `send` passes anything to the chosen
// tool, and only what a preview showed or the author typed. Kept in memory; closing the panel loses nothing.
import { Channel, invoke } from "@tauri-apps/api/core";
import { reactive } from "vue";
import { visibility } from "./exporting";
import { errorMessage } from "./ipc";
import type { Choice } from "./providers";

export type Target =
  | { kind: "source"; path: string; line: number }
  | { kind: "file"; folder: string; path: string; from: number; to: number };

export interface Cite { verified: boolean; target: Target | null }
export interface Segment { text: string; cite: Cite | null }

export type ChatEvent =
  | { type: "text"; text: string; model: string | null }
  | { type: "read"; label: string; refused: boolean; target: Target | null }
  | { type: "done"; segments: Segment[]; model: string; inputTokens: number; outputTokens: number }
  | { type: "failed"; message: string; ended: boolean };

export type Attachment =
  | { kind: "selection"; path: string; from: number; to: number }
  | { kind: "excerpt"; folder: string; path: string; from: number; to: number }
  | { kind: "thread"; id: string };

export interface Attached { label: string; value: Attachment }

export interface Preview {
  id: string;
  choice: Choice;
  instructions: string;
  input: string;
  sections: { id: string; title: string }[];
  folders: { id: string; name: string; files: string[] }[];
  estimatedTokens: number;
  withheld: number;
  /** Nothing but the typed question, to a conversation that already has the rest. */
  plain: boolean;
}

export interface Folder { id: string; name: string; path: string; files: number; available: boolean }
export interface Excerpt { path: string; from: number; to: number; total: number; lines: string[] }

/** What happened in an answer, in the order it happened. */
export type Row =
  | { kind: "text"; text: string; segments?: Segment[] }
  | { kind: "read"; label: string; refused: boolean; target: Target | null };

export interface Turn {
  question: string;
  rows: Row[];
  tokens: { input: number; output: number } | null;
  /** Why it stopped short. */
  failed: string | null;
  done: boolean;
}

export const checks = {
  "Trace a claim": "Trace this claim to the code and results that support it, and say what is missing: ",
  "Definitions and units": "Check that symbols, definitions and units are used consistently between the chosen sections and the code.",
  "Methods against code": "Compare the methods as described with what the code does. List every difference.",
  "Citations against supplied sources": "Check the cited statements against the sources in the approved folders. Say which you could not check.",
  "Reviewer requests": "For each request in the attached review thread, say what in the chosen sections and code already answers it and what evidence is missing.",
  "Alternative explanations": "What else could explain the main results, and what would rule each explanation out?",
};

export const start = (question: string): Turn =>
  ({ question, rows: [], tokens: null, failed: null, done: false });

/** Lays the finished answer, cut at its citations, back over the streamed text rows. */
function cite(rows: Row[], segments: Segment[]) {
  const queue = segments.map(s => ({ ...s }));
  for (const row of rows) {
    if (row.kind !== "text") continue;
    row.segments = [];
    let left = row.text.length;
    while (left > 0 && queue.length) {
      const next = queue[0]!;
      if (next.text.length <= left) {
        row.segments.push(queue.shift()!);
        left -= next.text.length;
      } else {
        row.segments.push({ text: next.text.slice(0, left), cite: next.cite });
        next.text = next.text.slice(left);
        left = 0;
      }
    }
  }
  if (queue.length) rows.push({ kind: "text", text: queue.map(s => s.text).join(""), segments: queue });
}

/** One event of the running answer. */
export function apply(turn: Turn, event: ChatEvent) {
  if (event.type === "text") {
    const last = turn.rows.at(-1);
    if (!event.text) return;
    if (last?.kind === "text") last.text += event.text;
    else turn.rows.push({ kind: "text", text: event.text });
  } else if (event.type === "read") {
    turn.rows.push({ kind: "read", label: event.label, refused: event.refused, target: event.target });
  } else if (event.type === "done") {
    cite(turn.rows, event.segments);
    turn.tokens = { input: event.inputTokens, output: event.outputTokens };
    turn.done = true;
  } else {
    turn.failed = event.message;
    turn.done = true;
  }
}

function empty() {
  return {
    question: "",
    turns: [] as Turn[],
    attachments: [] as Attached[],
    /** Approved folders the author ticked for this conversation. */
    folders: [] as string[],
    sections: [] as string[],
    preview: null as Preview | null,
    model: "",
    /** Why the conversation was closed. */
    ended: "",
    error: "",
    preparing: false,
    running: false,
  };
}

export const chat = reactive(empty());
// Events and answers of an earlier conversation are ignored.
let conversation = 0;
// A preview built before the last change is not shown.
let revision = 0;

/** A preview is only good for what it was built from. */
export function discardPreview() {
  revision++;
  chat.preview = null;
}

export function attach(label: string, value: Attachment) {
  chat.attachments.push({ label, value });
  discardPreview();
}

export function detach(index: number) {
  chat.attachments.splice(index, 1);
  discardPreview();
}

export async function visibleSections() {
  const outline = await visibility.outline("ai");
  return outline.sections.filter(s => s.state === "visible").map(s => s.id);
}

/** Builds the message. A follow-up that is only the typed question is sent at once. */
export async function prepare(choice: Choice, save: () => Promise<unknown>) {
  const question = chat.question.trim();
  if (!question || chat.preparing || chat.running) return;
  discardPreview();
  const built = revision, current = conversation;
  chat.preparing = true;
  chat.error = "";
  try {
    await save();
    // The saved selection as it is now; the backend never reads beyond it.
    chat.sections = await visibleSections();
    const preview = await invoke<Preview>("chat_prepare", {
      question,
      sections: [...chat.sections],
      attachments: chat.attachments.map(a => a.value),
      folders: [...chat.folders],
      choice: { ...choice },
    });
    if (built !== revision || current !== conversation || question !== chat.question.trim()) return;
    chat.preview = preview;
    // Only a click or ⌘Enter gets here, and there is nothing to show but what was typed.
    if (preview.plain && !chat.ended && chat.turns.length && preview.input === question) void send(choice);
  } catch (error) {
    if (current === conversation) chat.error = errorMessage(error);
  } finally {
    if (current === conversation) chat.preparing = false;
  }
}

/** `choice` is the one selected now: a preview made for another is refused. */
export async function send(choice: Choice) {
  const preview = chat.preview;
  if (!preview || chat.running) return;
  const current = conversation;
  // A conversation that was closed stays on screen until the next one starts.
  if (chat.ended) {
    chat.turns = [];
    chat.ended = "";
    chat.model = "";
  }
  const question = chat.question.trim();
  chat.turns.push(start(question));
  const turn = chat.turns[chat.turns.length - 1]!;
  chat.question = "";
  chat.attachments = [];
  chat.preview = null;
  chat.error = "";
  chat.running = true;
  const events = new Channel<ChatEvent>();
  events.onmessage = event => {
    if (current !== conversation) return;
    if (event.type === "text" && event.model) chat.model = event.model;
    // A closed conversation also speaks on the last turn's channel, after that turn is done.
    if (event.type === "failed" && event.ended) {
      chat.ended = event.message;
      // Not discardPreview: a preview being built now already follows the closing.
      chat.preview = null;
      chat.running = false;
      if (turn.done) return;
    }
    if (turn.done) return;
    apply(turn, event);
    if (turn.done) chat.running = false;
  };
  try {
    await invoke("chat_send", { id: preview.id, choice: { ...choice }, onEvent: events });
  } catch (error) {
    // Refused before anything was sent: give the question back.
    if (current !== conversation) return;
    if (!turn.done) {
      chat.turns.pop();
      chat.question ||= question;
      chat.error = errorMessage(error);
      chat.running = false;
    }
  }
}

export function stop() {
  void invoke("chat_stop");
}

/** Forgets the conversation here and kills its process. The typed question stays. */
export function newConversation() {
  conversation++;
  revision++;
  Object.assign(chat, { turns: [], preview: null, model: "", ended: "", error: "", preparing: false, running: false });
  void invoke("chat_reset").catch(() => undefined);
}

/** Another project: nothing typed or attached carries over. */
export function resetChat() {
  conversation++;
  revision++;
  Object.assign(chat, empty());
}

export const research = {
  folders: () => invoke<Folder[]>("chat_folders"),
  addFolder: () => invoke<Folder[]>("chat_add_folder"),
  removeFolder: (id: string) => invoke<Folder[]>("chat_remove_folder", { id }),
  files: (folder: string, contains: string) => invoke<{ path: string; size: number }[]>("chat_files", { folder, contains }),
  excerpt: (folder: string, path: string, from: number, to: number) =>
    invoke<Excerpt>("chat_excerpt", { folder, path, from, to }),
};
