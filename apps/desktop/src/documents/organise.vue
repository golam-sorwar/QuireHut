<script setup lang="ts">
import { computed, nextTick, ref } from 'vue';
import type { HistoryItem } from '@/bindings/HistoryItem';
import type { OpenedFile } from '@/bindings/OpenedFile';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { call } from '@/lib/bridge';
import { notify, refreshHistory, reopen, report, tabs } from '@/lib/store';

const props = defineProps<{ item: HistoryItem }>();
const panel = ref<'actions' | 'name' | null>(null);
const stem = ref(''),
  suggestion = ref(''),
  error = ref(''),
  busy = ref(false);
const ending = computed(() => props.item.name.slice(props.item.name.lastIndexOf('.')));
const input = ref<HTMLInputElement>();

function close() {
  if (!busy.value) panel.value = null;
}
function reset() {
  suggestion.value = '';
  error.value = '';
}
function edit() {
  reset();
  stem.value = props.item.name.slice(0, -ending.value.length);
  panel.value = 'name';
  void nextTick(() => {
    input.value?.select();
    input.value?.focus();
  });
}
function suggest() {
  stem.value = suggestion.value.slice(0, -ending.value.length);
  reset();
  input.value?.focus();
}
async function check(file: OpenedFile, name: string) {
  const [result] = await call('previewRename', {
    handles: [file.handle],
    rules: [{ kind: 'mapping', pairs: { [file.name]: name } }],
  });
  return result;
}
async function rename() {
  const file = props.item.file;
  if (!file || busy.value) return;
  const typed = stem.value.trim();
  const base = typed.toLowerCase().endsWith(ending.value.toLowerCase()) ? typed.slice(0, -ending.value.length) : typed;
  const name = base + ending.value;
  reset();
  if (!base || name === file.name || /[\\/]/.test(base)) {
    error.value = 'Enter a different name without slashes.';
    return;
  }
  busy.value = true;
  try {
    const result = await check(file, name);
    if (!result || !result.changed || result.proposedName !== name || result.error) {
      if (result?.error?.includes('already exists')) {
        error.value = 'That name is taken. Choose another name.';
        for (let n = 2; n <= 10; n++) {
          const next = base + ' (' + n + ')' + ending.value;
          const candidate = await check(file, next);
          if (candidate?.changed && !candidate.error && candidate.proposedName === next) {
            suggestion.value = next;
            break;
          }
        }
      } else error.value = 'That file name cannot be used. Choose a shorter name without special characters.';
      return;
    }
    // Recents and the open tab may hold different handles to the same file.
    const updated = (await call('officePreview', { ask: { act: 'rename', handle: file.handle, name } })) as {
      handles: string[];
      name: string;
    };
    const changed = new Set(updated.handles);
    for (const tab of tabs) {
      if (tab.kind !== 'tool') continue;
      for (const f of tab.files) {
        if (!changed.has(f.handle)) continue;
        f.name = updated.name;
        if (tab.tool === 'document-studio' && tab.files[0] === f) tab.title = updated.name;
      }
    }
    panel.value = null;
    await refreshHistory();
    notify('Renamed to ' + updated.name);
  } catch (e) {
    report(e);
  } finally {
    busy.value = false;
    if (error.value) void nextTick(() => input.value?.focus());
  }
}
async function duplicate() {
  const file = props.item.file;
  if (!file || busy.value) return;
  busy.value = true;
  try {
    const choice = await call('pickSave', { name: file.name.slice(0, -ending.value.length) + '-copy' + ending.value });
    if (!choice) return;
    const copy = (await call('officePreview', {
      ask: { act: 'duplicate', handle: file.handle, grant: choice.grant },
    })) as OpenedFile;
    panel.value = null;
    await refreshHistory();
    notify('Saved ' + copy.name, 'The original is unchanged.');
  } catch (e) {
    report(e);
  } finally {
    busy.value = false;
  }
}
async function reveal() {
  const file = props.item.file;
  if (!file) return;
  close();
  await call('revealFile', { handle: file.handle }).catch(report);
}
</script>
<template>
  <button
    v-if="item.file"
    class="icon-btn"
    type="button"
    aria-haspopup="dialog"
    :aria-label="'File actions for ' + item.name"
    title="File actions"
    @click="panel = 'actions'"
  >
    <AppIcon name="more" />
  </button>
  <Teleport to="body">
    <ModalDialog v-if="panel" :title="panel === 'name' ? 'Rename document' : item.name" @close="close">
      <template v-if="panel === 'actions'">
        <div class="stack" :aria-busy="busy">
          <button
            class="btn"
            type="button"
            :disabled="busy"
            @click="
              close();
              reopen(item);
            "
          >
            Open
          </button>
          <button class="btn" type="button" :disabled="busy" @click="edit">Rename</button>
          <button class="btn" type="button" :disabled="busy" @click="duplicate">Make a copy</button>
          <button class="btn" type="button" :disabled="busy" @click="reveal">Show in folder</button>
        </div>
        <div class="actions"><button type="button" class="btn quiet" :disabled="busy" @click="close">Cancel</button></div>
      </template>
      <form v-else class="stack" :aria-busy="busy" @submit.prevent="rename">
        <label class="field"
          ><span class="label">File name</span>
          <span class="row"
            ><input
              class="input"
              ref="input"
              v-model="stem"
              :disabled="busy"
              :aria-invalid="!!error"
              @input="reset"
              required
              maxlength="250"
              aria-label="File name"
            /><span>{{ ending }}</span></span
          >
        </label>
        <p class="hint">This changes the original file’s name in its folder.</p>
        <p class="bad" role="alert" v-if="error">{{ error }}</p>
        <button type="button" class="btn suggestion" v-if="suggestion" :disabled="busy" @click="suggest">
          Use {{ suggestion }}
        </button>
        <div class="actions">
          <button type="button" class="btn quiet" :disabled="busy" @click="close">Cancel</button>
          <button type="submit" class="btn primary" :disabled="busy">Rename</button>
        </div>
      </form>
    </ModalDialog>
  </Teleport>
</template>
<style scoped>
.suggestion {
  white-space: normal;
  overflow-wrap: anywhere;
}
</style>
