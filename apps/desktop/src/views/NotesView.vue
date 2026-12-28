<script setup lang="ts">
import QuietStart from '@/notes/QuietStart.vue';
import { native } from '@/lib/bridge';
import { reminderInput } from '@/lib/sendTo/route';
import SendTo from '@/components/work/SendTo.vue';
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, useTemplateRef, watch, type Component } from 'vue';
import type { NoteFile } from '@/bindings/NoteFile';
import type { MdCommand } from '@/bindings/MdCommand';
import type { MenuEntry, WorkAction } from '@/components/work/action';
import StatusBar from '@/components/work/StatusBar.vue';
import ToolButton from '@/components/work/ToolButton.vue';
import ToolGroup from '@/components/work/ToolGroup.vue';
import ToolRow from '@/components/work/ToolRow.vue';
import DropMenu from '@/components/work/DropMenu.vue';
import ContextMenu from '@/components/work/ContextMenu.vue';
import EmptyScreen from '@/components/work/EmptyScreen.vue';
import StudioHeader from '@/components/work/StudioHeader.vue';
import Planner from '@/notes/board/Planner.vue';
import { today } from '@/notes/board/tasks';
import AppIcon from '@/components/AppIcon.vue';
import StudioScene from '@/components/work/StudioScene.vue';
import NoticeLine from '@/components/work/NoticeLine.vue';
import SourceEditor from '@/markdown/SourceEditor.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import DrawingDialog from '@/markdown/DrawingDialog.vue';
import { written } from '@/lib/markdown/drawings';
import PasteTable from '@/markdown/PasteTable.vue';
import { guess, lines, toTable } from '@/lib/markdown/paste';
import { MOST_COLUMNS } from '@/lib/markdown/table';
import ImportNotes from '@/notes/import/ImportNotes.vue';
import LinkPlace from '@/notes/links/LinkPlace.vue';
import { alerts } from '@/notes/reminders/schedule';
import { folderOf, glance, groupsOf, relative, reminderLabel } from '@/notes/organize';
import VersionHistory from '@/notes/VersionHistory.vue';
import QuickNote from '@/notes/capture/QuickNote.vue';
import NotePreview from '@/notes/NotePreview.vue';
import { nameOf, notebook, problem, useDraft, type NoteList } from '@/notes/notebook';
import { useLinkTarget } from '@/notes/links/target';
import { pastedPicture } from '@/notes/pictures';
import { put } from '@/lib/markdown/text';
import { useShortcuts, useVisible } from '@/lib/shortcuts';

