<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { NoteFile } from '@/bindings/NoteFile';
import { AppError, call } from '@/lib/bridge';
import AppIcon from '@/components/AppIcon.vue';
import type { MenuEntry, WorkAction } from '@/components/work/action';
import ContextMenu from '@/components/work/ContextMenu.vue';
import EmptyScreen from '@/components/work/EmptyScreen.vue';
import NoticeLine from '@/components/work/NoticeLine.vue';
import StatusBar from '@/components/work/StatusBar.vue';
import StudioHeader from '@/components/work/StudioHeader.vue';
import StudioScene from '@/components/work/StudioScene.vue';
import { written } from '@/lib/markdown/drawings';
import { put } from '@/lib/markdown/text';
import { reminderInput } from '@/lib/sendTo/route';
import { useShortcuts, useVisible } from '@/lib/shortcuts';
import DrawingDialog from '@/markdown/DrawingDialog.vue';
import PasteTable from '@/markdown/PasteTable.vue';
import Planner from '@/notes/board/Planner.vue';
import { readTasks, today } from '@/notes/board/tasks';
import { saveCalendar } from '@/notes/calendar/save';
import TaskTools from '@/notes/board/TaskTools.vue';
import QuickNote from '@/notes/capture/QuickNote.vue';
import ImportNotes from '@/notes/import/ImportNotes.vue';
import LinkPlace from '@/notes/links/LinkPlace.vue';
import { useLinkTarget } from '@/notes/links/target';
import NoteEntries from '@/notes/list/NoteList.vue';
import NotePlaces from '@/notes/list/NotePlaces.vue';
import AskStart from '@/notes/reminders/AskStart.vue';
import { alerts } from '@/notes/reminders/schedule';
import { matchTasks } from '@/notes/reminders/tasks';
import { useRelinking } from '@/notes/links/relinking';
import ReviewLinks from '@/notes/links/ReviewLinks.vue';
import Backlinks from '@/notes/links/Backlinks.vue';
import { linkedNote } from '@/notes/links/follow';
import { byFile, plain, relative } from '@/notes/links/references';
import { useNotes } from '@/notes/list/notes';
import { useSeveral } from '@/notes/list/several';
import { noteMenus, taskMenus, type Studio } from '@/notes/menus';
import { nameOf, notebook, problem, stoppedRestore, touched, useDraft, type NoteList } from '@/notes/notebook';
import OtherVersion from '@/notes/OtherVersion.vue';
import OrganizeNote from '@/notes/OrganizeNote.vue';
import { folderOf } from '@/notes/organize';
import QuietStart from '@/notes/QuietStart.vue';
import VersionHistory from '@/notes/VersionHistory.vue';
import BackupNotes from '@/notes/share/BackupNotes.vue';
import RestoreNotes from '@/notes/share/RestoreNotes.vue';
import TwoVersions from '@/notes/share/TwoVersions.vue';
import ShareNotes from '@/notes/share/ShareNotes.vue';
import { fresh, nextMeeting, own } from '@/notes/templates';
import { contents, useDropped } from '@/notes/write/dropped';
import DroppedFiles from '@/notes/write/DroppedFiles.vue';
import NoteEditor from '@/notes/write/NoteEditor.vue';
import NoteNavigator from '@/notes/write/NoteNavigator.vue';
import NoteTools from '@/notes/write/NoteTools.vue';
import { useWriting } from '@/notes/write/writing';

const props = defineProps<{ id: string; routeSerial?: number; quick?: boolean; newNote?: boolean; noteId?: string }>();
const of = useNotes();
const front = useVisible();
const { books, due, done, query, groups, find, saved, reset } = of;
const draft = useDraft(props.id, (n, before) => {
  saved(n);
  titles.saved(n);
  void matchTasks(n, { before }).catch(() => {});
});
const { note, desk, edit, close, change, save, saving, dirty, failure, tags } = draft;
useLinkTarget(save, (list, added) => {
  books.value = list;
  saved(added);
});

// ---- one thing after the other, never over unsaved words ----
const busy = ref(false),
  error = ref('');
