<script setup lang="ts">
import { onMounted, ref, shallowRef } from 'vue';
import type { NoteFile } from '@/bindings/NoteFile';
import ModalDialog from '@/components/ModalDialog.vue';
import { nameOf, notebook, problem } from './notebook';
const props = defineProps<{ note: NoteFile }>();
const emit = defineEmits<{ close: []; restored: [note: NoteFile] }>();
const history = shallowRef<{ key: string; modified: number; title: string }[]>([]);
const selected = ref(''),
  busy = ref(false),
  error = ref('');
const snapshot = shallowRef<NoteFile>();
const { id, revision } = props.note;
async function see(key: string) {
  busy.value = true;
  error.value = '';
  selected.value = key;
  snapshot.value = undefined;
  try {
    snapshot.value = await notebook<NoteFile>({ act: 'readVersion', id, key });
  } catch (e) {
    error.value = problem(e) + '. Try another version.';
  } finally {
    busy.value = false;
  }
}
onMounted(async () => {
  busy.value = true;
  try {
    history.value = await notebook({ act: 'versions', id });
    if (history.value[0]) await see(history.value[0].key);
  } catch (e) {
    error.value = problem(e) + '. Reopen version history and try again.';
  } finally {
    busy.value = false;
  }
});
async function restore() {
  const old = snapshot.value;
  if (!old || busy.value) return;
  busy.value = true;
  error.value = '';
  try {
    if (props.note.id !== id || props.note.revision !== revision) throw Error();
    const saved = await notebook<NoteFile>({ act: 'save', note: { ...old, id, revision } });
    emit('restored', saved);
  } catch {
    error.value = 'Couldn’t restore this version. Reopen the current note, check for changes and try again.';
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <ModalDialog title="Version history" @close="!busy && emit('close')">
    <div class="stack versions">
      <strong>{{ nameOf(note) }}</strong>
      <select
        v-if="history.length"
        class="select"
        aria-label="Previous version"
        :value="selected"
        :disabled="busy"
        @change="see(($event.target as HTMLSelectElement).value)"
      >
        <option v-for="item in history" :key="item.key" :value="item.key">
          {{ new Date(item.modified).toLocaleString() }} · {{ item.title || 'Untitled' }}
        </option>
      </select>
      <p role="status" v-if="busy">Working…</p>
      <p role="alert" v-if="error">{{ error }}</p>
      <p v-else-if="!busy && !history.length">No earlier versions are available.</p>
      <template v-if="snapshot">
        <pre class="scroll selectable" aria-label="Version preview" tabindex="0">{{ snapshot.text || 'Empty note' }}</pre>
        <p class="muted">Restoring replaces the current text, title, tags, pin and links with this version.</p>
      </template>
      <div class="actions">
        <button class="btn" type="button" :disabled="busy" @click="emit('close')">Close</button>
        <button v-if="snapshot" class="btn primary" type="button" :disabled="busy" @click="restore">Restore this version</button>
      </div>
    </div>
  </ModalDialog>
</template>
<style scoped>
.versions {
  gap: 12px;
  min-width: 0;
  overflow-wrap: anywhere;
}
select {
  max-width: 100%;
}
pre {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  max-height: 36vh;
  min-height: 80px;
  padding: 12px;
  background: var(--sunken);
  border-radius: 8px;
  font-size: 13px;
}
</style>
