<script setup lang="ts">
import { computed, nextTick, ref, shallowRef } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Session } from '@/bindings/Session';
import type { NoteFile } from '@/bindings/NoteFile';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { call } from '@/lib/bridge';
import { openReminder } from '@/lib/store';
import { nameOf, notebook, problem, type NoteList, saveNote } from '../notebook';
import { label, excerpt, decodeLink, type Location } from './place';
import { attached, ready } from './target';
import { bounds, readTable } from '@/lib/sendTo/linkedTable';

const props = defineProps<{
  file?: OpenedFile;
  title?: string;
  hidden?: boolean;
  startLink?: () => void;
  body?: () => Promise<string>;
  page?: number;
  sheet?: string;
  cells?: string;
  quote?: string;
  session?: Session;
  sample?: string[][];
  canLinkTable?: boolean;
  reading?: import('./place').Place['reading'];
}>();
const emit = defineEmits<{ added: [note: NoteFile, key: string | undefined, created: boolean] }>();
defineExpose({ start });
const includeTable = ref(false);
const target = shallowRef<Location>();
const book = shallowRef<NoteList | null>();
const existing = ref(''),
  title = ref(''),
  query = ref(''),
  include = ref(true);
const loading = ref(false),
  saving = ref(false),
  error = ref('');
