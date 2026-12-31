// Requests to the chosen AI tool, run by src-tauri/src/ai.rs. Only `ai.send` passes manuscript text on.
import { invoke } from "@tauri-apps/api/core";
import type { Choice } from "./providers";

/** Exactly what one click on Send passes on, and to whom. */
export interface Prepared {
  id: string;
  choice: Choice;
  instructions: string;
  input: string;
  estimatedTokens: number;
  withheld: number;
}

export interface Usage { inputTokens: number; outputTokens: number }

/** A correction of one stretch of a file, with the source on either side of it. */
export interface Suggestion {
  id: number;
  path: string;
  from: number;
  to: number;
  original: string;
  replacement: string;
  reason: string;
  before: string;
  after: string;
}

export interface GrammarAnswer extends Usage {
  suggestions: Suggestion[];
  discarded: number;
  model: string;
}

export const ai = {
  prepareGrammar: (sections: string[], choice: Choice) => invoke<Prepared>("grammar_prepare", { sections, choice }),
  /** `choice` is the one selected now: a preview made for another is refused. */
  send: (id: string, choice: Choice) => invoke<GrammarAnswer>("ai_send", { id, choice }),
  cancel: () => invoke<void>("ai_cancel"),
};
