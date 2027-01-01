<script setup lang="ts">
// Ask's Sources step: everything the next message lets the tool read, by name and size.
import { computed, onMounted, reactive, ref } from "vue";
import { attach, chat, chooseSections, detach, research, tick, type Folder } from "../lib/chat";
import { errorMessage } from "../lib/ipc";
import { PROVIDERS } from "../lib/providers";
import { settings } from "../lib/settings";
import AttachmentPicker from "./AttachmentPicker.vue";
import Icon from "./Icon.vue";
import SectionPicker from "./SectionPicker.vue";

/** Why an attachment can't go, by its kind. */
const WHY = { selection: "Choose its section too", thread: "Its text isn’t chosen", excerpt: "Not available" };
const folders = ref<Folder[]>([]);
const picker = ref<InstanceType<typeof AttachmentPicker>>();
const tree = ref<InstanceType<typeof SectionPicker>>();
// The Back row's button is the panel's, and acts on the tree here.
defineExpose({ all: computed(() => tree.value?.all), toggleAll: () => tree.value?.toggleAll() });
const opened = reactive(new Set<string>());
const provider = computed(() => PROVIDERS[settings.aiChoice.research.provider]);
const sections = computed(() => new Map(chat.shown?.sections.map(s => [s.id, s.text])));

const size = (bytes: number) => bytes < 1024 ? `${bytes} B`
  : bytes < 1024 * 1024 ? `${Math.round(bytes / 1024)} KB` : `${(bytes / 1024 / 1024).toFixed(1)} MB`;
const bytes = (text: string) => new TextEncoder().encode(text).length;
const count = (n: number) => `${n} ${n === 1 ? "file" : "files"}`;
const files = (folder: Folder) => chat.shown?.folders.find(f => f.name === folder.name)?.files;

/** What an attachment puts in the message. */
const attached = computed(() => chat.attachments.map((item, i) => {
  const found = chat.shown?.attached[i] as { text?: string; selected_text?: string; comments?: string[] } | null | undefined;
  const text = found && [found.text ?? found.selected_text, ...found.comments ?? []].join("\n");
  return { ...item, text, gone: found === null };
}));

function flip(key: string) {
  if (!opened.delete(key)) opened.add(key);
}

async function attempt(work: () => Promise<void>) {
  try {
    await work();
  } catch (error) {
    chat.error = errorMessage(error);
  }
}

function addFolder() {
  return attempt(async () => {
    const known = new Set(folders.value.map(f => f.id));
    folders.value = await research.addFolder();
    for (const folder of folders.value) if (!known.has(folder.id) && folder.available) tick(folder.id, true);
  });
}

function removeFolder(id: string) {
  return attempt(async () => {
    folders.value = await research.removeFolder(id);
    tick(id, false);
    for (let i = chat.attachments.length - 1; i >= 0; i--) {
      const { value } = chat.attachments[i]!;
      if (value.kind === "excerpt" && value.folder === id) detach(i);
    }
    picker.value?.close();
  });
}

onMounted(() => void attempt(async () => { folders.value = await research.folders(); }));
</script>

