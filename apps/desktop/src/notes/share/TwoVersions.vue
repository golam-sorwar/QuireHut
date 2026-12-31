<script setup lang="ts">
import { onMounted, ref, shallowRef } from 'vue';
import type { NoteFile } from '@/bindings/NoteFile';
import ModalDialog from '@/components/ModalDialog.vue';
import { asError } from '@/lib/bridge';
import { nameOf, notebook, problem, saveNote } from '../notebook';

/**
 * A program that keeps a folder the same on several computers leaves a second file when a note changed on two of them.
 * Both files are kept until a person chooses, and the version that is not chosen can be found again.
 */
const props = defineProps<{ first: string; second: string; names: Record<string, string> }>();
const emit = defineEmits<{ close: []; done: [id: string] }>();
const both = shallowRef<[NoteFile, NoteFile]>();
const busy = ref(false),
  error = ref('');
async function read() {
  busy.value = true;
  error.value = '';
  try {
    both.value = [
      await notebook<NoteFile>({ act: 'read', id: props.first }),
      await notebook<NoteFile>({ act: 'read', id: props.second }),
    ];
  } catch (e) {
    error.value = problem(e);
  } finally {
    busy.value = false;
  }
}
onMounted(read);
async function choose(which: 'first' | 'second' | 'both') {
  if (!both.value || busy.value) return;
  const [first, second] = both.value;
  busy.value = true;
  error.value = '';
  try {
    if (which === 'both') {
      // Saving gives the second file an id of its own, so that the two are not taken for one note again.
      const title = Array.from(nameOf(second)).slice(0, 220).join('') + ' (other version)';
      const saved = await saveNote({ ...second, title });
      return emit('done', saved.id);
    }
    if (which === 'second') {
      const { title, text, tags, pinned, links } = second;
      await saveNote({ ...first, title, text, tags, pinned, links });
    }
    await notebook({ act: 'delete', id: second.id, revision: second.revision });
    emit('done', first.id);
  } catch (e) {
    const changed = asError(e).code === 'inputChanged';
    if (changed) await read();
    error.value = changed ? 'A file changed again. Compare the versions once more.' : problem(e);
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <ModalDialog wide title="Two versions of this note" @close="!busy && emit('close')">
    <div class="stack" :aria-busy="busy">
      <p>The notebook has two files of the same note. This happens when it was changed on two computers.</p>
      <div v-if="both" class="both">
        <section v-for="(note, i) in both" :key="note.id">
          <h3>{{ names[note.id] || (i ? 'Second file' : 'First file') }}</h3>
          <span class="muted">Changed {{ new Date(note.modified).toLocaleString() }}</span>
          <strong class="clip">{{ nameOf(note) }}</strong>
          <pre class="scroll selectable" tabindex="0" :aria-label="i ? 'Second version' : 'First version'">{{
            note.text || 'Empty note'
          }}</pre>
        </section>
      </div>
      <p v-else-if="busy" role="status">Reading both files…</p>
      <p class="muted">
        If you use the first, the second file goes to Deleted. If you use the second, the first stays in the version history.
      </p>
      <p v-if="error" role="alert">{{ error }}</p>
      <div class="actions">
        <button type="button" class="btn" :disabled="busy || !both" @click="choose('first')">Use the first</button>
        <button type="button" class="btn" :disabled="busy || !both" @click="choose('second')">Use the second</button>
        <button type="button" class="btn primary" :disabled="busy || !both" @click="choose('both')">
          Keep both as two notes
        </button>
      </div>
    </div>
  </ModalDialog>
</template>
<style scoped>
.stack {
  gap: 12px;
}
.both {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(260px, 100%), 1fr));
  gap: 16px;
}
section {
  display: grid;
  gap: 4px;
  min-width: 0;
}
h3 {
  font-size: 13px;
  overflow-wrap: anywhere;
}
pre {
  height: min(36vh, 340px);
  padding: 12px;
  border: 1px solid var(--line);
  border-radius: var(--r);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  font: inherit;
}
.actions {
  flex-wrap: wrap;
}
[role='alert'] {
  color: var(--danger);
}
</style>
