<script setup lang="ts">
import { computed, onMounted, ref, shallowRef } from 'vue';
import type { NoteFile } from '@/bindings/NoteFile';
import ModalDialog from '@/components/ModalDialog.vue';
import type { Desk } from '@/lib/markdown/desk';
import { Lines, put } from '@/lib/markdown/text';
import { Fence } from './code';
import { front } from './write/shapes';
import { nameOf, notebook, problem, saveNote } from './notebook';
const props = defineProps<{ note: NoteFile; desk: Desk }>();
const emit = defineEmits<{ close: []; restored: [note: NoteFile]; edited: [] }>();
const history = shallowRef<{ key: string; modified: number; title: string }[]>([]);
const selected = ref(''),
  busy = ref(false),
  error = ref('');
const snapshot = shallowRef<NoteFile>();
const { id, revision, text } = props.note;
const desk = props.desk;
const initial = desk.version.value;
const stale = computed(
  () => props.desk !== desk || props.note.id !== id || props.note.revision !== revision || desk.version.value !== initial,
);

/** Offer complete paragraphs, never a fragment of a code block or the file's header. */
function paragraphs(body: string) {
  const lines = new Lines(body),
    fence = new Fence();
  const list: { start: number; end: number; words: string }[] = [];
  let first = -1;
  for (let i = front(lines) + 1; i <= lines.count; i++) {
    const line = lines.text[i] ?? '';
    if (!fence.code(line) && line.trim()) {
      if (first < 0) first = i;
    } else if (first >= 0) {
      const start = lines.start(first),
        end = lines.start(i - 1) + lines.text[i - 1]!.length;
      list.push({ start, end, words: body.slice(start, end) });
      first = -1;
      if (list.length > 500) break;
    }
  }
  return list;
}
const oldParts = computed(() => paragraphs(snapshot.value?.text ?? ''));
const current = computed(() => paragraphs(text));
const from = ref(-1),
  to = ref(-1);
const earlier = computed(() => oldParts.value[from.value]);
const target = computed(() => current.value[to.value]);
async function restoreParagraph() {
  const part = earlier.value,
    place = target.value;
  if (!part || !place || busy.value || stale.value || desk.locked) return;
  busy.value = true;
  error.value = '';
  try {
    const latest = await notebook<NoteFile>({ act: 'read', id });
    if (stale.value || latest.revision !== revision || latest.text !== text || desk.lines.all() !== text) {
      error.value = 'This note changed. Reopen it and compare the versions again.';
      return;
    }
    const br = desk.lines.ends[0] || desk.state.value.lineEnd;
    const words = part.words.replace(/\r\n|\n|\r/g, br);
    if (new TextEncoder().encode(text.slice(0, place.start) + words + text.slice(place.end)).length > 2 << 20) {
      error.value = 'This would make the note larger than 2 MiB. Choose a shorter paragraph.';
      return;
    }
    desk.extras.value = [];
    if (!desk.edit(put(place.start, place.end, words, place.start, place.start + words.length))) throw Error();
    emit('edited');
  } catch {
    error.value = 'Couldn’t restore this paragraph. Reopen the current note and try again.';
  } finally {
    busy.value = false;
  }
}
async function see(key: string) {
  busy.value = true;
  error.value = '';
  from.value = to.value = -1;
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
async function restore(copy: boolean) {
  const old = snapshot.value;
  if (!old || busy.value) return;
  busy.value = true;
  error.value = '';
  try {
    if (stale.value) throw Error();
    const saved = await saveNote(
      copy
        ? {
            ...old,
            id: '',
            revision: '',
            modified: 0,
            title: Array.from('Restored · ' + nameOf(old))
              .slice(0, 240)
              .join(''),
          }
        : { ...old, id, revision },
    );
    emit('restored', saved);
  } catch {
    error.value = 'Couldn’t restore this version. Reopen the current note, check for changes and try again.';
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <ModalDialog wide title="Version history" @close="!busy && emit('close')">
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
      <p role="alert" v-else-if="stale">This note changed. Close version history and open it again.</p>
      <p v-else-if="!busy && !history.length">No earlier versions are available.</p>
      <template v-if="snapshot">
        <div class="compare">
          <section>
            <h3>Earlier · {{ nameOf(snapshot) }}</h3>
            <select v-model="from" class="select" aria-label="Earlier paragraph" :disabled="busy || stale">
              <option :value="-1">All earlier text</option>
              <option v-for="(p, i) in oldParts.slice(0, 500)" :key="i" :value="i">
                {{ i + 1 }} · {{ p.words.slice(0, 64) }}
              </option>
            </select>
            <pre class="scroll selectable" aria-label="Version preview" tabindex="0">{{
              earlier?.words || snapshot.text || 'Empty note'
            }}</pre>
          </section>
          <section>
            <h3>Current · {{ nameOf(note) }}</h3>
            <select v-model="to" class="select" aria-label="Current paragraph" :disabled="busy || stale">
              <option :value="-1">All current text</option>
              <option v-for="(p, i) in current.slice(0, 500)" :key="i" :value="i">
                {{ i + 1 }} · {{ p.words.slice(0, 64) }}
              </option>
            </select>
            <pre class="scroll selectable" aria-label="Current text" tabindex="0">{{
              target?.words || text || 'Empty note'
            }}</pre>
          </section>
        </div>
        <p v-if="current.length > 500 || oldParts.length > 500" class="muted">Only the first 500 paragraphs can be selected.</p>
        <p class="muted" v-if="earlier || target">
          Choose a paragraph on each side. Restore paragraph replaces only the current one. Undo brings it back.
        </p>
        <p class="muted" v-else>
          Choose a paragraph on each side to restore just that part. Restore this version replaces the current text, title, tags,
          pin and links.
        </p>
      </template>
      <div class="actions">
        <button class="btn" type="button" :disabled="busy" @click="emit('close')">Close</button>
        <button
          v-if="earlier || target"
          class="btn primary"
          type="button"
          :disabled="busy || stale || !earlier || !target || desk.locked || earlier.words === target.words"
          @click="restoreParagraph"
        >
          Restore paragraph
        </button>
        <template v-else-if="snapshot">
          <button class="btn" type="button" :disabled="busy || stale" @click="restore(true)">Restore as new note</button>
          <button class="btn primary" type="button" :disabled="busy || stale" @click="restore(false)">
            Restore this version
          </button>
        </template>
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
.compare {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(260px, 100%), 1fr));
  gap: 12px;
}
section {
  min-width: 0;
}
h3 {
  font-size: 14px;
}
section select {
  width: 100%;
  margin-block: 8px;
}
.actions {
  flex-wrap: wrap;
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
