// Editor preferences (Overleaf's Settings modal), persisted per machine.
import { reactive, ref, watch, watchEffect } from "vue";
import { savedChoices, type Choices } from "./providers";
import { readStored, writeStored } from "./storage";

export type OverallTheme = "dark" | "light" | "system";
export type EditorThemeId = "overleaf-dark" | "overleaf-light" | "textmate" | "solarized-dark" | "monokai";
export type Keybindings = "default" | "vim" | "emacs";
export type FontFamily = "geist" | "jetbrains" | "monaco" | "menlo" | "sf-mono" | "courier";
export type LineHeight = "compact" | "normal" | "wide";

export interface Settings {
  /** Schema version, used to migrate saved preferences. */
  version: number;
  liquidGlass: boolean;
  overallTheme: OverallTheme;
  editorTheme: EditorThemeId | "auto";
  fontSize: number;
  fontFamily: FontFamily;
  lineHeight: LineHeight;
  keybindings: Keybindings;
  lineWrapping: boolean;
  autoComplete: boolean;
  autoCloseBrackets: boolean;
  highlightActiveLine: boolean;
  /** System spell checker in the editor (it also flags LaTeX commands, hence off by default). */
  spellCheck: boolean;
  /** Which tool, model and effort each kind of AI request goes to. */
  aiChoice: Choices;
}

const SETTINGS_VERSION = 3;

const DEFAULTS: Settings = {
  version: SETTINGS_VERSION,
  liquidGlass: true,
  overallTheme: "dark",
  editorTheme: "auto",
  fontSize: 14,
  fontFamily: "geist",
  lineHeight: "normal",
  keybindings: "default",
  lineWrapping: true,
  autoComplete: true,
  autoCloseBrackets: true,
  highlightActiveLine: true,
  spellCheck: false,
  aiChoice: savedChoices({}),
};

export const FONT_FAMILIES: Record<FontFamily, { label: string; css: string }> = {
  geist: { label: "Geist Mono (local)", css: '"Geist Mono", "JetBrains Mono", Menlo, monospace' },
  jetbrains: { label: "JetBrains Mono", css: '"JetBrains Mono", Menlo, Monaco, monospace' },
  monaco: { label: "Monaco / Menlo", css: 'Monaco, Menlo, "Ubuntu Mono", Consolas, monospace' },
  menlo: { label: "Menlo", css: "Menlo, Monaco, Consolas, monospace" },
  "sf-mono": { label: "SF Mono", css: '"SF Mono", ui-monospace, Menlo, monospace' },
  courier: { label: "Courier", css: '"Courier New", Courier, monospace' },
};

export const LINE_HEIGHTS: Record<LineHeight, { label: string; value: number }> = {
  compact: { label: "Compact", value: 1.33 },
  normal: { label: "Normal", value: 1.6 },
  wide: { label: "Wide", value: 2 },
};

const KEY = "settings";

/** Editor font sizes offered in Settings and reachable from the View menu. */
export const FONT_SIZES = Array.from({ length: 20 }, (_, i) => i + 9);

function load(): Settings {
  try {
    const raw = readStored(KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as Partial<Settings> & { aiModel?: string };
      const { aiModel, ...saved } = { ...DEFAULTS, ...parsed };
      saved.aiChoice = savedChoices({ aiChoice: parsed.aiChoice, aiModel });
      // v2: JetBrains Mono became the default code font.
      if ((parsed.version ?? 1) < 2) saved.fontFamily = "jetbrains";
      saved.version = SETTINGS_VERSION;
      return saved;
    }
  } catch {
    /* storage unavailable: fall back to defaults */
  }
  return { ...DEFAULTS, aiChoice: savedChoices({}) };
}

export const settings = reactive<Settings>(load());

watch(
  settings,
  (value) => {
    try {
      writeStored(KEY, JSON.stringify(value));
    } catch {
      /* ignore */
    }
  },
  { deep: true },
);

const systemDark = window.matchMedia("(prefers-color-scheme: dark)");
const systemDarkActive = ref(systemDark.matches);

export function isDarkUi(): boolean {
  return settings.overallTheme === "system" ? systemDarkActive.value : settings.overallTheme === "dark";
}

export function effectiveEditorTheme(): EditorThemeId {
  if (settings.editorTheme !== "auto") return settings.editorTheme;
  return isDarkUi() ? "overleaf-dark" : "overleaf-light";
}

/** Keeps the `dark` class on <html> in sync with the overall theme. */
export function applyUiTheme() {
  systemDark.addEventListener("change", event => { systemDarkActive.value = event.matches; });
  watchEffect(() => { document.documentElement.classList.toggle("dark", isDarkUi()); });
}
