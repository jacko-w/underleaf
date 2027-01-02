// The research conversation (src-tauri/src/ai/chat.rs). Only `send`, on the author's click, passes
// anything to the chosen tool, and only while the sources are the ones that were on screen. Kept in
// memory, so closing or replacing the panel loses nothing.
import { Channel, invoke } from "@tauri-apps/api/core";
import { reactive } from "vue";
import { visibility } from "./exporting";
import { errorMessage } from "./ipc";
import { sameChoice, type Choice } from "./providers";

export type Target =
  | { kind: "source"; path: string; line: number }
  | { kind: "file"; folder: string; path: string; from: number; to: number };

export interface Cite { verified: boolean; target: Target | null }
export interface Segment { text: string; cite: Cite | null }

export type ChatEvent =
  | { type: "text"; text: string; model: string | null }
  | { type: "read"; label: string; refused: boolean; target: Target | null }
  | { type: "done"; segments: Segment[] }
  | { type: "failed"; message: string; ended: boolean };

export type Attachment =
  | { kind: "selection"; path: string; from: number; to: number }
  | { kind: "excerpt"; folder: string; path: string; from: number; to: number }
  | { kind: "thread"; id: string };

export interface Attached { label: string; value: Attachment }

/** What is chosen, as it may be read now. */
export interface Sources {
  sections: { id: string; title: string; text: string }[];
  folders: { name: string; files: { path: string; size: number }[] }[];
  /** One per attachment, or null if it can no longer be read. */
  attached: (Record<string, unknown> | null)[];
  withheld: number;
}

export interface Preview {
  id: string;
  choice: Choice;
  input: string;
  sources: Sources;
  /** It starts a conversation. */
  fresh: boolean;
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
  /** Why it stopped short. */
  failed: string | null;
  done: boolean;
}

export const start = (question: string): Turn => ({ question, rows: [], failed: null, done: false });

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
    /** Approved folders the author ticked. */
    folders: [] as string[],
    /** The sections AI may read, as saved. */
    sections: [] as string[],
    /** The files with a section it could be given. */
    files: [] as string[],
    /** The sources on screen. A message is only sent while it would give exactly these. */
    shown: null as Sources | null,
    /** What the conversation was started with. */
    given: null as { choice: Choice; sources: string } | null,
    /** The sources are no longer the ones the author last chose from. */
    changed: false,
    /** The conversation can't be added to. */
    ended: false,
    error: "",
    preparing: false,
    running: false,
    /** The Sources step is showing. */
    choosing: false,
  };
}

export const chat = reactive(empty());
// Events and answers of an earlier conversation are ignored.
let conversation = 0;
// A message built before the last change is not sent.
let revision = 0;
// A slower, older look at the sources is not shown.
let looked = 0;
/** The selection `chat.shown` was read for. */
let shownFor = "";

const selection = () => JSON.stringify(
  [[...chat.sections].sort(), [...chat.folders].sort(), chat.attachments.map(a => a.value)]);

/** The names of what would go, and the attached text if it goes with this message. */
const names = (sources: Sources, attached: boolean) => JSON.stringify([
  sources.sections.map(s => s.title).sort(),
  sources.folders.map(f => [f.name, f.files.map(file => file.path)]),
  attached ? sources.attached : null,
]);
/** The same, with the sections' text: what must not differ between the screen and a click. */
const contents = (sources: Sources, attached: boolean) =>
  names(sources, attached) + JSON.stringify(sources.sections.map(s => s.text).sort());

/** The conversation was given something else than what is chosen now. */
export function startsNew(choice: Choice) {
  if (!chat.turns.length) return false;
  const given = chat.given;
  return chat.ended || !!given && (!sameChoice(given.choice, choice) || given.sources !== selection());
}

/** The sources or the model changed: nothing built before this goes out. */
export function touch() {
  revision++;
  chat.preparing = false;
  chat.changed = false;
  chat.error = "";
}

export function attach(label: string, value: Attachment) {
  chat.attachments.push({ label, value });
  touch();
}

export function detach(index: number) {
  chat.attachments.splice(index, 1);
  touch();
}

export function tick(folder: string, on: boolean) {
  if (chat.folders.includes(folder) === on) return;
  chat.folders = on ? [...chat.folders, folder] : chat.folders.filter(f => f !== folder);
  touch();
}

export function chooseSections(ids: string[]) {
  if (ids.join() === chat.sections.join()) return;
  chat.sections = ids;
  touch();
}

export async function visibleSections() {
  const outline = await visibility.outline("ai");
  chat.files = [...new Set(outline.sections.filter(s => !s.blocked).map(s => s.path))];
  return outline.sections.filter(s => s.state === "visible").map(s => s.id);
}

