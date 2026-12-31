import { onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue';
import type { NoteFile } from '@/bindings/NoteFile';
import type { Reminder } from '@/bindings/Reminder';
import { call } from '@/lib/bridge';
import { useVisible } from '@/lib/shortcuts';
import { notebook, problem, saveNote, type NoteList } from '../notebook';
import { report } from '@/lib/store';
import { matchTasks, ofTask } from '../reminders/tasks';
import { alerts } from '../reminders/schedule';
import { changeWait } from './waiting';
import {
  applyChanges,
  changeLevel,
  readTasks,
  update,
  lineEnd,
  type LevelMove,
  type Task,
  type Entry,
  type TaskEdit,
} from './tasks';

/** The broker looks at the files and tells of each change. This is only for folders that it cannot look through. */
const SELDOM = 5 * 60_000;

interface Way {
  undoing?: boolean;
  together?: boolean;
  indentation?: boolean;
  links?: boolean;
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
    complete = ref(false),
    loading = ref(false);
  const visible = useVisible();
  let active = true;
  let sequence = 0;
  let refreshTimer: number;
  let undoTimer: number;
  type History = { before: NoteFile; after: NoteFile } & Pick<Way, 'together' | 'indentation' | 'links'>;
  const restore = shallowRef<History>(),
    repeatMove = shallowRef<History>();
  /** Notes changed as one reviewed group of several. One Undo brings back all of them. */
  const grouped = shallowRef<History[]>();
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
      const reminded = new Set(alerts.value.map((r) => r.note));
      const known = (n: NoteFile) => {
        fresh.set(n.id, { revision: n.revision, tasks: readTasks(n) });
        if (mine === sequence && reminded.has(n.id)) void matchTasks(n, { external: true }).catch(report);
      };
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
      complete.value =
        !book.unread &&
        wanted.every((id) => fresh.has(id)) &&
        book.notes.every((n) => !fresh.has(n.id) || fresh.get(n.id)?.revision === n.revision);
      return complete.value;
    } catch (e) {
      if (mine === sequence) {
        complete.value = false;
        error.value = problem(e);
      }
    } finally {
      if (mine === sequence) loading.value = false;
    }
  }
  /** Something changed while these tasks could not be read again. */
  let late = false;
  function external() {
    if (!visible.value || document.hidden || busy.value || loading.value) late = true;
    else {
      late = false;
      void refresh();
    }
  }
  function catchUp() {
    if (late) external();
  }
  watch([visible, busy, loading], catchUp);
  onMounted(() => {
    void refresh();
    refreshTimer = window.setInterval(external, SELDOM);
    window.addEventListener('focus', external);
    window.addEventListener('notebook-changed', external);
    document.addEventListener('visibilitychange', catchUp);
  });
  onBeforeUnmount(() => {
    active = false;
    sequence++;
    window.clearInterval(refreshTimer);
    window.clearTimeout(undoTimer);
    window.removeEventListener('focus', external);
    window.removeEventListener('notebook-changed', external);
    document.removeEventListener('visibilitychange', catchUp);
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
      if (how.together || how.links) {
        // Alarm records live outside the note. A single note undo cannot restore them atomically.
        if (before.revision.startsWith('import-')) throw new Error('Save the imported note before changing several tasks.');
        const stored = (await call('reminders', { ask: { act: 'list' } })) as Reminder[] | null;
        if (!stored) throw new Error('The reminders could not be checked. Try again.');
        const reminders = [...stored, ...alerts.value].filter((r) => r.note === id && ofTask(r));
        if (reminders.length) {
          if (how.together) throw new Error('In notes with task reminders, change one task at a time.');
          // Never detach an older reminder, or undo an id that acquired a reminder after the edit.
          for (const version of [before, output]) {
            const ids = new Set(
              readTasks(version)
                .filter((t) => t.taskId)
                .map((t) => 'task-line-' + t.taskId),
            );
            if (reminders.some((r) => !ids.has(r.id))) throw new Error('A reminder could lose its task. Review the note first.');
          }
        }
      }
      const after = await saveNote(output);
      // Undoing a change of level or link must not reopen an alert the person ended separately.
      if (!how.together && !how.indentation && !how.links) void matchTasks(after, { ...how, before }).catch(report);
      if (!active) return after;
      cached.set(after.id, { revision: after.revision, tasks: readTasks(after) });
      window.clearTimeout(undoTimer);
      restore.value = repeatMove.value = grouped.value = undefined;
      if (id && before.id !== after.id && !before.revision.startsWith('import-'))
        status.value = 'Saved as a new note. The original is unchanged.';
      else if (id) {
        const history = { before, after, together: how.together, indentation: how.indentation, links: how.links };
        if (how.undoing) repeatMove.value = history;
        else {
          restore.value = history;
          if (!how.together)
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
  function level(task: Task, move: LevelMove) {
    return write(task.note, (n) => changeLevel(n, task, move), { indentation: true });
  }
  function waitOn(task: Task, target: Task | null) {
    return write(task.note, (n) => changeWait(n, task, target), { links: true });
  }
  /** One reviewed apply of several checked lines. Notes that are several get one group Undo. */
  async function together(edits: TaskEdit[]) {
    if (new Set(edits.map((edit) => edit.task.note)).size > 1) return several(edits);
    const id = edits[0]?.task.note;
    if (!id) return false;
    return write(id, (n) => applyChanges(n, edits), { together: true });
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
      { undoing, reversed: true, together: action.together, indentation: action.indentation, links: action.links },
    );
  }
  /** Whether a change of several lines can go ahead on a note with task reminders: only when it provably leaves every
   * reminder its own line. Alerts that a line owns by its id keep that line, so no edited line may carry such an id and
   * no reminder id may disappear. Alerts matched another way cannot be proven, so they keep the one-task rule. */
  function keepsReminders(before: NoteFile, output: NoteFile, edits: TaskEdit[], stored: Reminder[]) {
    const reminders = [...stored, ...alerts.value].filter((r) => r.note === before.id && ofTask(r));
    if (!reminders.length) return true;
    if (!reminders.every((r) => r.id.startsWith('task-line-'))) return false;
    if (edits.some((edit) => edit.task.taskId && reminders.some((r) => r.id === 'task-line-' + edit.task.taskId))) return false;
    const marked = (n: NoteFile) =>
      new Set(
        readTasks(n)
          .filter((t) => t.taskId)
          .map((t) => 'task-line-' + t.taskId),
      );
    const ids = marked(before);
    const out = marked(output);
    return !reminders.some((r) => !ids.has(r.id)) && [...ids].every((id) => out.has(id));
  }

  /** Applies reviewed edits to several notes as one group. Every note is checked against its latest saved words before
   * the first one is written, and a stop in between takes back the notes that were already written. */
  async function several(edits: TaskEdit[]) {
    const groups = new Map<string, TaskEdit[]>();
    for (const edit of edits) {
      const list = groups.get(edit.task.note);
      if (list) list.push(edit);
      else groups.set(edit.task.note, [edit]);
    }
    if (busy.value || !groups.size) return false;
    sequence++;
    loading.value = false;
    busy.value = true;
    error.value = status.value = '';
    try {
      const stored = (await call('reminders', { ask: { act: 'list' } })) as Reminder[] | null;
      if (!stored) throw new Error('The reminders could not be checked. Try again.');
      const plan: { before: NoteFile; output: NoteFile }[] = [];
      for (const [id, list] of groups) {
        const before = await notebook<NoteFile>({ act: 'read', id });
        if (before.revision.startsWith('import-')) throw new Error('Save the imported note before changing several tasks.');
        const output = applyChanges(before, list);
        if (!keepsReminders(before, output, list, stored))
          throw new Error('In notes with task reminders, change one task at a time.');
        plan.push({ before, output });
      }
      const done: History[] = [];
      try {
        for (const { before, output } of plan) {
          const after = await saveNote(output);
          done.push({ before, after, together: true });
          cached.set(after.id, { revision: after.revision, tasks: readTasks(after) });
        }
      } catch (e) {
        for (const { before, after } of [...done].reverse())
          if (after.id === before.id) await saveNote({ ...after, text: before.text }).catch(() => {});
        throw e;
      }
      if (!active) return true;
      window.clearTimeout(undoTimer);
      restore.value = repeatMove.value = undefined;
      grouped.value = done;
      return true;
    } catch (e) {
      error.value = e instanceof Error ? e.message : problem(e);
      return false;
    } finally {
      busy.value = false;
      await refresh();
    }
  }

  /** Takes back a group of notes. Every note is checked before the first one is written, so a refused Undo changes
   * nothing, and a reminder that arrived since keeps its line or stops the Undo. */
  async function undoGroup() {
    const history = grouped.value;
    if (!history?.length || busy.value) return false;
    sequence++;
    loading.value = false;
    busy.value = true;
    error.value = status.value = '';
    try {
      const stored = (await call('reminders', { ask: { act: 'list' } })) as Reminder[] | null;
      if (!stored) throw new Error('The reminders could not be checked. Try again.');
      const plan: { before: NoteFile; after: NoteFile }[] = [];
      for (const step of history) {
        const now = await notebook<NoteFile>({ act: 'read', id: step.after.id });
        if (now.revision !== step.after.revision) throw new Error('This note has changed. Open the note to review it.');
        if (!keepsReminders(step.after, { ...now, text: step.before.text }, [], stored))
          throw new Error('A reminder could lose its task. Open the note to review it.');
        plan.push({ before: step.before, after: now });
      }
      for (const { before, after } of plan) {
        const saved = await saveNote({ ...after, text: before.text });
        cached.set(saved.id, { revision: saved.revision, tasks: readTasks(saved) });
      }
      if (!active) return true;
      window.clearTimeout(undoTimer);
      restore.value = repeatMove.value = grouped.value = undefined;
      return true;
    } catch (e) {
      error.value = e instanceof Error ? e.message : problem(e);
      return false;
    } finally {
      busy.value = false;
      await refresh();
    }
  }
  const undo = () => (grouped.value ? undoGroup() : reverse(restore.value, true)),
    redo = () => reverse(repeatMove.value, false);
  return {
    redo,
    repeatMove,
    grouped,
    tasks,
    notes,
    error,
    status,
    busy,
    complete,
    loading,
    restore,
    undo,
    refresh,
    change,
    level,
    waitOn,
    together,
    append,
  };
}