const deleted = shallowRef<NoteFile>();
const region = ref<'menu' | 'list' | 'editor'>('menu');
let retry = () => {};
let reroute = false;
const root = useTemplateRef<HTMLElement>('root');
async function run(action: () => Promise<void>, focus = false) {
  if (busy.value) return;
  busy.value = true;
  error.value = '';
  try {
    if (!(await save())) {
      region.value = 'editor';
      return;
    }
    await titles.follow();
    if (dirty.value || draft.theirs.value) return;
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
      // A menu that was opened in the meantime would close if the text took the focus.
      if (!root.value?.querySelector('.studio-head .titles [aria-expanded="true"]')) writing.focus();
    }
  }
}
const relinked = ref('');
const count = (n: number) => (n === 1 ? '1 note' : n + ' notes');
const titles = useRelinking({
  draft,
  list: () => books.value,
  async told(changed, failed) {
    relinked.value =
      (changed.length ? 'Links in ' + count(changed.length) + ' have the new title.' : '') +
      (failed ? ' ' + count(failed) + ' could not be changed and still have the old title.' : '');
    if (changed.length || books.value?.fileNames) books.value = await notebook<NoteList>({ act: 'list' });
  },
  failed(e, again) {
    error.value = problem(e);
    retry = again;
  },
});
/** Saves what is open, also when its title is still being written. */
async function saveAll() {
  if (await save()) await titles.follow();
}
const several = useSeveral(of, run, async () => {
  if (note.value?.id && !books.value?.notes.some((n) => n.id === note.value?.id)) close();
  await draft.look();
});
const comparing = ref(true);
watch(draft.theirs, () => (comparing.value = true));
const organizing = ref<'folder' | 'tag'>();
function organizeSeveral(name: string) {
  const kind = organizing.value;
  organizing.value = undefined;
  void (kind === 'tag' ? several.addTag(name) : several.move(name));
}
/** Another program may have worked in the folder while this window was not in front. */
let looking = false;
async function lookAgain() {
  if (looking || busy.value || view.value !== 'Notes' || !books.value || document.hidden) return;
  looking = true;
  try {
    await draft.look();
    const list = await notebook<NoteList>({ act: 'list' });
    if (!busy.value && !draft.dirty.value && !draft.saving.value) books.value = list;
  } catch {
    // The next save or click says what is wrong.
  } finally {
    looking = false;
  }
}
watch(touched, () => void lookAgain());
const writing = useWriting({
  desk,
  run,
  failed(message, again) {
    error.value = message;
    if (again) retry = again;
  },
});
const { preview, drawing, pasteError, pasteText, insert, putPaste, putTable } = writing;