/** The author's one click that lets AI read every section of a file. Nothing is sent. */
export async function include(path: string, save: () => Promise<unknown>) {
  await save();
  const outline = await visibility.outline("ai");
  const ids = outline.sections.filter(s => s.state === "visible" || (s.path === path && !s.blocked)).map(s => s.id);
  await visibility.set("ai", ids, outline.revision);
  chooseSections(ids);
  await refresh();
}

/** Reads the chosen sources for the screen. Nothing is sent. */
export async function refresh() {
  const at = ++looked;
  try {
    const sections = await visibleSections();
    if (at !== looked) return;
    chat.sections = sections;
    const selected = selection();
    const shown = await invoke<Sources>("chat_sources", {
      sections: [...sections], attachments: chat.attachments.map(a => a.value), folders: [...chat.folders],
    });
    if (at !== looked) return;
    // The same choice, reading differently: the author has not seen this yet.
    if (chat.shown && shownFor === selected && names(chat.shown, true) !== names(shown, true)) chat.changed = true;
    chat.shown = shown;
    shownFor = selected;
  } catch (error) {
    if (at === looked) chat.error = errorMessage(error);
  }
}

/** One click on Send. `again` asks a question a second time and leaves the draft alone. */
export async function send(choice: Choice, save: () => Promise<unknown>, again?: string) {
  const question = (again ?? chat.question).trim();
  // What was on screen at the click.
  const seen = chat.shown;
  if (!question || !seen || chat.preparing || chat.running) return;
  const fresh = !chat.turns.length || !chat.given || startsNew(choice);
  const built = revision, current = conversation;
  const moved = () => built !== revision || current !== conversation;
  chat.preparing = true;
  chat.error = "";
  try {
    if (fresh && seen.attached.includes(null)) {
      throw new Error("Something attached can’t be shared. Check Sources.");
    }
    await save();
    // The saved selection as it is now; the backend never reads beyond it.
    const sections = await visibleSections();
    if (moved()) return;
    chat.sections = sections;
    const preview = await invoke<Preview>("chat_prepare", {
      question,
      sections: [...sections],
      // A conversation already has what was attached when it started.
      attachments: fresh ? chat.attachments.map(a => a.value) : [],
      folders: [...chat.folders],
      choice: { ...choice },
      fresh,
    });
    if (moved()) return;
    const differs = contents(preview.sources, fresh) !== contents(seen, fresh);
    // The conversation was closed while this was built.
    if (preview.fresh && !fresh) chat.ended = true;
    if (differs || preview.fresh !== fresh) {
      await refresh();
      chat.changed = differs;
      return;
    }
    chat.preparing = false;
    await deliver(preview, choice, question, again === undefined);
  } catch (error) {
    if (!moved()) chat.error = errorMessage(error);
  } finally {
    if (!moved()) chat.preparing = false;
  }
}

async function deliver(preview: Preview, choice: Choice, question: string, drafted: boolean) {
  const current = conversation;
  const before = { turns: chat.turns, given: chat.given, ended: chat.ended };
  if (preview.fresh) {
    chat.turns = [];
    chat.given = { choice: { ...choice }, sources: selection() };
  }
  chat.ended = chat.changed = false;
  chat.turns.push(start(question));
  const turn = chat.turns[chat.turns.length - 1]!;
  if (drafted && chat.question.trim() === question) chat.question = "";
  chat.running = true;
  const events = new Channel<ChatEvent>();
  events.onmessage = event => {
    if (current !== conversation) return;
    // A closed conversation also speaks on the last turn's channel, after that turn is done.
    if (event.type === "failed" && event.ended) {
      chat.ended = true;
      chat.running = false;
    }
    if (turn.done) return;
    apply(turn, event);
    if (!turn.done) return;
    chat.running = false;
    // The first message may never have arrived, so the next one gives everything again.
    if (turn.failed && preview.fresh) chat.given = null;
  };
  try {
    await invoke("chat_send", { id: preview.id, choice: { ...choice }, onEvent: events });
  } catch (error) {
    // Refused before anything was sent: put things back.
    if (current !== conversation || turn.done) return;
    Object.assign(chat, before);
    if (!preview.fresh) chat.turns.pop();
    if (drafted) chat.question ||= question;
    chat.running = false;
    chat.error = errorMessage(error);
  }
}

export function stop() {
  // Not sent yet: dropping it is enough.
  if (chat.preparing) touch();
  else void invoke("chat_stop");
}

/** Forgets the conversation here and kills its process. The draft and the sources stay. */
export function newConversation() {
  conversation++;
  revision++;
  Object.assign(chat, {
    turns: [], given: null, changed: false, ended: false, error: "", preparing: false, running: false,
  });
  void invoke("chat_reset").catch(() => undefined);
}

/** Another project: nothing typed or attached carries over. */
export function resetChat() {
  conversation++;
  revision++;
  looked++;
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