const options = computed(() => {
  const names = book.value?.notes ?? [];
  const match = query.value.trim().toLowerCase();
  return names
    .filter((n) => !match || nameOf(n).toLowerCase().includes(match) || n.text.toLowerCase().includes(match))
    .slice(0, 100);
});
// Capture text at the user's action. A newer selection must never replace it during a save.
type Copy = { current: () => boolean; text: string | undefined };
let copy: Copy | undefined;
let source: string;
let session: Session | undefined;
let rows: string[][] | undefined;
let request = 0;
function close() {
  if (saving.value) return;
  request++;
  target.value = undefined;
  book.value = undefined;
  session = rows = copy = undefined;
}
async function load(choose = false) {
  const mine = ++request;
  error.value = '';
  loading.value = true;
  try {
    if (!(await ready())) {
      error.value = 'Save the changes in Notes before adding this link.';
      return;
    }
    if (mine !== request) return;
    const result = await notebook<NoteList | null>({ act: choose ? 'choose' : 'list' });
    if (mine === request) book.value = result;
  } catch (e) {
    if (mine === request) error.value = problem(e);
  } finally {
    if (mine === request) loading.value = false;
  }
}
function start(name?: string, selection?: Copy) {
  copy = selection;
  includeTable.value = false;
  source = props.file?.handle ?? '';
  target.value = {
    name: props.file?.name ?? props.title ?? 'New note',
    page: props.page,
    sheet: props.sheet || undefined,
    cells: props.cells,
    quote: excerpt(props.quote),
  };
  session = props.session;
  rows = props.sample?.slice(0, 2).map((r) => r.slice(0, 3));
  existing.value = query.value = '';
  title.value = (name || label(target.value)).slice(0, 240);
  include.value = true;
  void load();
}
async function submit() {
  const where = target.value,
    list = book.value;
  if (!list || !where || saving.value || loading.value) return;
  const chosen = existing.value;
  const name = title.value.trim();
  saving.value = true;
  error.value = '';
  try {
    if (!(await ready())) {
      error.value = 'Save the changes in Notes before adding this link.';
      return;
    }
    // Listing text is a short excerpt. Always read the whole note and keep its revision for the guarded save.
    const note: NoteFile = chosen
      ? await notebook({ act: 'read', id: chosen })
      : { id: '', title: name, text: '', modified: 0, revision: '', tags: [], pinned: false, links: [] };
    if (source && note.links.length >= 100) {
      error.value = 'This note already has 100 links. Choose another note.';
      return;
    }
    const file = props.file;
    const current = () => source === (props.file?.handle ?? '') && (!copy || copy.current());
    if (!current()) throw new Error('The active selection changed.');
    const reading = includeTable.value ? props.reading : undefined;
    const table = includeTable.value && file ? await readTable(file, where.sheet, where.cells, false, reading) : undefined;
    const extra = copy?.text ?? (!table && props.body ? await props.body() : '');
    const raw = file
      ? JSON.stringify({
          version: 1,
          key: crypto.randomUUID(),
          id: await call('linkFile', { handle: source }),
          ...where,
          table,
          reading,
          quote: include.value ? where.quote : undefined,
        })
      : '';
    const link = decodeLink(raw);
    if (!current() || (file && !link) || (!file && !extra)) {
      error.value = 'Couldn’t add this selection. Check the source and try again.';
      return;
    }
    const text = extra ? [note.text, extra].filter(Boolean).join('\n\n') : note.text;
    const saved = await saveNote({ ...note, text, links: raw ? [...note.links, raw] : note.links });
    if (link) {
      const sourceSession = session,
        previewRows = rows;
      void import('./previews').then(({ remember }) => remember(link, sourceSession, previewRows)).catch(() => {});
    }
    attached(list, saved);
    saving.value = false;
    close();
    await nextTick();
    emit('added', saved, link?.key, !chosen);
    openReminder(saved.id);
  } catch (e) {
    error.value = problem(e);
  } finally {
    saving.value = false;
  }
}
</script>
<template>
  <button
    v-if="!hidden"
    type="button"
    class="btn"
    title="Add to note"
    aria-label="Add to note"
    aria-haspopup="dialog"
    @click="startLink ? startLink() : start()"
  >
    <AppIcon name="note" :size="16" /><span class="note-caption">Add to note</span>
  </button>
  <Teleport to="body">
    <ModalDialog v-if="target" title="Add to note" @close="close">
      <form class="attach stack" @submit.prevent="submit">
        <strong>{{ label(target) }}</strong>
        <p v-if="loading" role="status">Opening notes…</p>
        <template v-else-if="book === null">
          <p>Your notes are normal files. Choose where to keep them.</p>
          <p class="muted">Try a folder called QuireHut Notes in Documents.</p>
        </template>
        <template v-else-if="book">
          <label v-if="book.notes.length > 10"
            >Find a note<input v-model="query" type="search" class="input" @input="existing = ''" :disabled="saving"
          /></label>
          <label v-if="book.notes.length"
            >Note
            <select class="input" v-model="existing" :disabled="saving">
              <option value="">New note</option>
              <option v-for="n in options" :key="n.id" :value="n.id">
                {{ nameOf(n) }}{{ n.text ? ' · ' + n.text.slice(0, 52) : '' }}
              </option>
            </select>
          </label>
          <p v-if="query && !options.length" class="muted">No matching notes. Try another word.</p>
          <label v-if="!existing"
            >Note title<input class="input" aria-label="Note title" v-model="title" maxlength="240" :disabled="saving"
          /></label>
          <label v-if="canLinkTable && bounds(target.cells)" class="excerpt"
            ><input type="checkbox" v-model="includeTable" :disabled="saving" />Include a table I can refresh</label
          >
          <label v-if="target.quote" class="excerpt"
            ><input type="checkbox" v-model="include" :disabled="saving" />Include selected text in the note</label
          >
          <p v-if="include && target.quote" class="muted">“{{ target.quote }}”</p>
        </template>
        <p v-if="error" role="alert">{{ error }}</p>
        <div class="actions">
          <button type="button" class="btn" :disabled="saving" @click="close">Cancel</button>
          <button v-if="book" type="submit" class="btn primary" :disabled="saving || loading">
            {{ saving ? 'Saving…' : body ? 'Add to note' : 'Add link' }}
          </button>
          <button v-else-if="!loading" type="button" class="btn primary" @click="load(book === null)">
            {{ book === null ? 'Choose a folder' : 'Try again' }}
          </button>
        </div>
      </form>
    </ModalDialog>
  </Teleport>
</template>
<style scoped>
.attach {
  width: min(440px, 100%);
  gap: 16px;
  overflow-wrap: anywhere;
}
label {
  display: grid;
  gap: 4px;
  min-width: 0;
  font-size: 13px;
}
.input {
  width: 100%;
  min-width: 0;
}
.excerpt {
  display: flex;
  align-items: center;
  gap: 8px;
}
</style>
