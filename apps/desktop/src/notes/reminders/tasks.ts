import type { NoteFile } from '@/bindings/NoteFile';
import type { Reminder } from '@/bindings/Reminder';
import { readTasks, update, type Task } from '../board/tasks';
import { notebook, touched } from '../notebook';
import { alerts, finish, saveReminder } from './schedule';

/** An alert that belongs to a line in a note is known by its id. Its title says which line. */
const sign = 'task-';
export const ofTask = (r: Reminder) => r.id.startsWith(sign) && !!r.note;
const waiting = (note: string) => alerts.value.filter((r) => ofTask(r) && r.note === note && r.state !== 'done');

export function remindTask(task: Task) {
  return saveReminder({
    id: sign + crypto.randomUUID(),
    title: task.title.slice(0, 240),
    date: task.date,
    time: task.time || null,
    repeat: task.repeat,
    zone: Intl.DateTimeFormat().resolvedOptions().timeZone,
    note: task.note,
    state: 'waiting',
    laterUntil: null,
    shown: [],
  });
}
/** After a note was saved its alerts follow the lines they belong to, wherever those were ticked or moved. */
export async function matchTasks(note: NoteFile, renamed?: { from: string; to: string }) {
  const own = waiting(note.id);
  if (!own.length) return;
  const tasks = readTasks(note);
  for (const r of own) {
    const title = renamed?.from.slice(0, 240) === r.title ? renamed.to.trim().slice(0, 240) : r.title;
    const same = tasks.filter((t) => t.title.slice(0, 240) === title);
    // Without its line nobody knows what became of the task. An alert too many is better than one too few.
    if (!same.length) continue;
    const open = same.filter((t) => t.column !== 'Done' && t.date);
    if (!open.length) await finish({ ...r, repeat: 'once' });
    else {
      const next = open.find((t) => t.date === r.date && t.time === (r.time ?? '')) ?? open[0]!;
      // A repeated alert goes on by itself. Only a line that says something else moves it.
      if (title !== r.title || next.date !== r.date || next.time !== (r.time ?? '') || next.repeat !== r.repeat)
        await saveReminder({ ...r, title, date: next.date, time: next.time || null, repeat: next.repeat });
    }
  }
}
/** Done on an alert ticks its line too, because both are one thing. */
export async function finishBoth(r: Reminder) {
  if (ofTask(r)) {
    const note = await notebook<NoteFile>({ act: 'read', id: r.note! }).catch(() => undefined);
    const task = note && readTasks(note).find((t) => t.column !== 'Done' && t.title.slice(0, 240) === r.title);
    if (note && task) {
      const saved = await notebook<NoteFile>({ act: 'save', note: update(note, task, { column: 'Done' }) });
      touched.value++;
      return matchTasks(saved);
    }
  }
  return finish(r);
}