// ---- opening ----
const editor = useTemplateRef<InstanceType<typeof NoteEditor>>('editor');
/** A new note that was left without a word is not kept. */
const forgotten = () => {
  const n = note.value;
  const used = n && (n.title || n.text.trim() || n.tags.length || n.links.length || n.pinned);
  return n?.id && draft.made.value && !used && !alerts.value.some((r) => r.note === n.id) ? n : undefined;
};
async function show(id?: string) {
  pasteError.value = '';
  const empty = forgotten();
  const file = id ? await notebook<NoteFile>({ act: 'read', id }) : undefined;
  if (file && books.value?.deleted.some((n) => n.id === file.id)) {
    close();
    deleted.value = file;
  } else {
    await edit(file);
    titles.opened();
    deleted.value = undefined;
    preview.value = false;
  }
  if (empty && empty.id !== id) {
    await notebook({ act: 'delete', id: empty.id, revision: empty.revision });
    books.value = await notebook<NoteList>({ act: 'list' });
  }
}
function open(id?: string) {
  return run(async () => {
    await show(id);
    view.value = 'Notes';
    if (!id) reset();
    region.value = 'editor';
  }, true);
}
const backlinks = ref(false);
watch(desk, () => (backlinks.value = false));
function jump(id: string, revision: string, at: number) {
  backlinks.value = false;
  void run(async () => {
    await show(id);
    if (note.value?.revision === revision && desk.value) desk.value.selection.value = { start: at, end: at };
    else relinked.value = 'This note changed. Check the heading again.';
  }, true);
}
function follow(address: string, wiki: boolean) {
  void run(async () => {
    if (!note.value) return;
    const list = await notebook<NoteList>({ act: 'list' });
    books.value = list;
    const file = relative(address);
    const target = wiki ? linkedNote(address, note.value, list.notes) : file && byFile(list, file.name);
    if (!target) {
      relinked.value = 'No single note matches this link. Check its name in this notebook.';
      return;
    }
    if (target.id !== note.value.id) await show(target.id);
    const hash = address.indexOf('#');
    if (hash < 0 || !desk.value) return;
    let fragment = address.slice(hash + 1);
    try {
      fragment = decodeURIComponent(fragment);
    } catch {
      /* Look for the literal heading. */
    }
    const headings = desk.value.headings.value;
    const anchors = headings.filter((h) => plain(h.anchor) === plain(fragment));
    const matches = anchors.length ? anchors : headings.filter((h) => plain(h.words) === plain(fragment));
    if (matches.length !== 1) relinked.value = 'No single heading matches this link.';
    else {
      const at = desk.value.ahead(matches[0]!.start, false);
      desk.value.selection.value = { start: at, end: at };
    }
  }, true);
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
    const last = await of.preferences(books.value);
    if (quickOpen.value) return;
    if (props.newNote || props.noteId) reroute = true;
    else if (last) await show(last);
    await titles.resume(books.value.notes);
  });
}
watch(() => note.value?.id, of.rememberNote);
const notebookGeneration = ref(0);
function switchFolder() {
  void run(async () => {
    const listing = await notebook<NoteList | null>({ act: 'choose' });
    if (!listing) return;
    close();
    deleted.value = undefined;
    books.value = listing;
    notebookGeneration.value++;
    const last = await of.preferences(listing);
    taskTag.value = taskFolder.value = '';
    reset();
    region.value = 'menu';
    if (last) await show(last);
  });
}
function refreshed() {
  void run(async () => {
    // A restore can have changed the open note itself.
    await draft.look();
    const listing = await notebook<NoteList>({ act: 'list' });
    books.value = listing;
    if (note.value?.id && !listing.notes.some((n) => n.id === note.value?.id)) close();
    reset();
    if (!note.value && listing.notes[0]) await show(listing.notes[0].id);
  });
}

// ---- the four views ----
const modes = ['Notes', 'Today', 'Board', 'Calendar'] as const;
type Mode = (typeof modes)[number];
const view = ref<Mode>('Notes');
const planner = useTemplateRef<InstanceType<typeof Planner>>('planner');
const taskSearch = ref(''),
  taskTag = ref(''),
  taskFolder = ref(''),
  priority = ref(''),
  beside = ref(true),
  period = ref<'Week' | 'Month'>('Month');
