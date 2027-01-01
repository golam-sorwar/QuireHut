<script setup lang="ts">
import { computed, inject, onBeforeUnmount, ref, watch } from 'vue';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { folderControls } from '@/lib/system-care/review';
import { call } from '@/lib/bridge';
import { openTool } from '@/lib/store';
import { bytes, exact, plural } from '@/lib/format';
import { blockIcon } from '@/lib/system-care/storage/drive';
import TidyTransfer from './TidyTransfer.vue';
import CareIcon from '../CareIcon.vue';

const props = defineProps<{ context: SystemCareContext; shrink?: boolean }>();
const emit = defineEmits<{ selected: [number] }>();
const controls = inject(folderControls, null);
const kinds = ['All', 'Downloads', 'Installers', 'Pictures', 'Movies'] as const;
const kind = ref<(typeof kinds)[number]>('All');
const search = ref('');
const sort = ref('disk');
const selected = ref<number[]>([]);
const transferring = ref(false);
const message = ref('');
const pending = ref(false);
const reduction = ref(25);
const locked = computed(() => pending.value || props.context.busy || !props.context.visible);
function compressor(name: string) {
  if (/\.pdf$/i.test(name)) return 'compress-pdf';
  if (/\.(png|jpe?g|webp|avif|gif|bmp|tiff?)$/i.test(name)) return 'compress-image';
  if (/\.(mp4|mov|avi|mkv|webm|m4v|mpg|mpeg)$/i.test(name)) return 'convert-video';
  return '';
}
const files = computed(() =>
  (controls?.drive?.rows ?? [])
    .flatMap((row) => (row.largest ?? []).map((file) => ({ ...file, folder: row.name })))
    .map((file, id) => ({ ...file, id, disk: file.allocated ?? file.logical, tool: compressor(file.name) }))
    .filter((file) => !props.shrink || file.tool),
);
const chosen = computed(() => files.value.filter((file) => selected.value.includes(file.id)));
const total = computed(() => chosen.value.reduce((sum, file) => sum + file.disk, 0));
const logical = computed(() => chosen.value.reduce((sum, file) => sum + file.logical, 0));
const tool = computed(() => (chosen.value.every((file) => file.tool === chosen.value[0]?.tool) ? chosen.value[0]?.tool : ''));
const shown = computed(() =>
  files.value
    .filter((file) => {
      if (!file.name.toLocaleLowerCase().includes(search.value.trim().toLocaleLowerCase())) return false;
      if (kind.value === 'Downloads') return file.folder === 'Downloads';
      if (kind.value === 'Installers') return /\.(dmg|pkg|msi|msix|deb|rpm|appinstaller|appimage)$/i.test(file.name);
      if (kind.value === 'Pictures') return file.tool === 'compress-image';
      if (kind.value === 'Movies') return file.tool === 'convert-video';
      return true;
    })
    .sort((a, b) =>
      sort.value === 'name' ? a.name.localeCompare(b.name) : sort.value === 'size' ? b.logical - a.logical : b.disk - a.disk,
    ),
);
let version = 0;
function reset() {
  version++;
  selected.value = [];
  message.value = '';
  transferring.value = false;
  pending.value = false;
  emit('selected', 0);
}
watch(() => props.context.tabId, reset, { flush: 'sync' });
// A new reading numbers the files again and gives them new tokens. What was chosen stays chosen if it is there.
watch(
  files,
  (next, previous) => {
    const key = (file: { folder: string; name: string; logical: number }) =>
      JSON.stringify([file.folder, file.name, file.logical]);
    const kept = new Set(previous.filter((file) => selected.value.includes(file.id)).map(key));
    version++;
    pending.value = false;
    selected.value = next.filter((file) => kept.has(key(file))).map((file) => file.id);
  },
  { flush: 'sync' },
);
watch(selected, () => {
  message.value = '';
  transferring.value = false;
  emit('selected', total.value);
});
onBeforeUnmount(() => {
  version++;
});
const folderAccess = computed(() => chosen.value.length > 0 && chosen.value.every((f) => !!f.selection));

