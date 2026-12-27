<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, useTemplateRef, watch, type Component } from 'vue';
import type { NoteFile } from '@/bindings/NoteFile';
import type { MdCommand } from '@/bindings/MdCommand';
import type { WorkAction } from '@/components/work/action';
import StudioHeader from '@/components/work/StudioHeader.vue';
import Planner from '@/notes/board/Planner.vue';
import { today } from '@/notes/board/tasks';
import AppIcon from '@/components/AppIcon.vue';
import NoticeLine from '@/components/work/NoticeLine.vue';
import SourceEditor from '@/markdown/SourceEditor.vue';
import QuickNote from '@/notes/capture/QuickNote.vue';
import NotePreview from '@/notes/NotePreview.vue';
import { nameOf, notebook, problem, useDraft, type NoteList } from '@/notes/notebook';
import { useLinkTarget } from '@/notes/links/target';
import { pastedPicture } from '@/notes/pictures';
import { put } from '@/lib/markdown/text';
import { useShortcuts, useVisible } from '@/lib/shortcuts';

const props = defineProps<{ id: string; routeSerial?: number; quick?: boolean; newNote?: boolean; noteId?: string }>();
const parts = import.meta.glob<Component>(['../notes/links/NoteLinks.vue', '../notes/reminders/NoteReminder.vue'], {
  eager: true,
  import: 'default',
});
const links = parts['../notes/links/NoteLinks.vue'];
const reminders = parts['../notes/reminders/NoteReminder.vue'];
const due = ref<string[]>([]);
const done = ref<string[]>([]);
const linkPicker = useTemplateRef<{ key: (e: KeyboardEvent) => void }>('linkPicker');
const source = useTemplateRef<InstanceType<typeof SourceEditor>>('source');
const mode = useTemplateRef<HTMLButtonElement>('mode');
const search = useTemplateRef<HTMLInputElement>('search');
const list = useTemplateRef<HTMLElement>('list');
const region = ref<'menu' | 'list' | 'editor'>('menu');
const quickOpen = ref(!!props.quick);
const capture = useTemplateRef<InstanceType<typeof QuickNote>>('capture');
function quickNote() {
  quickOpen.value = true;
  void nextTick(() => capture.value?.focus());
}
function captured(n: NoteFile, list: NoteList) {
  books.value = list;
  saved(n);
  quickOpen.value = false;
  resetList();
  open(n.id);
}
const busy = ref(false);
const error = ref('');
const books = shallowRef<NoteList | null>();
const preview = ref(false);
const deleted = shallowRef<NoteFile>();
const { note, desk, edit, close, change, save, saving, dirty, failure, copied, tags, setTags } = useDraft(props.id, saved);

useLinkTarget(save, (list, added) => {
  books.value = list;
  saved(added);
});
const modes = ['Notes', 'Today', 'Board', 'Calendar'] as const;
type Mode = (typeof modes)[number];
const view = ref<Mode>('Notes');
const planner = useTemplateRef<InstanceType<typeof Planner>>('planner');
const taskSearch = ref(''),
  priority = ref(''),
  beside = ref(true),
  period = ref<'Week' | 'Month'>('Month');