const countLabel = computed(() => {
  const n = books.value?.notes.length ?? 0,
    tasks = planner.value?.count ?? 0;
  if (view.value === 'Notes') return n + (n === 1 ? ' note' : ' notes') + ' on this computer';
  return planner.value?.loading ? 'Reading tasks…' : tasks + (tasks === 1 ? ' open task' : ' open tasks');
});
function switchTo(next: Mode) {
  sharing.value = undefined;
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

// ---- what a person does with a note ----
const howSaved = ref(!!props.newNote),
  startup = ref(false),
  versions = ref(false),
  linkOpen = ref(false),
  organize = ref(false),
  quickOpen = ref(!!props.quick);
const capture = useTemplateRef<InstanceType<typeof QuickNote>>('capture'),
  organizer = useTemplateRef<InstanceType<typeof ImportNotes>>('organizer'),
  pictureInput = useTemplateRef<HTMLInputElement>('pictureInput');
function create() {
  if (view.value !== 'Notes') {
    planner.value?.create();
    return;
  }
  void open();
}
function template(title: string, text: string, tags: string[] = []) {
  if (Array.from(title).length > 240 || new TextEncoder().encode(text).length > 2 << 20) {
    relinked.value = 'The filled template is too long. Shorten its title or text and try again.';
    return;
  }
  void run(() => begin(title, text, tags), true);
}
async function begin(title: string, text: string, tags: string[] = []) {
  await show();
  reset();
  region.value = 'editor';
  desk.value?.edit(put(0, 0, text));
  draft.tags.value = tags.join(', ');
  change({ title, tags });
}
/** The dated tasks of this note, such as those of a meeting, for a calendar on this computer. */
function noteCalendar() {
  void run(async () => {
    const own = note.value;
    if (!own?.id) return;
    try {
      const file = await notebook<NoteFile>({ act: 'read', id: own.id });
      const same = async () => (await notebook<NoteFile>({ act: 'read', id: own.id })).revision === file.revision;
      relinked.value = (await saveCalendar(readTasks(file), nameOf(file) + '.ics', same)) ?? '';
    } catch (e) {
      relinked.value = e instanceof Error && !(e instanceof AppError) ? e.message : problem(e);
    }
  });
}
async function like(id: string, date?: string) {
  let from: ReturnType<typeof fresh> | undefined;
  await run(async () => {
    from = fresh(await notebook<NoteFile>({ act: 'read', id }), date);
  });
  if (from) template(from.title, from.text, from.tags);
}
function dailyTemplate() {
  const current = note.value;
  if (!current) return;
  const key = 'daily-template',
    on = current.tags.includes(key);
  if (!on && books.value?.notes.some((n) => n.id !== current.id && n.tags.includes(key))) {
    relinked.value = 'Another note is the daily template. Remove its daily-template tag first.';
    return;
  }
  const updated = on ? current.tags.filter((t) => t !== key) : [...current.tags, key];
  tags.value = updated.join(', ');
  change({ tags: updated });
}
function daily() {
  const date = today();
  const id = books.value?.notes.find((n) => n.title === date && !n.tags.includes('daily-template'))?.id;
  if (id) return void open(id);
  const choices = books.value?.notes.filter((n) => n.tags.includes('daily-template')) ?? [];
  if (choices.length > 1) relinked.value = 'More than one note has the daily-template tag. Keep it on one note and try again.';
  else if (choices[0]) void like(choices[0].id, date);
  else template(date, '## Today\n\n- [ ] \n\n## Notes\n\n');
}
function meeting() {
  const text = desk.value && nextMeeting(desk.value.lines);
  const title = 'Meeting · ' + today();
  if (!text) {
    relinked.value = 'No open actions. Add unchecked items under an Actions heading first.';
    return;
  }
  void run(async () => {
    // Asking twice must not bring every action a second time.
    const wanted = tasksIn(text);
    for (const { id } of books.value?.notes.filter((n) => n.title === title) ?? []) {
      const there = tasksIn((await notebook<NoteFile>({ act: 'read', id })).text);
      if (!wanted.every((t) => there.includes(t))) continue;
      if (id !== note.value?.id) await show(id);
      relinked.value = 'These actions are already in the meeting note of today.';
      return;
    }
    await begin(title, text);
  }, true);
}
const tasksIn = (text: string) => readTasks({ id: '', title: '', revision: '', text }).map((t) => t.title);
function quickNote() {
  quickOpen.value = true;
  void nextTick(() => capture.value?.focus());
}
function captured(n: NoteFile, list: NoteList) {
  books.value = list;
  saved(n);
  quickOpen.value = false;
  reset();
  void open(n.id);
}
function history() {
  void run(async () => {
    versions.value = !!note.value?.id;
  });
}
function restored(value: NoteFile) {
  versions.value = false;
  saved(value);
  void open(value.id).then(titles.follow);
}
function restoredParagraph() {
  versions.value = preview.value = false;
  region.value = 'editor';
  void nextTick(writing.focus);
}
function applyFolder(name: string) {
  organize.value = false;
  if (!note.value) return;
  const keep = note.value.tags.filter((tag) => !tag.startsWith('folder/'));
  if (name) keep.push('folder/' + name);
  tags.value = keep.join(', ');
  change({ tags: keep });
}
function link(raw: string) {
  linkOpen.value = false;
  if (!note.value || note.value.links.length >= 100) return false;
  change({ links: [...note.value.links, raw] });
  return true;
}
const remind = () => void editor.value?.reminder?.open();
watch(
  [reminderInput, () => note.value?.id, () => editor.value?.reminder, busy],
  () => {
    const input = reminderInput.value,
      reminder = editor.value?.reminder;
    if (!input || busy.value || input.id !== note.value?.id || !reminder) return;
    reminderInput.value = undefined;
    void reminder.open(input.key, input.task);
  },
  { flush: 'post' },
);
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
    if (document.activeElement === document.body) focusResult();
  });
}
function restore() {
  void run(async () => {
    if (!deleted.value) return;
    const result = await notebook<NoteFile>({ act: 'restore', id: deleted.value.id });
    deleted.value = undefined;
    reset();
    books.value = await notebook<NoteList>({ act: 'list' });
    await show(result.id);
  });
}

