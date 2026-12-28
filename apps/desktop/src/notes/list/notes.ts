import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { NoteFile } from '@/bindings/NoteFile';
import { alerts } from '../reminders/schedule';
import { notebook, problem, type NoteList } from '../notebook';
import { folderOf, glance, groupsOf, reminderLabel } from '../organize';

const isDaily = (n: NoteFile) => /^\d{4}-\d{2}-\d{2}$/.test(n.title);

/** The notes of the open folder: what is chosen on the left, what is searched for, and what the list shows. */
export function useNotes() {
  const books = shallowRef<NoteList | null>();
  const due = ref<string[]>([]),
    done = ref<string[]>([]);
  const query = ref(''),
    filter = ref('All'),
    tag = ref(''),
    folder = ref(''),
    count = ref(80);
  const matches = shallowRef<NoteList>();
  const finding = ref(false),
    searchError = ref('');
  const groups = computed(() => groupsOf(books.value?.notes ?? []));
  const times = computed(
    () => new Map(alerts.value.filter((r) => r.note && r.state !== 'done').map((r) => [r.note, reminderLabel(r)])),
  );

  // ---- searches that are kept ----
  const searches = ref<string[]>([]),
    searchMessage = ref(''),
    writingSearch = ref(false),
    notebookKey = ref('');
  /** Reads the saved searches of a folder. Gives the note to open first. */
  async function preferences(list: NoteList) {
    notebookKey.value = '';
    searches.value = [];
    searchMessage.value = '';
    try {
      const result = await notebook<{ book: string; searches: string[]; lastNote: string | null }>({ act: 'preferences' });
      if (result?.book) {
        notebookKey.value = result.book;
        searches.value = result.searches;
        return list.notes.find((n) => n.id === result.lastNote)?.id ?? list.notes[0]?.id;
      }
    } catch {
      searchMessage.value = 'Saved searches are unavailable. Reopen this folder to try again.';
    }
    return list.notes[0]?.id;
  }
  function rememberNote(id?: string) {
    if (id && notebookKey.value) void notebook({ act: 'remember', book: notebookKey.value, lastNote: id }).catch(() => {});
  }
  async function updateSearches(next: string[]) {
    if (writingSearch.value) return;
    const key = notebookKey.value;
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
      if (key === notebookKey.value) {
        searches.value = next;
        searchMessage.value = '';
      }
    } catch {
      if (key === notebookKey.value) searchMessage.value = 'Couldn’t save these searches. Check access to your settings.';
    } finally {
      writingSearch.value = false;
    }
  }
  function saveSearch() {
    const value = query.value.trim();
    if (value && !searches.value.includes(value)) void updateSearches([...searches.value, value]);
  }

  // ---- what the list shows ----
  function countFor(label: string) {
    const b = books.value;
    if (!b) return 0;
    if (label === 'All') return b.notes.length;
    if (label === 'Pinned') return b.notes.filter((n) => n.pinned).length;
    if (label === 'Deleted') return b.deleted.length;
    if (label === 'Daily pages') return b.notes.filter(isDaily).length;
    return (label === 'Due' ? due : done).value.length;
  }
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
    if (!text) return;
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
  /** Puts a saved note on top of the list. */
  function saved(n: NoteFile) {
    if (!books.value) return;
    books.value = {
      ...books.value,
      notes: [{ ...n, text: glance(n.title, n.text) }, ...books.value.notes.filter((old) => old.id !== n.id)],
    };
    find();
  }
  function choose(label: string, selectedTag = '', selectedFolder = '') {
    folder.value = selectedFolder;
    filter.value = label;
    tag.value = selectedTag;
  }
  function reset() {
    choose('All');
    query.value = '';
  }
  onBeforeUnmount(() => {
    serial++;
    clearTimeout(searchTimer);
  });
  return {
    books,
    due,
    done,
    query,
    filter,
    tag,
    folder,
    count,
    finding,
    searchError,
    groups,
    times,
    searches,
    searchMessage,
    writingSearch,
    notebookKey,
    preferences,
    rememberNote,
    updateSearches,
    saveSearch,
    countFor,
    shown,
    find,
    saved,
    choose,
    reset,
  };
}
export type Notes = ReturnType<typeof useNotes>;
