// The author's own installed AI command-line tools (src-tauri/src/ai/providers.rs), what each
// reports, and which of them, with which model and effort, is asked. Nothing here sends text.
import { invoke } from "@tauri-apps/api/core";
import { reactive } from "vue";
import { errorMessage } from "./ipc";

export const PROVIDERS = {
  claude: {
    tool: "Claude Code",
    name: "Claude",
    adds: "Claude Code also adds the date, your account email and a temporary folder name.",
  },
  codex: { tool: "Codex", name: "Codex", adds: "Codex also adds its own short instructions." },
  antigravity: { tool: "Antigravity", name: "Antigravity", adds: "Antigravity also adds its own short instructions." },
} as const;
export type ProviderId = keyof typeof PROVIDERS;

export const EFFORTS = { low: "Low", medium: "Medium", high: "High", xhigh: "Extra high", max: "Max" } as const;
export type Effort = keyof typeof EFFORTS;

/** Without an effort the model's own default is used. */
export interface Choice { provider: ProviderId; model: string; effort: Effort | null }
export interface ModelInfo { id: string; name: string; efforts: Effort[]; problem: string | null }
export interface UsageLimit { label: string; used: number; resetsAt: number | null }

export interface ProviderInfo {
  provider: ProviderId;
  installed: boolean;
  version: string | null;
  signedIn: boolean;
  plan: string | null;
  limits: UsageLimit[];
  models: ModelInfo[];
  /** Whether it can hold a research conversation. */
  chat: boolean;
  /** Why nothing can be sent to it. */
  problem: string | null;
}

/** Where a choice is made and remembered. */
export type Place = "grammar" | "verify" | "research";
export type Choices = Record<Place, Choice>;

const PLACES: Place[] = ["grammar", "verify", "research"];
export const CHAT_ONLY_ELSEWHERE = "Grammar and Verify only";

function isChoice(value: unknown): value is Choice {
  const choice = value as Partial<Choice> | null;
  return !!choice && typeof choice === "object" && Object.hasOwn(PROVIDERS, choice.provider ?? "")
    && typeof choice.model === "string" && (choice.effort === null || Object.hasOwn(EFFORTS, choice.effort ?? ""));
}

/** The saved choices. An older version only remembered a Claude model. */
export function savedChoices(saved: { aiChoice?: unknown; aiModel?: unknown }): Choices {
  const model = typeof saved.aiModel === "string" ? saved.aiModel : "sonnet";
  const stored = (saved.aiChoice ?? {}) as Partial<Record<Place, unknown>>;
  return Object.fromEntries(PLACES.map(place => {
    const choice = stored[place];
    return [place, isChoice(choice) ? { ...choice } : { provider: "claude", model, effort: null }];
  })) as Choices;
}

export const sameChoice = (a: Choice, b: Choice) =>
  a.provider === b.provider && a.model === b.model && a.effort === b.effort;

/** Why nothing can be sent with a choice, or "". A choice is never replaced by another. */
export function choiceProblem(list: ProviderInfo[], choice: Choice, place: Place): string {
  const info = list.find(p => p.provider === choice.provider);
  if (!info?.installed) return `${PROVIDERS[choice.provider].tool} is not installed. Choose again.`;
  if (place === "research" && !info.chat) return `${PROVIDERS[choice.provider].name}: ${CHAT_ONLY_ELSEWHERE}.`;
  if (info.problem) return info.problem;
  const model = info.models.find(m => m.id === choice.model);
  if (!model) return "That model is no longer offered. Choose again.";
  if (choice.effort && !model.efforts.includes(choice.effort)) return "That effort is no longer offered. Choose again.";
  return model.problem ?? "";
}

/** Such as `Codex · GPT-6 Sol · Medium`. */
export function choiceLabel(list: ProviderInfo[] | undefined, choice: Choice): string {
  const model = list?.find(p => p.provider === choice.provider)?.models.find(m => m.id === choice.model);
  return [PROVIDERS[choice.provider].name, model?.name ?? choice.model, choice.effort && EFFORTS[choice.effort]]
    .filter(Boolean).join(" · ");
}

/** The author picked a model. The effort stays if that model has it, and is otherwise its default. */
export function withModel(choice: Choice, provider: ProviderId, model: ModelInfo): Choice {
  const effort = choice.effort && model.efforts.includes(choice.effort) ? choice.effort : null;
  return { provider, model: model.id, effort };
}

export const providers = reactive({
  /** Undefined until the first check. */
  list: undefined as ProviderInfo[] | undefined,
  loading: false,
  error: "",
  signingIn: null as ProviderId | null,
  signInError: "",
});

let loading: Promise<void> | undefined;

/** Checks once, and again only when asked to. No prompt is sent. */
export function loadProviders(again = false): Promise<void> {
  if (loading) return loading;
  if (providers.list && !again) return Promise.resolve();
  providers.loading = true;
  providers.error = "";
  loading = invoke<ProviderInfo[]>("ai_providers")
    .then(list => { providers.list = list; })
    .catch(error => { providers.error = errorMessage(error); })
    .finally(() => {
      providers.loading = false;
      loading = undefined;
    });
  return loading;
}

/** Opens the tool's own sign-in in the browser and waits for it. */
export async function signIn(provider: ProviderId) {
  if (providers.signingIn) return;
  providers.signingIn = provider;
  providers.signInError = "";
  try {
    await invoke("ai_sign_in", { provider });
  } catch (error) {
    const message = errorMessage(error);
    if (message !== "Stopped.") providers.signInError = message;
  } finally {
    providers.signingIn = null;
  }
  await loadProviders(true);
}

export const cancelSignIn = () => invoke<void>("ai_sign_in_cancel");

export async function signOut(provider: ProviderId) {
  providers.signInError = "";
  try {
    await invoke("ai_sign_out", { provider });
  } catch (error) {
    providers.signInError = errorMessage(error);
  }
  await loadProviders(true);
}

export const providerPage = (provider: ProviderId) => invoke<void>("ai_provider_page", { provider });
