<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { nativeGlassActive } from "../lib/nativeGlass";
import { ENGINE_LABELS } from "../lib/ipc";
import { EDITOR_THEMES } from "../lib/editor";
import { FONT_FAMILIES, FONT_SIZES, LINE_HEIGHTS, settings } from "../lib/settings";
import { allFiles, notify, state } from "../lib/store";
import Btn from "./Btn.vue";
import Icon from "./Icon.vue";
import Panel from "./Panel.vue";
import ProviderSettings from "./ProviderSettings.vue";
import SettingRow from "./SettingRow.vue";
import Toggle from "./Toggle.vue";

const allTabs = [
  { id: "editor", label: "Editor", icon: "code", needsProject: false },
  { id: "compiler", label: "Compiler", icon: "build", needsProject: true },
  { id: "appearance", label: "Appearance", icon: "palette", needsProject: false },
  { id: "shortcuts", label: "Keyboard shortcuts", icon: "keyboard", needsProject: false },
  { id: "ai", label: "AI providers", icon: "chat", needsProject: false },
  { id: "agent", label: "AI agent (MCP)", icon: "smart_toy", needsProject: true },
] as const;
// Compiler and agent settings belong to a project: hidden on the dashboard.
const tabs = computed(() => allTabs.filter((t) => !t.needsProject || state.info));
if (!state.info && allTabs.find((t) => t.id === state.ui.settingsTab)?.needsProject) state.ui.settingsTab = "editor";

const section = computed(() => tabs.value.find(t => t.id === state.ui.settingsTab));
const page = ref<HTMLElement>();
// Going back returns to the row that was chosen.
watch(section, (now, previous) => {
  if (previous && !now) page.value?.querySelector<HTMLElement>('[data-tab="' + previous.id + '"]')?.focus();
}, { flush: "post" });

const isMac = navigator.platform.toLowerCase().includes("mac");
const key = (k: string) => (isMac ? k : k.replace(/⌘/g, "Ctrl+").replace(/⇧/g, "Shift+").replace(/⌥/g, "Alt+"));
const SHORTCUTS: { group: string; items: [string, string][] }[] = [
  {
    group: "Compile",
    items: [["Recompile", "⌘↵"], ["Save and recompile", "⌘S"], ["Recompile from scratch", "⇧⌘↵"], ["Go to location in PDF", "⌥⌘→"], ["Go to location in code", "⌥⌘←  ·  double-click the PDF"]],
  },
  {
    group: "Editing",
    items: [["Open review at cursor", "⌥Enter"], ["Bold / Italic", "⌘B / ⌘I"], ["Toggle comment", "⌘/"], ["Find / Find and replace", "⌘F / ⌥⌘F"], ["Find in project / in the PDF", "⇧⌘F / ⌘F in the PDF"], ["Go to line", "⌘L"], ["Autocomplete", "⌃Space"], ["Insert section / subsection", "⌥⌘1 / ⌥⌘2"], ["Insert equation", "⌥⌘E"], ["Insert link", "⌘K"]],
  },
  {
    group: "Files and view",
    items: [["New file / New folder", "⌘N / ⌥⌘N"], ["Upload files", "⌘U"], ["Sync with Overleaf", "⇧⌘S"], ["Download PDF", "⇧⌘D"], ["Show project in Finder", "⌥⌘R"], ["Editor & PDF / Editor / PDF", "⌘1 / ⌘2 / ⌘3"], ["File tree / Outline / Logs", "⌥⌘B / ⇧⌘O / ⇧⌘L"], ["Editor font size", "⌘= / ⌘- / ⌘0"]],
  },
  {
    group: "Projects",
    items: [["New project", "⇧⌘N"], ["Open folder", "⌘O"], ["All projects", "⇧⌘P"], ["Close project", "⇧⌘W"], ["Settings", "⌘,"]],
  },
];

const KEYBINDINGS = [["default", "Standard"], ["vim", "Vim"], ["emacs", "Emacs"]] as const;
const THEMES = [["light", "Light"], ["dark", "Dark"], ["system", "System"]] as const;

const texFiles = computed(() => allFiles(state.tree).filter((p) => p.endsWith(".tex")));

const mcpJson = computed(() => {
  const [command, ...args] = state.info?.mcpCommand ?? ["texcraft-core", "--mcp"];
  return JSON.stringify({ mcpServers: { underleaf: { command, args } } }, null, 2);
});
const claudeCommand = computed(() => {
  const cmd = state.info?.mcpCommand ?? [];
  return `claude mcp add underleaf -- ${cmd.map((c) => (/\s/.test(c) ? `"${c}"` : c)).join(" ")}`;
});

async function copy(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    notify("Copied to clipboard", "success");
  } catch {
    notify("Could not copy to clipboard", "error");
  }
}
</script>

