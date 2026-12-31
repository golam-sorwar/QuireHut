<script setup lang="ts">
import { computed, nextTick, ref, shallowRef } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Session } from '@/bindings/Session';
import type { NoteFile } from '@/bindings/NoteFile';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { call } from '@/lib/bridge';
import { openReminder, report } from '@/lib/store';
import { nameOf, notebook, problem, type NoteList, saveNote } from '../notebook';
import { label, excerpt, decodeLink, type Location } from './place';
import { attached, ready } from './target';
import { followLine, followUps, hasHeading, known } from './followUp';
import { readTasks } from '../board/tasks';
import { remindTask, rings } from '../reminders/tasks';
import { bounds, readTable } from '@/lib/sendTo/linkedTable';
import { reminderInput } from '@/lib/sendTo/route';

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
// ---- tasks to follow up ----
const follow = ref(false),
  heading = ref(false),
  words = ref(''),
  date = ref(''),
  time = ref(''),
  left = ref(new Set<string>());
const earlier = shallowRef<Awaited<ReturnType<typeof known>>>(new Map());
const tasks = computed(() => {
  const { name, sheet, page } = target.value ?? { name: '' };
  return follow.value && words.value ? followUps(words.value, { name, sheet, page }, heading.value).slice(0, 100) : [];
});
const isTable = computed(() => /^\|.*\|\r?\n\| ?-/.test(words.value));
const fresh = computed(() => tasks.value.filter((t) => !earlier.value.has(t.id) && !left.value.has(t.id)));
function pick(id: string, on: boolean) {
  const next = new Set(left.value);
  if (on) next.delete(id);
  else next.add(id);
  left.value = next;
}
/** Reads what the tasks are about, and which of them were made before. */
async function propose() {
  const mine = request,
    where = target.value;
  if (!follow.value || !where || !book.value || words.value) return;
  loading.value = true;
  error.value = '';
  try {
    const text = copy?.text ?? (props.body ? await props.body() : '');
    const before = await known(book.value);
    if (mine !== request) return;
    words.value = /^!\[/.test(text) ? title.value : text || where.quote || label(where);
    heading.value = hasHeading(words.value);
    earlier.value = before;
  } catch (e) {
    if (mine !== request) return;
    follow.value = false;
    error.value = problem(e);
  } finally {
    if (mine === request) loading.value = false;
  }
}
/** Notes that already lead to this place. The links are in the notes, so this is known after a restart too. */
const linkedFrom = computed(() => {
  const where = target.value;
  if (!where || !props.file) return [];
  const same = (raw: string) => {
    const p = decodeLink(raw);
    return p && p.name === where.name && p.page === where.page && p.sheet === where.sheet && p.cells === where.cells;
  };
  return book.value?.notes.filter((n) => n.links.some(same)) ?? [];
});
function visit(id: string) {
  if (saving.value) return;
  close();
  openReminder(id);
}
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
    if (mine !== request) return;
    book.value = result;
    // Going on in the same note keeps one task and one reminder for one place.
    if (linkedFrom.value.length === 1) existing.value = linkedFrom.value[0]!.id;
  } catch (e) {
    if (mine === request) error.value = problem(e);
  } finally {
    if (mine === request) loading.value = false;
  }
}
function start(name?: string, selection?: Copy) {
  copy = selection;
  follow.value = heading.value = false;
  words.value = date.value = time.value = '';
  left.value = new Set();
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
/** A task that already rings needs no second reminder for the place it is about. */
function announce(note: NoteFile, key: string | undefined, created: boolean, made: { id: string }[]) {
  emit('added', note, key, created);
  if (made.some((t) => rings(t.id))) reminderInput.value = undefined;
  openReminder(note.id);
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
    if (!current()) {
      error.value = 'The selection changed. Close this and choose Send to again.';
      return;
    }
    const reading = includeTable.value ? props.reading : undefined;
    const table = includeTable.value && file ? await readTable(file, where.sheet, where.cells, false, reading) : undefined;
    const chosenTasks = follow.value ? tasks.value.filter((t) => !left.value.has(t.id)) : [];
    if (follow.value) {
      if (!chosenTasks.length) {
        error.value = 'Choose at least one task.';
        return;
      }
      // Another note can have got the task since the list was shown.
      earlier.value = await known(await notebook<NoteList>({ act: 'list' }));
      if (!fresh.value.length) {
        const { note: first, task } = earlier.value.get(chosenTasks[0]!.id)!;
        saving.value = false;
        close();
        await nextTick();
        announce(first, task.place, false, chosenTasks);
        return;
      }
    }
    const added = follow.value ? fresh.value : [];
    const extra = follow.value ? '' : (copy?.text ?? (!table && props.body ? await props.body() : ''));
    const id = file ? await call('linkFile', { handle: source }) : '';
    const quote = include.value ? where.quote : undefined;
    // The same place is linked once in a note. A task or a reminder of it stays the same one then.
    const before = note.links.find((l) => {
      const p = decodeLink(l);
      const same = p && p.id === id && p.page === where.page && p.sheet === where.sheet && p.cells === where.cells;
      return same && p.quote === quote && !p.table && !table;
    });
    const raw = file
      ? (before ??
        JSON.stringify({
          version: 1,
          key: crypto.randomUUID(),
          id,
          ...where,
          table,
          reading,
          quote,
        }))
      : '';
    const link = decodeLink(raw);
    if (!current() || (file && !link) || (!file && !extra && !added.length)) {
      error.value = 'Couldn’t add this selection. Check the source and try again.';
      return;
    }
    const place = link?.key.toLowerCase();
    const lines = added.map((t) => followLine(t, date.value, date.value ? time.value : '', place)).join('\n');
    // A second time from the same place does not bring the same words again.
    const again = !!before && !!extra && note.text.includes(extra);
    const text = [note.text, again ? '' : extra, lines].filter(Boolean).join('\n\n');
    const saved = await saveNote({ ...note, text, links: raw && !before ? [...note.links, raw] : note.links });
    if (added.length && date.value && time.value) {
      const mine = new Set(added.map((t) => t.id));
      for (const task of readTasks(saved).filter((t) => t.taskId && mine.has(t.taskId))) await remindTask(task).catch(report);
    }
    if (link) {
      const sourceSession = session,
        previewRows = rows;
      void import('./previews').then(({ remember }) => remember(link, sourceSession, previewRows)).catch(() => {});
    }
    attached(list, saved);
    saving.value = false;
    close();
    await nextTick();
    announce(saved, link?.key, !chosen, chosenTasks);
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
          <div v-for="n in linkedFrom.slice(0, 3)" :key="n.id" class="excerpt">
            <span class="muted">Already linked in “{{ nameOf(n) }}”.</span>
            <button type="button" class="btn quiet" :disabled="saving" @click="visit(n.id)">Open it</button>
          </div>
          <label class="excerpt"
            ><input type="checkbox" v-model="follow" :disabled="saving" @change="propose" />Make tasks to follow up</label
          >
          <template v-if="follow && tasks.length">
            <label v-if="isTable" class="excerpt"
              ><input type="checkbox" v-model="heading" :disabled="saving" />The first row names the columns</label
            >
            <div class="scroll tasks" tabindex="0" aria-label="Tasks to add">
              <label v-for="t in tasks" :key="t.id" class="excerpt"
                ><input
                  type="checkbox"
                  :checked="!earlier.has(t.id) && !left.has(t.id)"
                  :disabled="saving || earlier.has(t.id)"
                  @change="pick(t.id, ($event.target as HTMLInputElement).checked)"
                /><span
                  >{{ t.title
                  }}<small v-if="earlier.has(t.id)" class="muted">
                    Already a task in “{{ nameOf(earlier.get(t.id)!.note) }}”</small
                  ></span
                ></label
              >
            </div>
            <div class="excerpt">
              <label>Due<input type="date" class="input" v-model="date" :disabled="saving" /></label>
              <label>Remind me at<input type="time" class="input" v-model="time" :disabled="saving || !date" /></label>
            </div>
            <p v-if="!fresh.length" class="muted">These are tasks already. Nothing is added a second time.</p>
          </template>
        </template>
        <p v-if="error" role="alert">{{ error }}</p>
        <div class="actions">
          <button type="button" class="btn" :disabled="saving" @click="close">Cancel</button>
          <button v-if="book" type="submit" class="btn primary" :disabled="saving || loading">
            {{
              saving
                ? 'Saving…'
                : follow && tasks.length && !fresh.length
                  ? 'Open the note'
                  : body || follow
                    ? 'Add to note'
                    : 'Add link'
            }}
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
.tasks {
  display: grid;
  gap: 8px;
  max-height: 24vh;
}
.excerpt {
  display: flex;
  align-items: center;
  gap: 8px;
}
</style>