const heading = useTemplateRef<HTMLInputElement>('heading');
const countLabel = computed(() => {
  const n = books.value?.notes.length ?? 0,
    tasks = planner.value?.count ?? 0;
  if (view.value === 'Notes') return n + (n === 1 ? ' note' : ' notes') + ' on this computer';
  return planner.value?.loading ? 'Reading tasks…' : tasks + (tasks === 1 ? ' open task' : ' open tasks');
});
function switchTo(next: Mode) {
  if (view.value === next || busy.value || planner.value?.busy) return;
  void run(async () => {
    if (next === 'Notes') {
      const id = note.value?.id;
      const listed = books.value?.notes.find((n) => n.id === id);
      if (id && !listed) close();
      else if (listed && listed.revision !== note.value?.revision) await show(listed.id);
      else if (!note.value && books.value?.notes[0]) await show(books.value.notes[0].id);
      if (query.value) find();
    }
    view.value = next;
  });
}
function create(event?: MouseEvent) {
  if (view.value !== 'Notes') {
    planner.value?.create();
    return;
  }
  open(undefined, !!event?.detail);
}
function format(command: MdCommand) {
  if (!desk.value || preview.value) return;
  void desk.value.command(command).then(() => source.value?.focus());
}
function insert(text: string) {
  const editor = desk.value;
  if (!editor || preview.value) return;
  const { start, end } = editor.selection.value;
  editor.edit(put(start, end, text));
  source.value?.focus();
}
function template(title: string, text: string) {
  void run(async () => {
    await show();
    resetList();
    region.value = 'editor';
    desk.value?.edit(put(0, 0, text));
    change({ title });
  }, true);
}
const menus = computed((): Record<string, WorkAction[]> => {
  const choices: WorkAction[] = modes.map((name) => ({ label: name, run: () => switchTo(name) }));
  if (view.value !== 'Notes')
    return {
      File: [
        { label: 'New task', run: () => create() },
        { label: 'Import calendar…', run: () => planner.value?.importCalendar() },
        { label: 'Export calendar…', run: () => planner.value?.exportCalendar() },
      ],
      Edit: [{ label: 'Undo task change', run: () => planner.value?.undo(), disabled: !planner.value?.restore }],
      View: choices,
      Tools: [{ label: 'Refresh tasks', run: () => planner.value?.refresh() }],
    };
  const locked = !note.value || preview.value;
  return {
    File: [
      { label: 'New note', run: () => create() },
      { label: 'Quick note', run: quickNote },
      { label: 'Save note', run: () => save(), disabled: !dirty.value },
    ],
    Edit: [
      { label: 'Undo', run: () => desk.value?.undo(), disabled: !desk.value?.undoable.value },
      { label: 'Redo', run: () => desk.value?.redo(), disabled: !desk.value?.redoable.value },
      { label: 'Search notes', run: focusSearch },
    ],
    View: choices,
    Insert: [
      { label: 'Checklist', run: checklist, disabled: locked },
      { label: 'Link a note', run: () => insert('[['), disabled: locked },
      { label: 'Meeting note', run: () => template('Meeting', '## Agenda\n\n## Decisions\n\n## Actions\n\n- [ ] ') },
      { label: 'Project plan', run: () => template('Project plan', '## Goal\n\n## Steps\n\n- [ ] ') },
      { label: 'Daily page', run: () => template(today(), '## Today\n\n- [ ] \n\n## Notes\n\n') },
    ],
    Format: [
      { label: 'Heading', run: () => format({ do: 'heading', level: 2 }), disabled: locked },
      { label: 'Bold', run: () => format({ do: 'strong' }), disabled: locked },
      { label: 'Italic', run: () => format({ do: 'emphasis' }), disabled: locked },
      { label: 'Strike through', run: () => format({ do: 'strike' }), disabled: locked },
    ],
    Tools: [
      {
        label: note.value?.pinned ? 'Unpin note' : 'Pin note',
        disabled: !note.value,
        run: () => change({ pinned: !note.value?.pinned }),
      },
      { label: 'Move to Deleted', disabled: !note.value?.id, run: remove },
    ],
  };
});