// ---- where the keyboard is ----
const search = useTemplateRef<HTMLInputElement>('search'),
  places = useTemplateRef<InstanceType<typeof NotePlaces>>('places'),
  entries = useTemplateRef<InstanceType<typeof NoteEntries>>('entries'),
  tools = useTemplateRef<InstanceType<typeof NoteTools>>('tools');
function focusResult() {
  if (!entries.value?.focus()) search.value?.focus();
}
function focusSearch() {
  region.value = 'list';
  void nextTick(() => search.value?.focus());
}
function chosen() {
  region.value = 'list';
  void nextTick(focusResult);
}
function back() {
  if (region.value === 'editor') {
    region.value = 'list';
    void nextTick(focusResult);
  } else {
    region.value = 'menu';
    query.value = '';
    void nextTick(() => places.value?.focus());
  }
}

// ---- menus ----
const navigation = ref<'find' | 'outline'>();
watch(desk, () => (navigation.value = undefined));
function navigate(mode: 'find' | 'outline') {
  if (busy.value || !desk.value || preview.value || view.value !== 'Notes' || sharing.value?.pages) return;
  region.value = 'editor';
  navigation.value = mode;
}
function returnToNote() {
  navigation.value = undefined;
  void nextTick(writing.focus);
}
/** The notes that are printed or saved in another format. */
const sharing = shallowRef<{ notes: string[]; pages: boolean }>();
const share = (pages: boolean, ids?: string[]) =>
  void run(async () => {
    const list = ids ?? (note.value?.id ? [note.value.id] : []);
    if (list.length) sharing.value = { notes: list, pages };
  });
const backingUp = ref(false);
const restorer = useTemplateRef<InstanceType<typeof RestoreNotes>>('restorer');
/** Notes that another program left a second file of. One pair at a time is looked at. */
const pairs = computed(() => {
  const list = books.value;
  return Object.entries(list?.doubles ?? {}).flatMap(([second, first]) => {
    const found = list?.notes.find((n) => n.id === first);
    return found && list?.notes.some((n) => n.id === second) ? [{ first, second, title: nameOf(found) }] : [];
  });
});
/** A restore that was stopped is said until a person has seen it. */
const stopped = computed(() => books.value?.restore);
const stoppedKey = computed(() => JSON.stringify(stopped.value));
const seenRestore = ref<string>();
const pair = shallowRef<{ first: string; second: string }>();
function chosenVersion(id: string) {
  pair.value = undefined;
  void run(async () => {
    books.value = await notebook<NoteList>({ act: 'list' });
    if (query.value) find();
    await show(id);
    region.value = 'editor';
  });
}
const studio: Studio = {
  like,
  templates: () => own(books.value?.notes ?? []).map((n) => ({ id: n.id, title: nameOf(n) })),
  share,
  backup: () =>
    void run(async () => {
      if (!error.value) backingUp.value = true;
    }),
  restore: (undo) => restorer.value?.open(undo),
  undoRestore: () => !!restorer.value?.batch,
  calendar: noteCalendar,
  create: () => create(),
  quick: quickNote,
  history,
  folder: switchFolder,
  importNotes: (undo) => organizer.value?.open(undo),
  undoImport: () => !!organizer.value?.batch,
  search: focusSearch,
  navigate,
  picture: () => pictureInput.value?.click(),
  atPicture: () => !!editor.value?.photo?.there,
  pictureTools: () => void editor.value?.photo?.enter(),
  file: () => void pickFiles(),
  place: () => (linkOpen.value = true),
  template,
  daily,
  dailyTemplate,
  meeting,
  organize: () => (organize.value = true),
  remind,
  remove,
  startup: () => (startup.value = true),
};
const menus = computed(() => {
  const views: WorkAction[] = modes.map((name) => ({ label: name, run: () => switchTo(name) }));
  return view.value === 'Notes'
    ? noteMenus({ ...draft, save: () => saveAll().then(() => true) }, writing, of, studio, views)
    : taskMenus(planner.value, studio, views);
});
const rowMenu = useTemplateRef<InstanceType<typeof ContextMenu>>('rowMenu');
/** What a right click on a note offers. Each entry opens the note first, so that unsaved words are kept as always. */
function noteMenu(event: MouseEvent | KeyboardEvent, item: NoteList['notes'][number]) {
  const first = (then: () => void) => async () => {
    if (note.value?.id !== item.id) await open(item.id);
    if (note.value?.id === item.id) then();
  };
  const entry: MenuEntry = { label: 'Open', icon: 'note', run: () => void open(item.id) };
  const all: MenuEntry[] = books.value?.deleted.some((n) => n.id === item.id)
    ? [entry]
    : [
        entry,
        {
          label: item.pinned ? 'Unpin' : 'Pin',
          icon: 'pin',
          divide: true,
          run: first(() => change({ pinned: !item.pinned })),
        },
        { label: 'Choose several', icon: 'checklist', run: () => several.start(item.id) },
        { label: 'Move to a folder…', icon: 'folder', run: first(studio.organize) },
        { label: 'Remind me…', icon: 'bell', run: first(() => void nextTick(remind)) },
        { label: 'Move to Deleted', icon: 'trash', divide: true, run: first(remove) },
      ];
  void rowMenu.value?.show(event, all);
}