<template>
  <Panel title="Settings" width="29rem" :back="section?.label" @back="state.ui.settingsTab = 'index'">
    <div ref="page">
      <nav v-if="!section" aria-label="Settings">
        <button v-for="t in tabs" :key="t.id" :data-tab="t.id" class="list-row" @click="state.ui.settingsTab = t.id">
          <Icon :name="t.icon" :size="18" class="text-surface-muted" />
          <span class="flex-1">{{ t.label }}</span>
          <Icon name="chevron_right" :size="16" class="text-surface-muted" />
        </button>
      </nav>

      <template v-else-if="section.id === 'editor'">
        <SettingRow label="Auto-complete"><Toggle v-model="settings.autoComplete" /></SettingRow>
        <SettingRow label="Auto-close brackets"><Toggle v-model="settings.autoCloseBrackets" /></SettingRow>
        <SettingRow label="Wrap long lines"><Toggle v-model="settings.lineWrapping" /></SettingRow>
        <SettingRow label="Highlight current line"><Toggle v-model="settings.highlightActiveLine" /></SettingRow>
        <SettingRow label="Spell check" hint="Also underlines LaTeX commands"><Toggle v-model="settings.spellCheck" /></SettingRow>
        <div role="radiogroup" aria-labelledby="keybindings-label">
          <h3 id="keybindings-label" class="group-label">Keybindings</h3>
          <label v-for="[id, label] in KEYBINDINGS" :key="id" class="list-row choice">
            <input v-model="settings.keybindings" type="radio" name="keybindings" :value="id" class="sr-only" />
            <span class="flex-1">{{ label }}</span>
            <Icon v-if="settings.keybindings === id" name="check" :size="17" />
          </label>
        </div>
      </template>

      <template v-else-if="section.id === 'compiler'">
        <SettingRow label="Compiler">
          <select v-model="state.engine" class="select">
            <option v-for="e in state.engines" :key="e.engine" :value="e.engine" :disabled="!e.installed">
              {{ ENGINE_LABELS[e.engine] }}{{ e.installed ? "" : " (not installed)" }}
            </option>
          </select>
        </SettingRow>
        <SettingRow label="Main document">
          <select v-model="state.mainDocument" class="select">
            <option v-for="f in texFiles" :key="f" :value="f">{{ f }}</option>
          </select>
        </SettingRow>
        <SettingRow label="Auto compile" hint="After you stop typing"><Toggle v-model="state.autoCompile" /></SettingRow>
        <SettingRow label="Draft mode" hint="Images become placeholders"><Toggle v-model="state.draft" /></SettingRow>
        <SettingRow label="Stop on first error"><Toggle v-model="state.stopOnFirstError" /></SettingRow>
        <details>
          <summary class="group-label cursor-pointer">Detected on this Mac</summary>
          <dl class="text-[12.5px]">
            <div v-for="e in state.engines" :key="e.engine" class="flex gap-3 px-2.5 py-1">
              <dt class="w-20 shrink-0">{{ e.engine }}</dt>
              <dd class="min-w-0 truncate text-surface-muted" :title="e.path ?? undefined">{{ e.path ?? "Not found" }}</dd>
            </div>
            <div class="flex gap-3 px-2.5 py-1">
              <dt class="w-20 shrink-0">SyncTeX</dt>
              <dd class="text-surface-muted">{{ state.synctexAvailable ? "Found" : "Not found. It comes with TeX Live." }}</dd>
            </div>
          </dl>
        </details>
      </template>

      <template v-else-if="section.id === 'appearance'">
        <div role="radiogroup" aria-labelledby="theme-label">
          <h3 id="theme-label" class="group-label">Theme</h3>
          <label v-for="[id, label] in THEMES" :key="id" class="list-row choice">
            <input v-model="settings.overallTheme" type="radio" name="theme" :value="id" class="sr-only" />
            <span class="flex-1">{{ label }}</span>
            <Icon v-if="settings.overallTheme === id" name="check" :size="17" />
          </label>
        </div>
        <h3 class="group-label">Text</h3>
        <SettingRow label="Editor theme">
          <select v-model="settings.editorTheme" class="select">
            <option value="auto">Match theme</option>
            <option v-for="t in EDITOR_THEMES" :key="t.id" :value="t.id">{{ t.label }}</option>
          </select>
        </SettingRow>
        <SettingRow label="Font size">
          <select v-model.number="settings.fontSize" class="select">
            <option v-for="s in FONT_SIZES" :key="s" :value="s">{{ s }}px</option>
          </select>
        </SettingRow>
        <SettingRow label="Font family">
          <select v-model="settings.fontFamily" class="select">
            <option v-for="(f, id) in FONT_FAMILIES" :key="id" :value="id">{{ f.label }}</option>
          </select>
        </SettingRow>
        <SettingRow label="Line height">
          <select v-model="settings.lineHeight" class="select">
            <option v-for="(l, id) in LINE_HEIGHTS" :key="id" :value="id">{{ l.label }}</option>
          </select>
        </SettingRow>
        <h3 class="group-label">Window</h3>
        <SettingRow label="Liquid Glass" :hint="nativeGlassActive ? undefined : 'Needs Layers and macOS 26'">
          <Toggle v-model="settings.liquidGlass" aria-label="Liquid Glass" />
        </SettingRow>
      </template>

      <template v-else-if="section.id === 'shortcuts'">
        <section v-for="g in SHORTCUTS" :key="g.group" :aria-label="g.group">
          <h3 class="group-label">{{ g.group }}</h3>
          <dl>
            <div v-for="[label, keys] in g.items" :key="label" class="flex items-baseline justify-between gap-3 px-2.5 py-1.5 text-[13.5px]">
              <dt class="min-w-0">{{ label }}</dt>
              <dd class="max-w-[55%] text-right text-[12px] text-surface-muted">{{ key(keys) }}</dd>
            </div>
          </dl>
        </section>
      </template>

      <ProviderSettings v-else-if="section.id === 'ai'" />

      <template v-else>
        <p class="short-note">Let an AI agent compile, read and edit this project.</p>
        <div v-for="[label, action, text] in [['Claude Code', 'Copy command', claudeCommand], ['Other agents', 'Copy .mcp.json', mcpJson]]"
          :key="label" class="list-row justify-between">
          <span>{{ label }}</span>
          <Btn @click="copy(text)">{{ action }}</Btn>
        </div>
      </template>
    </div>
  </Panel>
</template>

<style scoped>
.select { min-width:0; max-width:11rem; font-size:13px; text-overflow:ellipsis; }
.choice:has(input:checked) { color:var(--action-ink); font-weight:600; }
.choice:has(input:focus-visible) { outline:2px solid var(--focus); outline-offset:-2px; }
</style>