// A fresh folder grant and the earlier file identities are both required.
// Compare the chosen names and sizes as a guard against accidentally picking different files.
async function useChosen(shrink: boolean) {
  if (locked.value || !chosen.value.length || (shrink ? !tool.value : chosen.value.length !== 1)) return;
  const ticket = version;
  pending.value = true;
  message.value = '';
  let handles: string[] = [];
  try {
    const picked = folderAccess.value
      ? await call('careSelectedFiles', { tokens: chosen.value.map((f) => f.selection!) })
      : await call(
          'pickFiles',
          shrink ? { many: true, kinds: ['pdf', 'image', 'media'] } : { many: false, kinds: [], any: true },
        );
    handles = picked.map((f) => f.handle).filter(Boolean);
    if (ticket !== version || !picked.length) return;
    // Another tab is in front now. Opening a tool would take the person away from it.
    if (!props.context.visible) {
      message.value = 'Your files are still chosen. Try again.';
      return;
    }
    const remaining = [...chosen.value];
    for (const file of picked) {
      const index = remaining.findIndex((f) => f.name === file.name && f.logical === file.bytes);
      if (!file.handle || file.error || index < 0) {
        message.value = 'Choose the same files by name and size.';
        return;
      }
      remaining.splice(index, 1);
    }
    if (remaining.length) {
      message.value = 'Choose all selected files.';
      return;
    }
    if (!shrink) {
      await call('revealFile', { handle: picked[0]!.handle });
      return;
    }
    if (tool.value) {
      openTool(tool.value, picked);
      handles = [];
    }
  } catch {
    if (ticket === version) message.value = 'Could not open that selection. Check that the files are still available.';
  } finally {
    if (handles.length) await call('forget', { handles }).catch(() => undefined);
    if (ticket === version) pending.value = false;
  }
}
</script>
<template>
  <div class="large-files">
    <template v-if="!controls?.personal && !controls?.libraries">
      <p>Allow folder sizes in Always leave to find large files. Contents stay closed.</p>
    </template>
    <template v-else>
      <div class="tools">
        <input type="search" v-model="search" aria-label="Search large files" placeholder="Search files" />
        <select v-model="sort" aria-label="Sort large files">
          <option value="disk">On disk</option>
          <option value="size">File size</option>
          <option value="name">Name</option>
        </select>
        <span>{{ plural(shown.length, 'file') }} shown</span>
      </div>
      <details>
        <summary>Detailed</summary>
        <div class="tools">
          <button v-for="name in kinds" :key="name" :aria-pressed="kind === name" @click="kind = name">{{ name }}</button>
        </div>
        <p>Up to 24 large files per included folder. Other files may be unlisted.</p>
      </details>
      <p v-if="kind === 'Installers'">The file name cannot tell us whether the app was installed.</p>
      <p v-if="!shown.length">No matching names in this reading.</p>
      <div v-else class="list">
        <label v-for="file in shown" :key="file.id">
          <input v-model="selected" type="checkbox" :value="file.id" :disabled="locked" :aria-label="'Select ' + file.name" />
          <CareIcon :name="blockIcon(file.name)" />
          <span
            ><bdi :title="file.name">{{ file.name }}</bdi
            ><small>{{ file.folder }}</small></span
          >
          <span :title="exact(file.logical) + ' file size'"
            >{{ bytes(file.disk) }}<small v-if="file.allocated !== undefined">on disk</small></span
          >
        </label>
      </div>
      <template v-if="chosen.length">
        <p>{{ plural(chosen.length, 'file') }} selected · {{ bytes(total) }} on disk</p>
        <label v-if="tool" class="scenario"
          >If {{ reduction }}% smaller
          <input v-model.number="reduction" type="range" min="5" max="90" step="5" aria-label="Example size reduction" />
          <span>{{ bytes(Math.round(logical * (1 - reduction / 100))) }} copy target</span>
        </label>
        <p>
          {{
            folderAccess
              ? 'Choose the folder containing the selected files once. Work with one folder at a time.'
              : 'Confirm the same files in the system picker.'
          }}
          Originals stay in place.
        </p>
        <div class="tools">
          <button v-if="tool" class="primary" :disabled="locked" @click="useChosen(true)">Make smaller</button>
          <button v-if="chosen.length === 1" :disabled="locked" @click="useChosen(false)">Show in folder</button>
          <button v-if="!shrink" :disabled="locked" @click="transferring = !transferring">Copy to another drive</button>
          <button :disabled="locked" @click="reset">Clear</button>
        </div>
        <p v-if="message" role="status">{{ message }}</p>
        <TidyTransfer v-if="transferring" :context="context" :expected="{ files: chosen.length, bytes: logical }" />
      </template>
    </template>
  </div>
</template>
<style scoped>
.large-files {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 10px;
  width: 100%;
}
.tools,
.scenario,
label {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}
.tools,
.scenario {
  flex-wrap: wrap;
}
p {
  margin: 0;
  color: inherit;
}
button,
input[type='search'],
select {
  color: white;
  min-width: 0;
  max-width: 100%;
  border: 1px solid #ffffff85;
  background: #03203366;
  border-radius: 12px;
  padding: 8px 11px;
  font: inherit;
}
input[type='search'] {
  flex: 1;
  min-width: min(100%, 150px);
}
input::placeholder {
  color: #dcf7ff;
}
option {
  background: #032033;
}
button:hover:not(:disabled),
label:hover {
  background: #ffffff1a;
}
button.primary,
button[aria-pressed='true'] {
  background: white;
  color: #043853;
}
button:disabled {
  opacity: 0.55;
}
details summary {
  cursor: pointer;
}
details .tools {
  margin-block: 8px;
}
.list {
  overflow: auto;
  max-height: clamp(150px, 30vh, 430px);
}
.list label {
  border-bottom: 1px solid #ffffff30;
  padding: 7px;
}
input[type='checkbox'] {
  width: 20px;
  height: 20px;
  flex: none;
  accent-color: #7dffc0;
}
label span {
  min-width: 0;
}
label span:last-child {
  margin-left: auto;
  flex: none;
}
bdi {
  display: block;
  text-overflow: ellipsis;
  overflow: hidden;
  white-space: nowrap;
}
small {
  display: block;
  color: #ceffff;
}
.care-object {
  width: 48px;
}
</style>