const query = ref('');
const matches = shallowRef<NoteList>();
const finding = ref(false);
const searchError = ref('');
const filter = ref('All');
const tag = ref('');
const count = ref(80);
const date = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium' });
const categories = computed(() => [
  { label: 'All', icon: 'book' as const },
  { label: 'Pinned', icon: 'pin' as const },
  ...(reminders
    ? [
        { label: 'Due', icon: 'history' as const },
        { label: 'Done', icon: 'check' as const },
      ]
    : []),
  { label: 'Deleted', icon: 'trash' as const },
]);
const allTags = computed(() => [...new Set(books.value?.notes.flatMap((n) => n.tags))].sort());
const shown = computed(() => {
  const book = query.value.trim() ? matches.value : books.value;
  if (!book) return [];
  if (tag.value) return book.notes.filter((n) => n.tags.includes(tag.value));
  if (filter.value === 'Deleted') return book.deleted;
  if (filter.value === 'Pinned') return book.notes.filter((n) => n.pinned);
  if (filter.value === 'Due' || filter.value === 'Done') {
    const ids = new Set(filter.value === 'Due' ? due.value : done.value);
    return book.notes.filter((n) => ids.has(n.id));
  }
  return book.notes;
});
let searchTimer: ReturnType<typeof setTimeout>;
let serial = 0;
function find() {
  clearTimeout(searchTimer);
  const own = ++serial;
  const text = query.value.trim();
  finding.value = !!text;
  searchError.value = '';
  matches.value = undefined;
  if (!text) {
    matches.value = undefined;
    return;
  }
  searchTimer = setTimeout(async () => {
    try {
      const result = await notebook<NoteList>({ act: 'search', query: text });
      if (own === serial) matches.value = result;
    } catch (e) {
      if (own === serial) searchError.value = problem(e);
    } finally {
      if (own === serial) finding.value = false;
    }
  }, 150);
}
watch(query, find);
watch([query, filter, tag], () => {
  count.value = 80;
  list.value?.scrollTo(0, 0);
});
function saved(n: NoteFile) {
  if (!books.value) return;
  const first = n.text.split(/\r?\n/).find((s) => s.trim()) ?? '';
  books.value = {
    ...books.value,
    notes: [{ ...n, text: first.slice(0, 160) }, ...books.value.notes.filter((old) => old.id !== n.id)],
  };
  find();
}
function choose(label: string, selectedTag = '') {
  filter.value = label;
  tag.value = selectedTag;
  region.value = 'list';
  nextTick(() => search.value?.focus());
}
function resetList() {
  filter.value = 'All';
  tag.value = '';
  query.value = '';
}
function back() {
  if (region.value === 'editor') {
    region.value = 'list';
    nextTick(() => focusResult());
  } else {
    region.value = 'menu';
    query.value = '';
    nextTick(() => search.value?.focus());
  }
}
function focusResult() {
  const box =
    list.value?.querySelector<HTMLButtonElement>('button[aria-current=true]') ??
    list.value?.querySelector('button') ??
    search.value;
  box?.focus();
}

