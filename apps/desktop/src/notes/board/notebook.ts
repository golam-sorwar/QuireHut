import { onBeforeUnmount, onMounted, ref, shallowRef } from 'vue';
import type { NoteFile } from '@/bindings/NoteFile';
import { useVisible } from '@/lib/shortcuts';
import { notebook, problem, saveNote, type NoteList } from '../notebook';
import { report } from '@/lib/store';
import { matchTasks } from '../reminders/tasks';
import { readTasks, update, lineEnd, type Task, type Entry } from './tasks';

interface Way {
  undoing?: boolean;
  /** Takes back what was done here, or does it again. */
  reversed?: boolean;
  renamed?: { from: string; to: string };
}
export function useTasks(listed: (book: NoteList) => void) {
  const tasks = shallowRef<Task[]>([]);
  const notes = shallowRef<NoteFile[]>([]);
  const error = ref(''),
    status = ref(''),
    busy = ref(false),
    loading = ref(false);
  const visible = useVisible();
  let active = true;
  let sequence = 0;
  let refreshTimer: number;
  let undoTimer: number;
  type History = { before: NoteFile; after: NoteFile };
  const restore = shallowRef<History>(),
    repeatMove = shallowRef<History>();
  // A derived index for this view only. Files and their revisions always decide the result.
  let cached = new Map<string, { revision: string; tasks: Task[] }>();
  async function refresh() {
    if (!active || busy.value || loading.value) return;
    loading.value = true;
    const mine = ++sequence;
    try {
      const book = await notebook<NoteList>({ act: 'list' });
      const fresh = new Map<string, { revision: string; tasks: Task[] }>();
      const wanted: string[] = [];
      for (const n of book.notes) {
        const item = cached.get(n.id),
          fact = book.facts?.[n.id];
        if (item?.revision === n.revision) fresh.set(n.id, item);
        // The list knows which notes have tasks. Only those are read.
        else if (!book.facts || fact?.open || fact?.done) wanted.push(n.id);
      }
      const known = (n: NoteFile) => fresh.set(n.id, { revision: n.revision, tasks: readTasks(n) });
      let cursor = 0;
      async function load() {
        while (active && mine === sequence) {
          const id = wanted[cursor++];
          if (id === undefined) return;
          known(await notebook<NoteFile>({ act: 'read', id }));
        }
      }
      if (!book.facts) await Promise.all(Array.from({ length: Math.min(4, wanted.length) }, load));
      else
        while (cursor < wanted.length && active && mine === sequence) {
          // An answer has a limited size, so it can end before the last note that was asked for.
          const some = await notebook<NoteFile[]>({ act: 'readMany', ids: wanted.slice(cursor, cursor + 200) });
          if (!some.length) break;
          some.forEach(known);
          cursor += some.length;
        }
      if (!active || mine !== sequence) return;
      cached = fresh;
      notes.value = book.notes;
      tasks.value = notes.value.flatMap((n) => fresh.get(n.id)?.tasks ?? []);
      listed(book);
    } catch (e) {
      if (mine === sequence) error.value = problem(e);
    } finally {
      if (mine === sequence) loading.value = false;
    }
  }
  function external() {
    if (visible.value && !document.hidden) void refresh();
  }
  onMounted(() => {
    void refresh();
    refreshTimer = window.setInterval(external, 12000);
    window.addEventListener('focus', external);
  });
  onBeforeUnmount(() => {
    active = false;
    sequence++;
    window.clearInterval(refreshTimer);
    window.clearTimeout(undoTimer);
    window.removeEventListener('focus', external);
  });

  /** Gives the saved note. */
  async function write(id: string, make: (n: NoteFile) => NoteFile, how: Way = {}) {
    if (busy.value) return false;
    sequence++;
    loading.value = false;
    busy.value = true;
    error.value = status.value = '';
    try {
      const before: NoteFile = id
        ? await notebook({ act: 'read', id })
        : { id: '', title: '', text: '', revision: '', tags: [], pinned: false, links: [], modified: 0 };
      const output = make(before);
      const after = await saveNote(output);
      void matchTasks(after, { ...how, before }).catch(report);
      if (!active) return after;
      cached.set(after.id, { revision: after.revision, tasks: readTasks(after) });
      window.clearTimeout(undoTimer);
      restore.value = repeatMove.value = undefined;
      if (id && before.id !== after.id && !before.revision.startsWith('import-'))
        status.value = 'Saved as a new note. The original is unchanged.';
      else if (id) {
        if (how.undoing) repeatMove.value = { before, after };
        else {
          restore.value = { before, after };
          undoTimer = window.setTimeout(() => {
            restore.value = undefined;
          }, 5000);
        }
      }
      return after;
    } catch (e) {
      error.value = e instanceof Error ? e.message : problem(e);
      return false;
    } finally {
      busy.value = false;
      await refresh();
    }
  }
  function change(task: Task, changes: Partial<Entry>) {
    const renamed = changes.title === undefined ? undefined : { from: task.title, to: changes.title };
    return write(task.note, (n) => update(n, task, changes), { renamed });
  }
  function append(id: string, title: string, text: string) {
    return write(id, (n) => {
      const end = lineEnd(n.text);
      const addition = text.replace(/\r?\n/g, end);
      return {
        ...n,
        title: n.id ? n.title : title,
        text: n.text + (n.text.length && !/[\n\r]$/.test(n.text) ? end : '') + addition + end,
      };
    });
  }
  function reverse(action: History | undefined, undoing: boolean) {
    if (!action) return;
    return write(
      action.after.id,
      (n) => {
        if (n.revision !== action.after.revision) throw new Error('This note has changed. Open the note to review it.');
        return { ...n, text: action.before.text };
      },
      { undoing, reversed: true },
    );
  }
  const undo = () => reverse(restore.value, true),
    redo = () => reverse(repeatMove.value, false);
  return { redo, repeatMove, tasks, notes, error, status, busy, loading, restore, undo, refresh, change, append };
}
