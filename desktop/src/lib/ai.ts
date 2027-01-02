// Requests to the chosen AI tool, run by src-tauri/src/ai.rs. Only the two sends pass manuscript text on.
import { invoke } from "@tauri-apps/api/core";
import type { Choice } from "./providers";

/** Exactly what one click passes on, and to whom. */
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
  /** Those that were unsafe to apply. */
  discarded: number;
  model: string;
}

export const ai = {
  prepareGrammar: (sections: string[], choice: Choice) => invoke<Prepared>("grammar_prepare", { sections, choice }),
  /** `choice` is the one selected now: a request made for another is refused. */
  sendGrammar: (id: string, choice: Choice) => invoke<GrammarAnswer>("grammar_send", { id, choice }),
  cancelGrammar: () => invoke<void>("grammar_cancel"),
  /** Stops Verify paper, which lib/verify.ts sends. */
  cancel: () => invoke<void>("ai_cancel"),
};