<template>
  <div class="flex flex-col gap-4 px-1 text-[13px]">
    <p v-if="chat.error" role="alert" class="text-danger">{{ chat.error }}</p>

    <section aria-label="Manuscript">
      <h3 class="group">Manuscript</h3>
      <SectionPicker ref="tree" use="ai" tree @change="(_, ids) => chooseSections(ids)">
        <template #meta="{ row }">
          <span v-if="sections.has(row.id)" class="ml-auto shrink-0 pl-2 text-[12px] font-normal text-surface-muted">
            {{ size(bytes(sections.get(row.id)!)) }}
          </span>
        </template>
        <template #row="{ row }">
          <button v-if="sections.has(row.id)" class="sample" :class="{ open: opened.has(row.id) }"
            :aria-expanded="opened.has(row.id)" :aria-label="`Text of ${row.title}`" @click="flip(row.id)">
            <span class="text">{{ sections.get(row.id) }}</span>
          </button>
        </template>
      </SectionPicker>
      <p v-if="chat.shown?.withheld" class="mt-2 text-surface-muted">Some selected sections changed or are only partly included.</p>
    </section>

    <section v-if="folders.length" aria-label="Folders" class="flex flex-col gap-1">
      <h3 class="group">Folders</h3>
      <div v-for="folder in folders" :key="folder.id">
        <div class="flex items-center gap-2">
          <label class="flex min-w-0 flex-1 items-center gap-2 py-0.5" :title="folder.path">
            <input type="checkbox" :disabled="!folder.available" :checked="chat.folders.includes(folder.id)"
              @change="tick(folder.id, ($event.target as HTMLInputElement).checked)" />
            <span class="truncate font-semibold">{{ folder.name }}</span>
          </label>
          <span class="shrink-0 text-[12px] text-surface-muted">
            {{ !folder.available ? "Unavailable" : files(folder)
              ? `${count(files(folder)!.length)} · ${size(files(folder)!.reduce((sum, f) => sum + f.size, 0))}`
              : count(folder.files) }}
          </span>
          <button class="tool" :aria-label="`Remove folder ${folder.name}`" title="Remove folder" @click="removeFolder(folder.id)">
            <Icon name="close" :size="14" />
          </button>
        </div>
        <ul v-if="chat.folders.includes(folder.id) && files(folder)" :aria-label="`Files in ${folder.name}`"
          class="max-h-36 overflow-y-auto pl-[22px] text-[12px] text-surface-muted">
          <li v-for="file in files(folder)" :key="file.path" class="flex gap-2">
            <span class="min-w-0 flex-1 truncate" :title="file.path">{{ file.path }}</span>
            <span class="shrink-0">{{ size(file.size) }}</span>
          </li>
        </ul>
      </div>
    </section>

    <section v-if="attached.length" aria-label="Attached" class="flex flex-col gap-2">
      <h3 class="group">Attached</h3>
      <ul class="flex flex-col gap-2">
        <li v-for="(item, i) in attached" :key="i">
          <div class="flex items-center gap-2">
            <span class="min-w-0 flex-1 truncate font-semibold" :title="item.label">{{ item.label }}</span>
            <span v-if="item.gone" class="shrink-0 text-[12px] text-danger">{{ WHY[item.value.kind] }}</span>
            <span v-else-if="item.text != null" class="shrink-0 text-[12px] text-surface-muted">{{ size(bytes(item.text)) }}</span>
            <button class="tool" :aria-label="`Remove ${item.label}`" title="Remove" @click="detach(i)"><Icon name="close" :size="14" /></button>
          </div>
          <button v-if="item.text" class="sample" :class="{ open: opened.has(`a${i}`) }" :aria-expanded="opened.has(`a${i}`)"
            @click="flip(`a${i}`)"><span class="text">{{ item.text }}</span></button>
        </li>
      </ul>
    </section>

    <AttachmentPicker ref="picker" list :folders="folders" @attach="attach" @folder="id => tick(id, true)">
      <button type="button" class="add-row" @click="addFolder"><Icon name="create_new_folder" :size="16" />Add folder…</button>
    </AttachmentPicker>

    <p class="text-[12px] text-surface-muted">{{ provider.adds }} Images are not sent.</p>
  </div>
</template>

<style scoped>
.tool { display:grid; place-items:center; width:22px; height:22px; flex:none; border-radius:999px; }
.tool:hover { background:var(--surface-hover); }
.group {
  margin-bottom:4px; font-size:11px; font-weight:600; letter-spacing:.04em; text-transform:uppercase;
  color:var(--surface-muted);
}
.sample { display:block; width:100%; padding:1px 0 3px; text-align:left; font-size:12px; color:var(--surface-muted); }
.sample .text {
  display:-webkit-box; -webkit-box-orient:vertical; -webkit-line-clamp:2; overflow:hidden;
  white-space:pre-wrap; overflow-wrap:anywhere;
}
.sample.open .text { display:block; max-height:220px; overflow:auto; }
</style>
