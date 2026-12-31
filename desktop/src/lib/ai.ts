// Claude Code, run by src-tauri/src/ai.rs. Only `ai.send` passes manuscript text to it.
import { invoke } from "@tauri-apps/api/core";

export const MODELS = { sonnet: "Sonnet", opus: "Opus", haiku: "Haiku" } as const;
export type Model = keyof typeof MODELS;

export interface UsageWindow { used: number; resetsAt: string | null }

export interface AiStatus {
  found: boolean;
  version: string | null;
  signedIn: boolean;
  plan: string | null;
  fiveHour: UsageWindow | null;
  sevenDay: UsageWindow | null;
  /** Why nothing can be sent. */
  problem: string | null;
}

/** Exactly what one click on Send passes to Claude Code. */
export interface Prepared {
  id: string;
  model: Model;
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
  status: () => invoke<AiStatus>("ai_status"),
  prepareGrammar: (sections: string[], model: Model) => invoke<Prepared>("grammar_prepare", { sections, model }),
  send: (id: string) => invoke<GrammarAnswer>("ai_send", { id }),
  cancel: () => invoke<void>("ai_cancel"),
};