const putWords = (words: string) => (writing.field.value?.put ? writing.field.value.put(words) : insert(words));
const putBlock = (words: string) => void writing.insertBlock(words);
const files = useDropped(front, {
  open: () => view.value === 'Notes' && !!note.value && !preview.value && !sharing.value,
  run,
  put: putWords,
  block: putBlock,
  link,
  said: (message) => (pasteError.value = message),
  async apart(handles) {
    const { token, notes, skipped } = await notebook<{ token: string; notes: unknown[]; skipped: string[] }>({
      act: 'previewImport',
      handles,
    });
    if (notes.length) {
      const { count: made } = await notebook<{ count: number }>({ act: 'import', token });
      books.value = await notebook<NoteList>({ act: 'list' });
      relinked.value = 'Added ' + count(made) + '.';
    }
    const more = skipped.length - 3;
    if (skipped.length)
      pasteError.value =
        (notes.length ? 'Left out: ' : 'No note was added. ') +
        skipped
          .slice(0, 3)
          .map((s) => s.replace(/\.?$/, '.'))
          .join(' ') +
        (more > 0 ? ` And ${more} more.` : '');
  },
});
async function pickFiles() {
  try {
    const chosen = await call('pickFiles', { many: true, kinds: ['file'] });
    if (chosen.length) files.take(chosen);
  } catch (e) {
    error.value = problem(e);
  }
}
/** Puts the words of a linked file under those of the note. */
function wordsOf(handle: string) {
  void run(async () => {
    const { text, leftOut } = await contents(handle);
    putBlock(text.trim());
    if (leftOut.length) pasteError.value = 'Left out: ' + leftOut.slice(0, 3).join(', ');
  }, true);
}
useShortcuts({
  save: () => void saveAll(),
  find: () => (document.activeElement?.closest('.page .finished, .page .source') ? navigate('find') : focusSearch()),
  'md-replace': () => navigate('find'),
  'md-side': () => navigate('outline'),
});
watch(() => props.routeSerial, route);
watch(front, (on) => {
  if (!on) void saveAll();
  else void lookAgain();
});
onMounted(() => {
  start();
  window.addEventListener('focus', lookAgain);
});
onBeforeUnmount(() => window.removeEventListener('focus', lookAgain));
</script>
<template>
  <section ref="root" class="notes notes-workspace" data-studio="notes" aria-label="Notes &amp; Reminders">
    <AskStart />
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
    <NoticeLine
      v-if="draft.theirs.value"
      tone="check"
      message="This note was changed in another program. Your words here are not saved yet."
      :action="{ label: 'Compare', run: () => (comparing = true) }"
    />
    <NoticeLine
      v-if="stopped && stoppedKey !== seenRestore"
      :tone="stopped.state === 'finished' ? 'info' : 'check'"
      :message="stoppedRestore(stopped)"
      :action="
        /waiting|unreadable/i.test(stopped.state)
          ? { label: 'Try again', run: refreshed, disabled: busy }
          : { label: 'Dismiss', run: () => (seenRestore = stoppedKey) }
      "
    />
    <NoticeLine
      v-if="pairs[0] && !pair"
      tone="check"
      :message="
        'Two versions of “' +
        pairs[0].title +
        '” are in the notebook. Both are kept until you choose.' +
        (pairs.length > 1 ? ' ' + (pairs.length - 1) + ' more to look at.' : '')
      "
      :action="{
        label: 'Compare versions',
        run: () => run(async () => void (pair = pairs[0])),
        disabled: busy,
      }"
    />
    <TwoVersions
      v-if="pair"
      :first="pair.first"
      :second="pair.second"
      :names="books?.fileNames ?? {}"
      @close="pair = undefined"
      @done="chosenVersion"
    />
    <NoticeLine v-if="relinked" tone="info" :message="relinked" :action="{ label: 'Dismiss', run: () => (relinked = '') }" />
    <ReviewLinks v-if="titles.review.value" :review="titles.review.value" />
    <Backlinks v-if="backlinks && note" :note="note" @close="backlinks = false" @jump="jump" />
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
        A folder that another program keeps the same on your computers works too. Your files stay on your computer unless you
        choose to send them. When a note was changed on two computers, QuireHut keeps both versions until you choose.
      </p>
    </StudioScene>
    <EmptyScreen v-else-if="!books && busy" kind="loading" sentence="Opening notes…" />
    <template v-else-if="books">
      <NoteNavigator v-if="navigation && desk" :desk="desk" :mode="navigation" @close="returnToNote" />
      <VersionHistory
        v-if="versions && note && desk"
        :note="note"
        :desk="desk"
        @close="versions = false"
        @restored="restored"
        @edited="restoredParagraph"
      />
      <PasteTable v-if="pasteText" :text="pasteText" @close="pasteText = ''" @words="putPaste(pasteText)" @table="putTable" />
      <ImportNotes :key="notebookGeneration" ref="organizer" :save="save" @changed="refreshed" />
      <RestoreNotes
        :key="'restore-' + notebookGeneration"
        ref="restorer"
        :book="of.notebookKey.value"
        :save="save"
        @changed="refreshed"
      />
      <Teleport to="body">
        <BackupNotes
          v-if="backingUp"
          :book="of.notebookKey.value"
          :blocked="dirty || saving || !!draft.theirs.value || quickOpen"
          @close="backingUp = false"
        />
      </Teleport>
      <LinkPlace
        v-if="linkOpen"
        @close="linkOpen = false"
        @add="link"
        @wiki="
          linkOpen = false;
          insert('[[');
        "
      />
      <DroppedFiles
        v-if="files.asking.value"
        :names="files.asking.value.map((f) => f.name)"
        @pick="files.pick"
        @close="files.dismiss()"
      />
      <DrawingDialog
        v-if="drawing && desk"
        :desk="desk"
        @close="drawing = false"
        @put="
          (item) => {
            drawing = false;
            const words = written(item).replace('\u0001', '');
            putBlock(words);
          }
        "
      />
      <input
        ref="pictureInput"
        type="file"
        hidden
        accept="image/*"
        multiple
        aria-label="Picture file"
        @change="
          (e) => {
            const el = e.target as HTMLInputElement;
            if (el.files?.length) writing.attach([...el.files]);
            el.value = '';
          }
        "
      />
      <OrganizeNote
        v-if="organize && note"
        :folder="folderOf(note)"
        :folders="groups.folders.keys()"
        @close="organize = false"
        @apply="applyFolder"
      />
      <OrganizeNote
        v-if="organizing"
        folder=""
        :tag="organizing === 'tag'"
        :several="several.ids.value.length"
        :folders="organizing === 'tag' ? groups.tags.keys() : groups.folders.keys()"
        @close="organizing = undefined"
        @apply="organizeSeveral"
      />
      <OtherVersion
        v-if="draft.theirs.value && comparing && note && desk"
        :mine="{ title: note.title, text: desk.lines.all() }"
        :theirs="draft.theirs.value"
        :busy="saving"
        @close="comparing = false"
        @keep="draft.settle($event).then(() => writing.focus())"
      />
      <ContextMenu ref="rowMenu" label="Note" />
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
          <NoteTools
            v-if="view === 'Notes' && !sharing?.pages"
            ref="tools"
            :region="region"
            :note="note"
            :deleted="deleted"
            :desk="desk"
            :writing="writing"
            :dirty="dirty"
            :saving="saving"
            @back="back"
            @place="linkOpen = true"
            @picture="pictureInput?.click()"
            @remind="remind"
            @organize="organize = true"
            @pin="change({ pinned: !note?.pinned })"
            @remove="remove"
            @restore="restore"
            @save="saveAll()"
          />
          <TaskTools
            v-else-if="view !== 'Notes'"
            :of="of"
            v-model:folder="taskFolder"
            v-model:tag="taskTag"
            v-model:priority="priority"
            v-model:beside="beside"
            v-model:period="period"
            :view="view"
            :planner="planner"
            :groups="groups"
          />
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
      <ShareNotes v-if="sharing" :notes="sharing.notes" :pages="sharing.pages" :visible="front" @close="sharing = undefined" />
      <div v-show="view === 'Notes' && !sharing?.pages" class="regions" :data-region="region" :aria-busy="busy">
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
        <NotePlaces ref="places" class="places" :of="of" @chosen="chosen" @searched="region = 'list'" />
        <NoteEntries
          ref="entries"
          class="entries"
          :of="of"
          :several="several"
          :current="(note || deleted)?.id"
          :busy="busy"
          @open="open"
          @menu="noteMenu"
          @organize="organizing = $event ? 'tag' : 'folder'"
          @share="share(true, several.ids.value)"
        />
        <NoteEditor
          ref="editor"
          class="page"
          :draft="draft"
          :writing="writing"
          :notes="books.notes"
          :deleted="deleted"
          :busy="busy"
          @open="open"
          @follow="follow"
          @backlinks="backlinks = true"
          @picture="pictureInput?.click()"
          @file="pickFiles"
          @place="linkOpen = true"
          @remind="remind"
          @renamed="titles.follow()"
          @leave="tools?.focus()"
          @text="wordsOf"
          @due="due = $event"
          @done="done = $event"
        />
      </div>
      <StatusBar>
        <span v-if="view === 'Notes'" class="row"
          ><span role="status" v-if="note">{{
            failure || draft.theirs.value
              ? 'Could not save'
              : saving
                ? 'Saving…'
                : dirty
                  ? 'Unsaved'
                  : note.id
                    ? 'Saved'
                    : 'New note'
          }}</span>
          <span class="clip notebook-status">Markdown files in {{ books?.folderName || 'your notebook' }}</span></span
        >
        <span v-else>Tasks come from your notes. A tick here is a tick there.</span>
        <template #right
          ><span class="clip"
            >Reminders arrive only while QuireHut is running. Nothing appears while it is closed.</span
          ></template
        >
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
  padding-left: 16px;
}
.regions {
  display: grid;
  min-height: 0;
  flex: 1;
  grid-template-columns: 196px minmax(230px, 292px) minmax(0, 1fr);
  grid-template-rows: minmax(0, 1fr);
  grid-template-areas: 'menu list note';
}
.places {
  grid-area: menu;
}
.entries {
  grid-area: list;
}
.page {
  grid-area: note;
}
.narrow {
  display: none;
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
  padding: 4px 12px;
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
    padding: 4px 8px;
    gap: 4px;
  }
  .filter {
    width: 128px;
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
    padding: 8px;
  }
  .filter {
    width: 128px;
  }
}
/* The menus need the room up to here. Below, the header gives them a line of their own. */
@container (max-width:720px) {
  .modes button {
    padding: 4px 4px;
  }
  .filter {
    padding-inline: 8px;
    width: 96px;
  }
}
@container (max-width:640px) {
  .filter {
    width: 200px;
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
  .regions:not([data-region='menu']) .places,
  .regions:not([data-region='list']) .entries,
  .regions:not([data-region='editor']) .page {
    display: none;
  }
  .narrow {
    display: block;
  }
}
</style>