const props = defineProps<{ id: string; routeSerial?: number; quick?: boolean; newNote?: boolean; noteId?: string }>();
const howSaved = ref(!!props.newNote);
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
const places = useTemplateRef<HTMLElement>('places');
const notebookGeneration = ref(0);
const region = ref<'menu' | 'list' | 'editor'>('menu');
const versions = ref(false);
function history() {
  void run(async () => {
    versions.value = !!note.value?.id;
  });
}
function restored(value: NoteFile) {
  versions.value = false;
  saved(value);
  open(value.id);
}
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
  void desk.value
    .command(command)
    .catch(() => (error.value = 'This cannot be done here. Choose whole lines without a line break inside and try again.'))
    .then(() => source.value?.focus());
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
const startup = ref(false);
const loginActions: WorkAction[] = native ? [{ label: 'Start at login…', run: () => (startup.value = true) }] : [];
const menus = computed((): Record<string, WorkAction[]> => {
  const choices: WorkAction[] = modes.map((name) => ({ label: name, run: () => switchTo(name) }));
  if (view.value !== 'Notes')
    return {
      File: [
        { label: 'New task', icon: 'plus', run: () => create() },
        { label: 'Import calendar…', icon: 'import', run: () => planner.value?.importCalendar() },
        { label: 'Export calendar…', icon: 'export', run: () => planner.value?.exportCalendar() },
      ],
      Edit: [
        { label: 'Undo task change', icon: 'undo', run: () => planner.value?.undo(), disabled: !planner.value?.restore },
        { label: 'Redo task change', icon: 'redo', run: () => planner.value?.redo(), disabled: !planner.value?.repeatMove },
      ],
      View: choices,
      Tools: [{ label: 'Refresh tasks', icon: 'retry', run: () => planner.value?.refresh() }, ...loginActions],
    };
  const locked = !note.value || preview.value;
  return {
    File: [
      { label: 'New note', icon: 'plus', run: () => create() },
      { label: 'Quick note', icon: 'note', run: quickNote },
      { label: 'Version history', icon: 'history', run: history, disabled: !note.value?.id },
      { label: 'Open Markdown folder…', icon: 'open', run: switchFolder },
      { label: 'Import notes…', icon: 'import', run: () => organizer.value?.open() },
      ...(organizer.value?.batch ? [{ label: 'Undo import', run: () => organizer.value?.open(true) }] : []),
      { label: 'Save note', icon: 'save', run: () => save(), disabled: !dirty.value },
    ],
    Edit: [
      { label: 'Undo', icon: 'undo', run: () => desk.value?.undo(), disabled: !desk.value?.undoable.value },
      { label: 'Redo', icon: 'redo', run: () => desk.value?.redo(), disabled: !desk.value?.redoable.value },
      { label: 'Search notes', icon: 'search', run: focusSearch },
    ],
    View: choices,
    Insert: [
      { label: 'Checklist', icon: 'checklist', run: checklist, disabled: locked },
      { label: 'Add an item', icon: 'plus', run: addItem, disabled: !note.value },
      { label: 'Table', icon: 'table', run: insertTable, disabled: locked },
      { label: 'Picture', icon: 'image', run: () => pictureInput.value?.click(), disabled: locked },
      { label: 'Drawing', icon: 'pen', run: () => (drawing.value = true), disabled: locked },
      { label: 'Formula', icon: 'sigma', run: () => insert('$x = y$'), disabled: locked },
      {
        label: 'Link a place',
        icon: 'link',
        run: () => (linkOpen.value = true),
        disabled: locked || (!!note.value && note.value.links.length >= 100),
      },
      { label: 'Link a note', icon: 'note', run: () => insert('[['), disabled: locked },
      { label: 'Meeting note', run: () => template('Meeting', '## Agenda\n\n## Decisions\n\n## Actions\n\n- [ ] ') },
      { label: 'Project plan', run: () => template('Project plan', '## Goal\n\n## Steps\n\n- [ ] ') },
      { label: 'Daily page', icon: 'calendar', run: daily },
    ],
    Format: [
      { label: 'Bullet list', icon: 'bullets', run: () => format({ do: 'bullets' }), disabled: locked },
      { label: 'Numbered list', icon: 'numbers', run: () => format({ do: 'numbers' }), disabled: locked },
      { label: 'Code', icon: 'code', run: () => format({ do: 'code' }), disabled: locked },
      { label: 'Heading', icon: 'heading', run: () => format({ do: 'heading', level: 2 }), disabled: locked },
      { label: 'Bold', icon: 'bold', run: () => format({ do: 'strong' }), disabled: locked },
      { label: 'Italic', icon: 'italic', run: () => format({ do: 'emphasis' }), disabled: locked },
      { label: 'Strike through', icon: 'strike', run: () => format({ do: 'strike' }), disabled: locked },
    ],
    Tools: [
      { label: 'Organize note', icon: 'folder', run: organizeNote, disabled: !note.value },
      {
        label: 'Save search',
        icon: 'search',
        run: saveSearch,
        disabled: !query.value.trim() || searches.value.includes(query.value.trim()),
      },
      { label: 'Remind me', icon: 'bell', run: () => reminder.value?.open(), disabled: !note.value },
      {
        label: note.value?.pinned ? 'Unpin note' : 'Pin note',
        disabled: !note.value,
        run: () => change({ pinned: !note.value?.pinned }),
      },
      ...loginActions,
      { label: 'Move to Deleted', icon: 'trash', disabled: !note.value?.id, run: remove },
    ],
  };
});

const organizer = useTemplateRef<InstanceType<typeof ImportNotes>>('organizer');
const linkOpen = ref(false),
  drawing = ref(false),
  organize = ref(false),
  folderName = ref('');
const reminder = useTemplateRef<{ open: (key?: string) => Promise<void> }>('reminder');
watch(
  [reminderInput, () => note.value?.id, reminder, busy],
  () => {
    const input = reminderInput.value;
    if (!input || busy.value || input.id !== note.value?.id || !reminder.value) return;
    reminderInput.value = undefined;
    void reminder.value.open(input.key);
  },
  { flush: 'post' },
);
const pictureInput = useTemplateRef<HTMLInputElement>('pictureInput');
const taskTag = ref(''),
  taskFolder = ref(''),
  folder = ref('');