let retry = () => {};
let reroute = false;
async function run(action: () => Promise<void>, focus = false) {
  if (busy.value) return;
  busy.value = true;
  error.value = '';
  try {
    if (!(await save())) {
      region.value = 'editor';
      return;
    }
    await action();
  } catch (e) {
    error.value = problem(e);
    retry = () => void run(action, focus);
  } finally {
    busy.value = false;
    if (reroute) {
      reroute = false;
      route();
    } else if (focus && !error.value) {
      await nextTick();
      source.value?.focus();
    }
  }
}
async function show(id?: string) {
  pasteError.value = '';
  const file = id ? await notebook<NoteFile>({ act: 'read', id }) : undefined;
  if (file && books.value?.deleted.some((n) => n.id === file.id)) {
    close();
    deleted.value = file;
  } else {
    await edit(file);
    deleted.value = undefined;
    preview.value = false;
  }
}
function open(id?: string, titleFirst = false) {
  void run(async () => {
    await show(id);
    view.value = 'Notes';
    if (!id) resetList();
    region.value = 'editor';
  }, !titleFirst).then(() => {
    if (titleFirst) heading.value?.focus();
  });
}
function route() {
  if (props.quick) return quickNote();
  if (busy.value) {
    reroute = true;
    return;
  }
  if (!books.value) return;
  if (props.newNote) open();
  else if (props.noteId) open(props.noteId);
}
function start(pick = false) {
  void run(async () => {
    books.value = await notebook<NoteList | null>({ act: pick ? 'choose' : 'list' });
    if (!books.value || quickOpen.value) return;
    if (props.newNote || props.noteId) reroute = true;
    else if (books.value.notes[0]) await show(books.value.notes[0].id);
  });
}
function remove() {
  void run(async () => {
    if (!note.value?.id) return;
    const { id, revision } = note.value;
    await notebook<NoteFile>({ act: 'delete', id, revision });
    close();
    region.value = 'list';
    books.value = await notebook<NoteList>({ act: 'list' });
    find();
  });
}
function restore() {
  void run(async () => {
    if (!deleted.value) return;
    const result = await notebook<NoteFile>({ act: 'restore', id: deleted.value.id });
    deleted.value = undefined;
    resetList();
    books.value = await notebook<NoteList>({ act: 'list' });
    await show(result.id);
  });
}
function editorKey(e: KeyboardEvent) {
  linkPicker.value?.key(e);
  if (e.defaultPrevented) return;
  if (e.key === 'Escape' && !e.isComposing && !desk.value?.extras.value.length) {
    e.preventDefault();
    mode.value?.focus();
  }
}
async function switchMode() {
  preview.value = !preview.value;
  if (!preview.value) {
    await nextTick();
    source.value?.focus();
  }
}
async function checklist() {
  try {
    await desk.value?.command({ do: 'tasks' });
    source.value?.focus();
  } catch (e) {
    error.value = problem(e);
    retry = checklist;
  }
}
const pasteError = ref('');
function paste(e: ClipboardEvent) {
  const file = e.clipboardData?.files[0];
  const editor = desk.value;
  if (!editor) return;
  pasteError.value = '';
  if (!file) {
    const text = e.clipboardData?.getData('text/plain');
    if (text) source.value?.make(put(editor.selection.value.start, editor.selection.value.end, source.value.ends(text)));
    return;
  }
  if (file.size > 8 * 1024 * 1024 || !['image/png', 'image/jpeg', 'image/webp'].includes(file.type)) {
    pasteError.value = 'Paste a PNG, JPEG or WebP picture up to 8 MB.';
    return;
  }
  const { start, end } = editor.selection.value;
  void run(async () => {
    const markup = await pastedPicture(file);
    if (editor === desk.value) editor.edit(put(start, end, markup));
  }, true);
}
function focusSearch() {
  region.value = 'list';
  nextTick(() => search.value?.focus());
}
useShortcuts({ save: () => void save(), find: focusSearch });
watch(() => props.routeSerial, route);
watch(useVisible(), (on) => {
  if (!on) void save();
});
onMounted(() => start());
onBeforeUnmount(() => {
  serial++;
  clearTimeout(searchTimer);
});
</script>
<template>
  <section class="notes" aria-label="Notes &amp; Reminders">
    <QuickNote
      v-if="quickOpen"
      ref="capture"
      :id="id"
      :flush="save"
      :loading="busy"
      :chosen="!!books"
      @close="quickOpen = false"
      @chosen="books = $event"
      @saved="captured"
    />
    <NoticeLine
      v-if="error"
      tone="failed"
      :message="error"
      :action="{ label: 'Try again', run: () => retry(), disabled: busy }"
    />
    <section v-if="books === null || (!books && error)" class="welcome stack">
      <AppIcon name="book" :size="40" />
      <h1>Notes &amp; Reminders</h1>
      <p>Your notes are normal files. Choose where to keep them.</p>
      <p class="muted">Try a folder called <strong>QuireHut Notes</strong> in Documents.</p>
      <button class="btn primary" :disabled="busy" @click="start(true)"><AppIcon name="folder" />Choose a folder</button>
    </section>
    <p v-else-if="!books && busy" class="welcome" role="status">Opening notes…</p>
    <template v-else-if="books">
      <StudioHeader kind="notes" name="Notes &amp; Reminders" :state="countLabel" :menus="menus">
        <template #center>
          <div class="modes" role="group" aria-label="Notebook views">
            <button
              v-for="name in modes"
              :key="name"
              type="button"
              :aria-pressed="view === name"
              :disabled="busy || planner?.busy"
              @click="switchTo(name)"
            >
              <AppIcon
                :size="16"
                :name="name === 'Notes' ? 'note' : name === 'Today' ? 'check' : name === 'Board' ? 'grid' : 'table'"
              />{{ name }}
            </button>
          </div>
        </template>
        <template #actions>
          <input
            v-if="view === 'Notes'"
            ref="search"
            v-model="query"
            type="search"
            class="input filter"
            aria-label="Search notes"
            placeholder="Search notes"
            maxlength="512"
            @input="region = 'list'"
            @keydown.down.prevent="focusResult"
            @keydown.enter.prevent="focusResult"
          />
          <input
            v-else
            ref="search"
            v-model="taskSearch"
            type="search"
            class="input filter"
            aria-label="Search tasks"
            placeholder="Search tasks"
            maxlength="512"
          />
          <button type="button" class="btn primary" :disabled="busy || planner?.busy" @click="create">
            <AppIcon name="plus" :size="16" />{{ view === 'Notes' ? 'New note' : 'New task' }}
          </button>
        </template>
        <template #toolbar>
          <template v-if="view === 'Notes'">
            <button v-if="region !== 'menu'" type="button" class="btn quiet back" @click="back">
              <AppIcon name="left" />Back
            </button>
            <template v-if="note">
              <button
                type="button"
                class="icon-btn"
                title="Undo"
                aria-label="Undo"
                :disabled="!desk?.undoable.value"
                @click="desk?.undo()"
              >
                <AppIcon name="undo" :size="16" />
              </button>
              <button
                type="button"
                class="icon-btn"
                title="Redo"
                aria-label="Redo"
                :disabled="!desk?.redoable.value"
                @click="desk?.redo()"
              >
                <AppIcon name="redo" :size="16" />
              </button>
              <template v-if="!preview">
                <span class="separator" />
                <button type="button" class="btn quiet" @click="format({ do: 'heading', level: 2 })">Heading</button>
                <button type="button" class="icon-btn" title="Bold" aria-label="Bold" @click="format({ do: 'strong' })">
                  <b>B</b>
                </button>
                <button type="button" class="icon-btn" title="Italic" aria-label="Italic" @click="format({ do: 'emphasis' })">
                  <i>I</i>
                </button>
                <button
                  type="button"
                  class="icon-btn"
                  title="Strike through"
                  aria-label="Strike through"
                  @click="format({ do: 'strike' })"
                >
                  <s>S</s>
                </button>
                <button type="button" class="btn quiet" @click="insert('[[')">
                  <AppIcon name="link" :size="16" />Link a note
                </button>
              </template>
              <button ref="mode" class="btn" :aria-pressed="preview" @click="switchMode">
                <AppIcon :name="preview ? 'pen' : 'page'" :size="17" />{{ preview ? 'Edit' : 'Preview' }}
              </button>
              <button v-if="!preview" class="btn quiet" @click="checklist">
                <AppIcon name="checklist" :size="17" />Checklist
              </button>
              <div class="grow" />
              <button
                class="icon-btn"
                :aria-pressed="note.pinned"
                :aria-label="note.pinned ? 'Unpin note' : 'Pin note'"
                :title="note.pinned ? 'Unpin note' : 'Pin note'"
                @click="change({ pinned: !note.pinned })"
              >
                <AppIcon name="pin" />
              </button>
              <button
                class="icon-btn"
                aria-label="Delete note"
                title="Move to Deleted"
                :disabled="!note.id && !dirty"
                @click="remove"
              >
                <AppIcon name="trash" />
              </button>
              <span role="status" class="hint muted">{{
                saving ? 'Saving…' : dirty ? 'Unsaved' : note.id ? 'Saved' : 'New note'
              }}</span>
              <button class="btn" :disabled="saving || !dirty" @click="save()">Save</button>
            </template>
            <template v-else-if="deleted"
              ><span class="grow">Deleted · Read only</span
              ><button class="btn" @click="restore"><AppIcon name="undo" />Restore</button></template
            >
            <span v-else class="hint muted">Choose a note or start a new one.</span>
          </template>
          <template v-else>
            <button
              class="icon-btn"
              title="Undo task change"
              aria-label="Undo"
              :disabled="!planner?.restore"
              @click="planner?.undo()"
            >
              <AppIcon name="undo" :size="16" />
            </button>
            <span class="separator" />
            <select class="input priorities" v-model="priority" aria-label="Task priority">
              <option value="">All priorities</option>
              <option value="high">High</option>
              <option value="normal">Normal</option>
              <option value="low">Low</option>
            </select>
            <button class="btn quiet" v-if="view === 'Board'" :aria-pressed="beside" @click="beside = !beside">
              <AppIcon name="table" :size="16" />Calendar beside
            </button>
            <template v-else-if="view === 'Calendar'">
              <button class="btn quiet" :aria-pressed="period === 'Month'" @click="period = 'Month'">Month</button>
              <button class="btn quiet" :aria-pressed="period === 'Week'" @click="period = 'Week'">Week</button>
            </template>
            <span class="grow" />
            <button class="btn quiet" @click="planner?.refresh()">Refresh</button>
            <button class="btn quiet" @click="planner?.importCalendar()">Import calendar</button>
            <button class="btn quiet" @click="planner?.exportCalendar()">Export calendar</button>
          </template>
        </template>
      </StudioHeader>
      <Planner
        v-if="view !== 'Notes'"
        ref="planner"
        :view="view"
        :period="period"
        :search="taskSearch"
        :priority="priority"
        :beside="beside"
        @open="open"
        @listed="books = $event"
      />
      <div v-show="view === 'Notes'" class="regions" :data-region="region" :aria-busy="busy">
        <nav class="scroll" aria-label="Browse notes">
          <button
            v-for="group in categories"
            :key="group.label"
            class="row"
            :aria-current="!tag && filter === group.label"
            @click="choose(group.label)"
          >
            <AppIcon :name="group.icon" :size="17" />{{ group.label }}
          </button>
          <h3 v-if="allTags.length" class="muted">Tags</h3>
          <button v-for="item in allTags" :key="item" class="row" :aria-current="tag === item" @click="choose('All', item)">
            <AppIcon name="tag" :size="17" /><span class="clip">{{ item }}</span>
          </button>
        </nav>
        <section class="inbox">
          <h2 class="row">
            <span class="clip grow">{{ tag || filter }}</span><span class="hint muted" role="status">{{
              finding ? 'Searching…' : shown.length
            }}</span>
          </h2>
          <NoticeLine v-if="searchError" tone="failed" :message="searchError" :action="{ label: 'Search again', run: find }" />
          <div ref="list" class="scroll" aria-label="Notes">
            <button
              v-for="item in shown.slice(0, count)"
              :key="item.id"
              class="entry"
              :aria-label="nameOf(item)"
              :aria-current="(note || deleted)?.id === item.id"
              :disabled="busy"
              @click="open(item.id)"
            >
              <strong class="row"
                ><AppIcon v-if="item.pinned" name="pin" :size="14" /><span class="clip">{{ nameOf(item) }}</span></strong
              >
              <span class="clip">{{ item.text || 'Empty note' }}</span>
              <time class="muted">{{ date.format(item.modified) }}</time>
            </button>
            <button v-if="shown.length > count" class="btn wide" @click="count += 80">Show more notes</button>
            <p v-if="!shown.length && !finding && !searchError" class="muted">
              {{
                query
                  ? 'No matches. Try another word.'
                  : filter === 'All' && !tag
                    ? 'Choose New note to start writing.'
                    : 'No notes here.'
              }}
            </p>
          </div>
        </section>
        <article :inert="busy">
          <template v-if="note && desk">
            <NoticeLine
              v-if="copied"
              tone="info"
              message="Saved a copy. The original is unchanged."
              :action="{ label: 'Dismiss', run: () => (copied = false) }"
            />
            <NoticeLine
              v-if="failure"
              tone="failed"
              :message="failure + '. Your draft is still here. Try Save again or make a copy.'"
              :action="{ label: 'Save as new note', run: () => save(true) }"
            />
            <NoticeLine
              v-if="pasteError"
              tone="check"
              :message="pasteError"
              :action="{ label: 'Dismiss', run: () => (pasteError = '') }"
            />
            <input
              ref="heading"
              class="title"
              :value="note.title"
              aria-label="Title"
              placeholder="Untitled"
              maxlength="240"
              @input="change({ title: ($event.target as HTMLInputElement).value })"
              @keydown.enter="source?.focus()"
            />
            <label class="row tags"
              ><AppIcon name="tag" :size="17" />Tags<input
                class="grow"
                :value="tags"
                aria-label="Tags"
                placeholder="Separate tags with commas"
                @input="setTags(($event.target as HTMLInputElement).value)"
            /></label>
          </template>
          <component
            :is="reminders"
            v-if="reminders"
            :note="note ?? null"
            :save="save"
            @due="due = $event"
            @done="done = $event"
          />
          <template v-if="note && desk">
            <NotePreview v-if="preview" :key="desk.session" :desk="desk" />
            <SourceEditor
              v-else
              ref="source"
              :key="desk.session"
              :desk="desk"
              :size="15"
              :leading="1.6"
              :typewriter="false"
              :focusing="false"
              :hits="[]"
              :hit="-1"
              :troubles="[]"
              @pasted="paste"
              @key="editorKey"
            />
            <p v-if="!preview" class="leave muted">Press Esc to return to the note controls.</p>
          </template>
          <div v-else-if="deleted" class="deleted scroll selectable">
            <h2>{{ nameOf(deleted) }}</h2>
            <p>{{ deleted.text }}</p>
          </div>
          <p v-else class="welcome muted">Open a note or choose New note to start writing.</p>
          <component
            :is="links"
            ref="linkPicker"
            v-if="links && note"
            :notes="books.notes"
            :desk="desk"
            @open="open"
            @focus="source?.focus()"
            :note="note"
            :save="save"
            @links="change({ links: $event })"
          />
        </article>
      </div>
      <footer>
        <span>{{
          view === 'Notes'
            ? failure
              ? 'Could not save'
              : saving
                ? 'Saving…'
                : dirty
                  ? 'Unsaved'
                  : 'Your notes are Markdown files.'
            : 'Tasks come from your notes. A tick here is a tick there.'
        }}</span><span>QuireHut reminds you while it is running.</span>
      </footer>
    </template>
  </section>