const searches = ref<string[]>([]);
const searchMessage = ref('');
let notebookKey = '';
async function preferences(list: NoteList) {
  notebookKey = '';
  searches.value = [];
  searchMessage.value = '';
  try {
    const result = await notebook<{ book: string; searches: string[]; lastNote: string | null }>({ act: 'preferences' });
    if (result?.book) {
      notebookKey = result.book;
      searches.value = result.searches;
      return list.notes.find((n) => n.id === result.lastNote)?.id ?? list.notes[0]?.id;
    }
  } catch {
    searchMessage.value = 'Saved searches are unavailable. Reopen this folder to try again.';
  }
  return list.notes[0]?.id;
}
watch(
  () => note.value?.id,
  (id) => {
    if (id && notebookKey) void notebook({ act: 'remember', book: notebookKey, lastNote: id }).catch(() => {});
  },
);
const writingSearch = ref(false);
async function updateSearches(next: string[]) {
  if (writingSearch.value) return;
  const key = notebookKey;
  if (next.length > 64) {
    searchMessage.value = 'Remove a saved search before adding another.';
    return;
  }
  if (!key) {
    searches.value = next;
    return;
  }
  writingSearch.value = true;
  try {
    await notebook({ act: 'remember', book: key, searches: next });
    if (key === notebookKey) {
      searches.value = next;
      searchMessage.value = '';
    }
  } catch {
    if (key === notebookKey) searchMessage.value = 'Couldn’t save these searches. Check access to your settings.';
  } finally {
    writingSearch.value = false;
  }
}
const groups = computed(() => groupsOf(books.value?.notes ?? []));
const times = computed(
  () => new Map(alerts.value.filter((r) => r.note && r.state !== 'done').map((r) => [r.note, reminderLabel(r)])),
);
function saveSearch() {
  const value = query.value.trim();
  if (value && !searches.value.includes(value)) void updateSearches([...searches.value, value]);
}
function chooseFolder(name: string) {
  choose('All');
  folder.value = name;
}
function organizeNote() {
  if (!note.value) return;
  folderName.value = folderOf(note.value);
  organize.value = true;
}
function applyFolder() {
  if (!note.value) return;
  const name = folderName.value.trim();
  const keep = note.value.tags.filter((tag) => !tag.startsWith('folder/'));
  if (name) keep.push('folder/' + name);
  tags.value = keep.join(', ');
  change({ tags: keep });
  organize.value = false;
}
function link(raw: string) {
  linkOpen.value = false;
  if (note.value && note.value.links.length < 100) change({ links: [...note.value.links, raw] });
}
function insertTable() {
  insert('\n\n| Column 1 | Column 2 |\n| --- | --- |\n|  |  |\n');
}
function addItem() {
  const editor = desk.value;
  if (!editor) return;
  preview.value = false;
  const end = editor.lines.length;
  editor.edit(put(end, end, (end && !editor.lines.all().endsWith('\n') ? '\n' : '') + '- [ ] '));
  void nextTick(() => source.value?.focus());
}
function daily() {
  const id = books.value?.notes.find((n) => n.title === today())?.id;
  if (id) open(id);
  else template(today(), '## Today\n\n- [ ] \n\n## Notes\n\n');
}
function refreshed() {
  void run(async () => {
    const listing = await notebook<NoteList>({ act: 'list' });
    books.value = listing;
    if (note.value?.id && !listing.notes.some((n) => n.id === note.value?.id)) close();
    resetList();
    if (!note.value && listing.notes[0]) await show(listing.notes[0].id);
  });
}
function switchFolder() {
  void run(async () => {
    const listing = await notebook<NoteList | null>({ act: 'choose' });
    if (!listing) return;
    close();
    deleted.value = undefined;
    books.value = listing;
    notebookGeneration.value++;
    const last = await preferences(listing);
    taskTag.value = taskFolder.value = '';
    resetList();
    region.value = 'menu';
    if (last) await show(last);
  });
}
function countFor(label: string) {
  const b = books.value;
  if (!b) return 0;
  if (label === 'All') return b.notes.length;
  if (label === 'Pinned') return b.notes.filter((n) => n.pinned).length;
  if (label === 'Deleted') return b.deleted.length;
  if (label === 'Daily pages') return b.notes.filter(isDaily).length;
  return (label === 'Due' ? due : done).value.length;
}
const isDaily = (n: NoteFile) => /^\d{4}-\d{2}-\d{2}$/.test(n.title);
const query = ref('');
const matches = shallowRef<NoteList>();
const finding = ref(false);
const searchError = ref('');
const filter = ref('All');
const tag = ref('');
const count = ref(80);

const categories = computed(() => [
  { label: 'All', icon: 'book' as const },
  { label: 'Pinned', icon: 'pin' as const },
  ...(reminders
    ? [
        { label: 'Due', icon: 'bell' as const },
        { label: 'Done', icon: 'check' as const },
      ]
    : []),
  { label: 'Deleted', icon: 'trash' as const },
]);

const shown = computed(() => {
  const book = query.value.trim() ? matches.value : books.value;
  if (!book) return [];
  if (folder.value) return book.notes.filter((n) => folderOf(n) === folder.value);
  if (filter.value === 'Daily pages') return book.notes.filter(isDaily);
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
  }, 35);
}
watch(query, find);
watch([query, filter, tag, folder], () => {
  count.value = 80;
  list.value?.scrollTo(0, 0);
});
function saved(n: NoteFile) {
  if (!books.value) return;
  books.value = {
    ...books.value,
    notes: [{ ...n, text: glance(n.title, n.text) }, ...books.value.notes.filter((old) => old.id !== n.id)],
  };
  find();
}
function choose(label: string, selectedTag = '') {
  folder.value = '';
  filter.value = label;
  tag.value = selectedTag;
  region.value = 'list';
  nextTick(focusResult);
}
function resetList() {
  folder.value = '';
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
    nextTick(() => places.value?.querySelector<HTMLButtonElement>('button[aria-current="true"]')?.focus());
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
  return run(async () => {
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
    if (!books.value) return;
    const last = await preferences(books.value);
    if (quickOpen.value) return;
    if (props.newNote || props.noteId) reroute = true;
    else if (last) await show(last);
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
    // The note that had the keyboard is gone. The next one takes it.
    await nextTick();
    if (document.activeElement === document.body) (list.value?.querySelector<HTMLElement>('.entry') ?? search.value)?.focus();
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
const headingItems = computed<MenuEntry[]>(() => [
  ...[1, 2, 3].map((level) => ({ label: 'Heading ' + level, run: () => format({ do: 'heading', level }) })),
  { label: 'Plain text', divide: true, run: () => format({ do: 'heading', level: 0 }) },
]);
const rowMenu = useTemplateRef<InstanceType<typeof ContextMenu>>('rowMenu');
/** What a right click on a note offers. Each entry opens the note first, so that unsaved words are kept as always. */
function noteMenu(event: MouseEvent | KeyboardEvent, item: NoteList['notes'][number]) {
  const first = (then: () => void) => async () => {
    if (note.value?.id !== item.id) await open(item.id);
    if (note.value?.id === item.id) then();
  };
  const entries: MenuEntry[] = books.value?.deleted.some((n) => n.id === item.id)
    ? [{ label: 'Open', icon: 'note', run: () => void open(item.id) }]
    : [
        { label: 'Open', icon: 'note', run: () => void open(item.id) },
        {
          label: item.pinned ? 'Unpin' : 'Pin',
          icon: 'pin',
          divide: true,
          run: first(() => change({ pinned: !item.pinned })),
        },
        { label: 'Move to a folder…', icon: 'folder', run: first(organizeNote) },
        { label: 'Remind me…', icon: 'bell', run: first(() => void nextTick(() => reminder.value?.open())) },
        { label: 'Move to Deleted', icon: 'trash', divide: true, run: first(() => void remove()) },
      ];
  void rowMenu.value?.show(event, entries);
}
function noteMenuKey(event: KeyboardEvent, item: NoteList['notes'][number]) {
  if (event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10')) noteMenu(event, item);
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
const pasteText = ref('');
function putPaste(text: string) {
  const editor = desk.value;
  pasteText.value = '';
  if (!editor) return;
  source.value?.make(put(editor.selection.value.start, editor.selection.value.end, source.value.ends(text)));
  void nextTick(() => source.value?.focus());
}
function putTable(rows: string[][], plain: boolean) {
  const table = toTable(rows, '', plain);
  if (rows.some((row) => row.length > MOST_COLUMNS || row.length > table.sides.length)) {
    pasteError.value = 'The table is too wide. Pasted the original text to keep every column.';
    putPaste(pasteText.value);
  } else putPaste('\n\n' + lines(table, '\n') + '\n');
}
function paste(e: ClipboardEvent) {
  const file = e.clipboardData?.files[0];
  const editor = desk.value;
  if (!editor) return;
  pasteError.value = '';
  if (!file) {
    const text = e.clipboardData?.getData('text/plain');
    if (text && text.length <= 200000 && guess(text)) pasteText.value = text;
    else if (text) putPaste(text);
    return;
  }
  attach(file);
}
function attach(file: File) {
  const editor = desk.value;
  if (!editor || preview.value) return;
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
  <section class="notes notes-workspace" data-studio="notes" aria-label="Notes &amp; Reminders">
    <QuietStart v-if="startup" @close="startup = false" />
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
    <StudioScene
      v-if="books === null || (!books && error)"
      kind="notes"
      :actions="[
        { label: 'Choose a folder', run: () => start(true), disabled: busy },
        { label: 'Quick note', run: quickNote },
        { label: 'How notes are saved', run: () => (howSaved = !howSaved) },
      ]"
    >
      <p v-if="howSaved" role="status">
        Your notes are normal files. Choose where to keep them. Try a folder called <strong>QuireHut Notes</strong> in Documents.
      </p>
    </StudioScene>
    <EmptyScreen v-else-if="!books && busy" kind="loading" sentence="Opening notes…" />
    <template v-else-if="books">
      <VersionHistory v-if="versions && note" :note="note" @close="versions = false" @restored="restored" />
      <PasteTable v-if="pasteText" :text="pasteText" @close="pasteText = ''" @words="putPaste(pasteText)" @table="putTable" />
      <ImportNotes :key="notebookGeneration" ref="organizer" :save="save" @changed="refreshed" />
      <LinkPlace
        v-if="linkOpen"
        @close="linkOpen = false"
        @add="link"
        @wiki="
          linkOpen = false;
          insert('[[');
        "
      />
      <DrawingDialog
        v-if="drawing && desk"
        :desk="desk"
        @close="drawing = false"
        @put="
          (item) => {
            drawing = false;
            insert('\n' + written(item).replace('\u0001', '') + '\n');
          }
        "
      />
      <input
        ref="pictureInput"
        type="file"
        hidden
        accept="image/png,image/jpeg,image/webp"
        aria-label="Picture file"
        @change="
          (e) => {
            const el = e.target as HTMLInputElement;
            if (el.files?.[0]) attach(el.files[0]);
            el.value = '';
          }
        "
      />
      <ModalDialog v-if="organize" title="Organize note" @close="organize = false">
        <form class="stack" @submit.prevent="applyFolder">
          <label
            >Folder<input
              class="input"
              v-model="folderName"
              autofocus
              maxlength="52"
              pattern="[^,]+"
              placeholder="No folder"
              list="folders"
          /></label>
          <datalist id="folders"><option v-for="[name] of groups.folders" :key="name" :value="name" /></datalist>
          <p class="muted">
            Folders use tags such as folder/Work. Your files stay in the notebook. Leave the field blank to remove the folder.
          </p>
          <div class="actions">
            <button type="button" class="btn" @click="organize = false">Cancel</button
            ><button type="submit" class="btn primary">Apply</button>
          </div>
        </form>
      </ModalDialog>
      <StudioHeader kind="notes" name="Notes &amp; Reminders" :state="countLabel" :menus="menus">
        <template #center>
          <div class="modes" role="group" aria-label="Notebook views">
            <button
              v-for="name in modes"
              :key="name"
              type="button"
              :title="name"
              :aria-label="name"
              :aria-pressed="view === name"
              :disabled="busy || planner?.busy"
              @click="switchTo(name)"
            >
              <AppIcon
                :size="16"
                :name="name === 'Notes' ? 'note' : name === 'Today' ? 'check' : name === 'Board' ? 'grid' : 'calendar'"
              /><span>{{ name }}</span>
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
          <ToolRow v-if="view === 'Notes'">
            <button
              v-if="region !== 'menu'"
              type="button"
              class="btn quiet back"
              :aria-label="region === 'editor' ? 'Back to note list' : 'Back to folders and tags'"
              @click="back"
            >
              <AppIcon name="left" :size="18" />Back
            </button>
            <template v-if="note">
              <ToolGroup :line="false">
                <ToolButton name="Undo" icon="undo" combo="Mod+Z" :disabled="!desk?.undoable.value" @click="desk?.undo()" />
                <ToolButton name="Redo" icon="redo" combo="Mod+Shift+Z" :disabled="!desk?.redoable.value" @click="desk?.redo()" />
              </ToolGroup>
              <template v-if="!preview">
                <ToolGroup :rank="1">
                  <DropMenu label="Heading" icon="heading" :items="headingItems" />
                  <ToolButton name="Bold" icon="bold" combo="Mod+B" @click="format({ do: 'strong' })" />
                  <ToolButton name="Italic" icon="italic" combo="Mod+I" @click="format({ do: 'emphasis' })" />
                  <ToolButton name="Strike through" icon="strike" combo="Mod+Shift+X" @click="format({ do: 'strike' })" />
                </ToolGroup>
                <ToolGroup :rank="2">
                  <ToolButton name="Bullet list" icon="bullets" @click="format({ do: 'bullets' })" />
                  <ToolButton name="Numbered list" icon="numbers" @click="format({ do: 'numbers' })" />
                  <ToolButton name="Checklist" icon="checklist" @click="checklist" />
                </ToolGroup>
                <ToolGroup :rank="3">
                  <ToolButton name="Link a place" icon="link" :disabled="note.links.length >= 100" @click="linkOpen = true" />
                  <ToolButton name="Insert picture" icon="image" @click="pictureInput?.click()" />
                  <ToolButton name="Insert table" icon="table" @click="insertTable" />
                  <ToolButton name="Code" icon="code" combo="Mod+E" @click="format({ do: 'code' })" />
                </ToolGroup>
              </template>
              <ToolGroup>
                <ToolButton
                  name="Remind me"
                  icon="bell"
                  :disabled="!note.id && !note.title && !dirty"
                  @click="reminder?.open()"
                />
                <SendTo v-if="desk" :title="nameOf(note)" :markdown="() => desk?.lines.all() ?? ''" />
              </ToolGroup>
              <div class="grow" />
              <ToolGroup :rank="4" :line="false">
                <ToolButton name="Organize note" icon="folder" @click="organizeNote" />
                <ToolButton
                  :name="note.pinned ? 'Unpin note' : 'Pin note'"
                  icon="pin"
                  :on="note.pinned"
                  @click="change({ pinned: !note.pinned })"
                />
                <ToolButton
                  name="Delete note"
                  hint="Move to Deleted"
                  icon="trash"
                  :disabled="!note.id && !dirty"
                  @click="remove"
                />
              </ToolGroup>
              <button class="btn quiet" title="Save now" :disabled="saving || !dirty" @click="save()">
                <AppIcon name="save" :size="18" />Save
              </button>
              <button
                ref="mode"
                class="btn quiet"
                :aria-label="preview ? 'Edit' : 'Preview'"
                :title="preview ? 'Go on writing' : 'See the finished note'"
                :aria-pressed="preview"
                @click="switchMode"
              >
                <AppIcon :name="preview ? 'pen' : 'page'" :size="18" /><span>{{ preview ? 'Edit' : 'Preview' }}</span>
              </button>
            </template>
            <template v-else-if="deleted"
              ><span class="grow">Deleted · Read only</span
              ><button class="btn" @click="restore"><AppIcon name="undo" />Restore</button></template
            >
            <span v-else class="hint muted">Choose a note or start a new one.</span>
          </ToolRow>
          <ToolRow v-else>
            <ToolButton name="Undo" hint="Undo task change" icon="undo" :disabled="!planner?.restore" @click="planner?.undo()" />
            <ToolButton name="Redo task change" icon="redo" :disabled="!planner?.repeatMove" @click="planner?.redo()" />
            <span class="separator" />
            <label class="pick" :class="{ set: taskFolder }" title="Folder"
              ><AppIcon name="folder" :size="18" />
              <select aria-label="Task folder" v-model="taskFolder">
                <option value="">All folders</option>
                <option v-for="[name] in groups.folders" :key="name">{{ name }}</option>
              </select>
            </label>
            <label class="pick" :class="{ set: taskTag }" title="Tag"
              ><AppIcon name="tag" :size="18" />
              <select aria-label="Task tag" v-model="taskTag">
                <option value="">All tags</option>
                <option v-for="[name] in groups.tags" :key="name">{{ name }}</option>
              </select>
            </label>
            <label class="pick" :class="{ set: priority }" title="Priority"
              ><AppIcon name="flag" :size="18" />
              <select v-model="priority" aria-label="Task priority">
                <option value="">All priorities</option>
                <option value="high">High</option>
                <option value="normal">Normal</option>
                <option value="low">Low</option>
              </select>
            </label>
            <span v-if="view !== 'Today'" class="separator" />
            <ToolButton
              v-if="view === 'Board'"
              name="Calendar beside"
              hint="Show the calendar beside the board"
              icon="calendar"
              :on="beside"
              @click="beside = !beside"
            />
            <template v-else-if="view === 'Calendar'">
              <button class="btn quiet" :aria-pressed="period === 'Month'" @click="period = 'Month'">
                <AppIcon name="calendar" :size="18" />Month
              </button>
              <button class="btn quiet" :aria-pressed="period === 'Week'" @click="period = 'Week'">
                <AppIcon name="week" :size="18" />Week
              </button>
            </template>
            <span class="grow" />
            <ToolGroup :rank="1" :line="false">
              <ToolButton name="Refresh" hint="Read the notes again" icon="retry" @click="planner?.refresh()" />
              <ToolButton name="Import calendar" icon="import" @click="planner?.importCalendar()" />
              <ToolButton name="Export calendar" icon="export" @click="planner?.exportCalendar()" />
            </ToolGroup>
          </ToolRow>
        </template>
      </StudioHeader>
      <Planner
        v-if="view !== 'Notes'"
        ref="planner"
        :view="view"
        :period="period"
        :search="taskSearch"
        :priority="priority"
        :tag="taskTag"
        :folder="taskFolder"
        :beside="beside"
        @open="open"
        @listed="books = $event"
      />
      <div v-show="view === 'Notes'" class="regions" :data-region="region" :aria-busy="busy">
        <p class="sr narrow" role="status">
          {{
            region === 'menu'
              ? 'Folders and tags'
              : region === 'list'
                ? 'Note list'
                : note
                  ? 'Editing ' + nameOf(note)
                  : 'Read-only note'
          }}
        </p>
        <nav ref="places" class="scroll" aria-label="Browse notes">
          <button
            v-for="group in categories"
            :key="group.label"
            class="row"
            :aria-label="group.label"
            :aria-current="!folder && !tag && filter === group.label"
            @click="choose(group.label)"
          >
            <AppIcon :name="group.icon" :size="17" /><span class="clip grow">{{
              group.label === 'All' ? 'All notes' : group.label
            }}</span
            ><span>{{ countFor(group.label) }}</span>
          </button>
          <h3 class="muted">Folders</h3>
          <button
            v-for="[item, total] of groups.folders"
            :key="item"
            class="row"
            :aria-current="folder === item"
            @click="chooseFolder(item)"
          >
            <AppIcon name="folder" :size="17" /><span class="clip grow">{{ item }}</span
            ><span>{{ total }}</span>
          </button>
          <button class="row" :aria-current="filter === 'Daily pages'" @click="choose('Daily pages')">
            <AppIcon name="folder" :size="17" /><span class="clip grow">Daily pages</span
            ><span>{{ countFor('Daily pages') }}</span>
          </button>
          <h3 v-if="groups.tags.size" class="muted">Tags</h3>
          <button
            v-for="[item, total] in groups.tags"
            :key="item"
            class="row"
            :aria-label="item"
            :aria-current="tag === item"
            @click="choose('All', item)"
          >
            <AppIcon name="tag" :size="17" /><span class="clip grow">{{ item }}</span
            ><span>{{ total }}</span>
          </button>
          <h3 v-if="searches.length" class="muted">Saved searches{{ notebookKey ? '' : ' · this session' }}</h3>
          <div class="row saved" v-for="(q, i) in searches" :key="q">
            <button
              class="clip grow"
              :aria-label="'Search for ' + q"
              @click="
                resetList();
                query = q;
                region = 'list';
              "
            >
              {{ q }}</button><button
              class="icon-btn"
              :aria-label="'Remove saved search for ' + q"
              :disabled="writingSearch"
              @click="updateSearches(searches.filter((_, index) => index !== i))"
            >
              <AppIcon name="close" :size="14" />
            </button>
          </div>
        </nav>
        <section class="inbox" aria-label="Note list">
          <h2 class="row" v-if="query || tag || folder || filter !== 'All'">
            <button
              type="button"
              class="btn quiet"
              v-if="query.trim()"
              :disabled="writingSearch || searches.includes(query.trim())"
              @click="saveSearch"
            >
              Save search
            </button>
            <span class="clip grow">{{ folder || tag || filter }}</span><span class="hint muted" role="status">{{
              finding ? 'Searching…' : shown.length
            }}</span>
          </h2>
          <p v-if="searchMessage" class="hint" role="status">{{ searchMessage }}</p>
          <NoticeLine v-if="searchError" tone="failed" :message="searchError" :action="{ label: 'Search again', run: find }" />
          <ContextMenu ref="rowMenu" label="Note" />
          <div ref="list" class="scroll" aria-label="Notes">
            <button
              v-for="item in shown.slice(0, count)"
              :key="item.id"
              class="entry"
              :aria-label="nameOf(item)"
              :aria-current="(note || deleted)?.id === item.id"
              :aria-description="[item.pinned ? 'Pinned' : '', times.get(item.id), item.text].filter(Boolean).join('. ')"
              :disabled="busy"
              @click="open(item.id)"
              @contextmenu="noteMenu($event, item)"
              @keydown="noteMenuKey($event, item)"
            >
              <strong class="row"
                ><AppIcon v-if="item.pinned" name="pin" :size="14" /><span class="clip">{{ nameOf(item) }}</span></strong
              >
              <span class="clip">{{ item.text || 'Empty note' }}</span>
              <span class="row when"
                ><time class="muted">{{ relative(today(new Date(item.modified))) }}</time
                ><span class="alarm clip" v-if="times.get(item.id)"
                  ><AppIcon name="history" :size="14" /> {{ times.get(item.id) }}</span
                ></span
              >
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
        <article :inert="busy" :aria-label="note ? nameOf(note) : deleted ? 'Deleted note' : 'Note'">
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
            ref="reminder"
            v-if="reminders"
            :note="note ?? null"
            :save="save"
            @due="due = $event"
            @done="done = $event"
          />
          <template v-if="note && desk">
            <NotePreview v-if="preview" :key="desk.session" :desk="desk" @edit="switchMode" />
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
            <button type="button" class="btn quiet add-item" @click="addItem">
              <AppIcon name="plus" :size="16" />Add an item
            </button>
            <p v-if="!preview" class="leave muted">Press Esc to return to the note controls.</p>
          </template>
          <div v-else-if="deleted" class="deleted scroll selectable">
            <h2>{{ nameOf(deleted) }}</h2>
            <p>{{ deleted.text }}</p>
          </div>
          <EmptyScreen v-else sentence="Open a note or choose New note to start writing." />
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
      <StatusBar>
        <span v-if="view === 'Notes'" class="row"
          ><span role="status" v-if="note">{{
            failure ? 'Could not save' : saving ? 'Saving…' : dirty ? 'Unsaved' : note.id ? 'Saved' : 'New note'
          }}</span>
          <span class="clip notebook-status">Markdown files in {{ books?.folderName || 'your notebook' }}</span></span
        >
        <span v-else>Tasks come from your notes. A tick here is a tick there.</span>
        <template #right><span class="clip">QuireHut reminds you while it is running.</span></template>
      </StatusBar>
    </template>
  </section>
</template>
<style scoped>
.notes-workspace {
  container-type: inline-size;
  display: flex;
  flex: 1;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  min-width: 0;
  background: var(--canvas);
}
.notebook-status {
  max-width: min(38vw, 460px);
}
[role='status'] + .notebook-status {
  border-left: 1px solid var(--line);
  padding-left: 14px;
}
.add-item {
  align-self: flex-start;
  margin-inline: 24px;
  color: var(--muted);
}
nav button {
  text-align: left;
}
.saved button {
  width: auto;
}
.alarm {
  color: var(--warn);
  display: flex;
  align-items: center;
  font-size: 12px;
  gap: 4px;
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
  font-size: 13px;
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
.entry .clip:not(.alarm) {
  font-size: 14px;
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
  padding-inline: max(0px, calc((100% - 708px) / 2));
  --reading: 100%;
}
.narrow,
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
  margin-top: 28px;
  font: 600 27px/1.3 var(--display);
}
.tags {
  padding: 2px 0 4px;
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
  max-width: 230px;
  min-width: 0;
  width: clamp(128px, 16vw, 230px);
}
.pick {
  display: inline-flex;
  flex: none;
  align-items: center;
  height: 32px;
  padding-left: 6px;
  border-radius: var(--r-s);
}
.pick:hover,
.pick.set {
  background: var(--panel);
}
.pick.set {
  color: var(--accent);
}
.pick select {
  max-width: 128px;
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
.notes-workspace > :deep(.planning) {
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
  .notes-workspace > :deep(.planning) {
    animation: none;
  }
}
@container (max-width:1100px) {
  .modes button {
    padding: 6px 8px;
    gap: 4px;
  }
  .filter {
    width: 128px;
  }
}
@container (max-width:1040px) {
  .pick:not(.set):not(:focus-within) {
    position: relative;
    width: 32px;
  }
  .pick:not(.set):not(:focus-within) select {
    position: absolute;
    inset: 0;
    width: 100%;
    opacity: 0;
  }
}
@container (max-width:900px) {
  .modes {
    gap: 0;
  }
  .modes span {
    display: none;
  }
  .modes button {
    padding: 6px;
  }
  .filter {
    width: 128px;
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
  .narrow {
    display: block;
  }
  .back {
    display: inline-flex;
  }
}
</style>