</template>
<style scoped>
.notes {
  container-type: inline-size;
  display: flex;
  flex: 1;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  min-width: 0;
  background: var(--canvas);
}
.welcome {
  margin: auto;
  padding: 24px;
  text-align: center;
  justify-items: center;
}
.welcome > svg {
  color: var(--action);
}
.regions {
  display: grid;
  min-height: 0;
  flex: 1;
  grid-template-columns: 196px minmax(230px, 292px) minmax(0, 1fr);
  grid-template-rows: minmax(0, 1fr);
  grid-template-areas: 'menu list note';
}
nav {
  grid-area: menu;
  padding: 16px 12px 12px;
}
nav button {
  width: 100%;
  padding: 8px;
  border-radius: var(--r-s);
}
nav h3 {
  margin: 16px 8px 4px;
  font-size: 13px;
}
.inbox,
article {
  display: flex;
  min-height: 0;
  min-width: 0;
  flex-direction: column;
  background: var(--panel);
  border-left: 1px solid var(--line);
}
.inbox {
  grid-area: list;
}
.inbox h2 {
  min-height: 56px;
  padding: 12px 16px;
  border-bottom: 1px solid var(--line);
}
.inbox .scroll {
  padding: 8px;
}
.inbox p {
  padding: 8px;
}
.entry {
  display: grid;
  width: 100%;
  padding: 12px;
  text-align: left;
  gap: 4px;
  border-radius: var(--r);
  font-size: 13px;
  grid-template-columns: minmax(0, 1fr);
}
.entry strong {
  font-size: 14px;
}
.entry + .entry {
  margin-top: 4px;
}
time {
  font-size: 12px;
}
nav button:hover,
.entry:hover {
  background: var(--sunken);
}
[aria-current='true'] {
  background: var(--warn-tint);
  color: var(--warn);
  font-weight: 600;
}
.entry[aria-current='true'] {
  font-weight: 400;
  color: var(--ink);
}
article {
  grid-area: note;
  overflow: auto;
  --reading: 100%;
}
.back {
  display: none;
}
.title,
.tags {
  margin: 0 24px;
  background: none;
  border: 0;
}
.title {
  margin-top: 16px;
  font: 600 27px/1.3 var(--display);
}
.tags {
  padding: 8px 0 12px;
  border-bottom: 1px solid var(--line);
  color: var(--muted);
  font-size: 13px;
}
.tags input {
  background: none;
  color: var(--ink);
  border: 0;
  padding: 4px;
}
input::placeholder {
  color: var(--muted);
}
.deleted {
  padding: 24px;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
.leave {
  padding: 4px 12px;
  font-size: 12px;
  visibility: hidden;
}
.source:focus-within + .leave {
  visibility: visible;
}
.deleted h2 {
  margin-bottom: 16px;
}
.modes {
  display: flex;
  gap: 4px;
  padding: 4px;
  background: var(--sunken);
  border-radius: 9px;
  white-space: nowrap;
}
.modes button {
  display: flex;
  gap: 8px;
  align-items: center;
  font-size: 13px;
  border-radius: 6px;
  color: var(--muted);
  padding: 6px 12px;
}
.modes button[aria-pressed='true'] {
  color: var(--warn);
  background: var(--panel);
  box-shadow: var(--shadow-1);
  font-weight: 600;
}
.filter {
  max-width: 180px;
  min-width: 0;
  width: clamp(120px, 13vw, 180px);
}
.priorities {
  width: auto;
  min-width: 124px;
  flex: none;
  background: none;
  border: none;
  font-size: 13px;
}
footer {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  font-size: 12px;
  color: var(--muted);
  padding: 8px 16px;
  border-top: 1px solid var(--line);
  background: var(--panel);
}
article > :deep(.remind) {
  padding: 8px 24px;
  flex-shrink: 0;
}
article > :deep(.remind > .btn) {
  border-radius: 100px;
  background: var(--warn-tint);
  color: var(--warn);
}
article > :deep(.source) {
  min-height: 128px;
  width: min(100%, 708px);
  flex: 1;
}
article:has(.linked) > :deep(.source) {
  min-height: 160px;
}
.regions,
.notes > :deep(.planning) {
  animation: appear 0.18s ease-out;
}
@keyframes appear {
  from {
    opacity: 0.7;
  }
  to {
    opacity: 1;
  }
}
@media (prefers-reduced-motion: reduce) {
  .regions,
  .notes > :deep(.planning) {
    animation: none;
  }
}
@container (max-width:1100px) {
  .modes button {
    padding: 6px 8px;
    gap: 4px;
  }
  .modes button svg {
    display: none;
  }
  .filter {
    width: 128px;
  }
}
@container (max-width:900px) {
  .notes :deep(.commands .btn) {
    padding-inline: 6px;
  }
  .notes :deep(.commands .icon-btn) {
    width: 28px;
    min-width: 28px;
  }
  .modes {
    gap: 0;
  }
  .modes button {
    padding: 6px;
  }
  .filter {
    width: 128px;
  }
  footer span + span {
    display: none;
  }
}
@container (max-width:960px) {
  .regions {
    grid-template-columns: minmax(0, 1fr);
    grid-template-areas: 'menu';
  }
  .regions[data-region='list'] {
    grid-template-areas: 'list';
  }
  .regions[data-region='editor'] {
    grid-template-areas: 'note';
  }
  .regions:not([data-region='menu']) nav,
  .regions:not([data-region='list']) .inbox,
  .regions:not([data-region='editor']) article {
    display: none;
  }
  .back {
    display: inline-flex;
  }
}
</style>
