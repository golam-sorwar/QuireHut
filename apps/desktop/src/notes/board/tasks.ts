import type { NoteFile } from '@/bindings/NoteFile';
import type { RepeatRule } from '@/bindings/RepeatRule';
import { Fence } from '../code';
import { nextDates } from '../dates';

export const columns = ['To do', 'Doing', 'Done'] as const;
export type Column = (typeof columns)[number];
export type Priority = 'low' | 'normal' | 'high';
export interface Entry {
  title: string;
  date: string;
  time: string;
  priority: Priority;
  repeat: RepeatRule;
  column: Column;
}
export interface Task extends Entry {
  key: string;
  note: string;
  source: string;
  revision: string;
  line: string;
  offset: number;
  end: number;
  depth: number;
  total: number;
  completed: number;
  anchor: number;
}
export const today = (now = new Date()) =>
  [now.getFullYear(), String(now.getMonth() + 1).padStart(2, '0'), String(now.getDate()).padStart(2, '0')].join('-');
export const shift = (date: string, days: number) => new Date(Date.parse(date) + days * 86400000).toISOString().slice(0, 10);
export function valid(date: string) {
  return /^\d{4}-\d{2}-\d{2}$/.test(date) && Number.isFinite(Date.parse(date)) && shift(date, 0) === date;
}
export const blank = (date = '', column: Column = 'To do'): Entry => ({
  title: '',
  date,
  time: '',
  priority: 'normal',
  repeat: 'once',
  column,
});
export function taskLine(item: Entry, anchor = 0) {
  if (!item.title.trim() || /[\r\n]/.test(item.title)) throw new Error('Write the task on one line.');
  if (item.date && !valid(item.date)) throw new Error('Choose a valid date.');
  if (item.time && !/^(?:[01]\d|2[0-3]):[0-5]\d$/.test(item.time)) throw new Error('Choose a valid time.');
  if ((item.time || item.repeat !== 'once') && !item.date) throw new Error('Choose a date for this task.');
  const repeat = item.repeat === 'once' ? '' : '@' + item.repeat + (anchor && item.repeat === 'monthly' ? ':' + anchor : '');
  return [
    item.column === 'Done' ? '- [x]' : '- [ ]',
    item.title.trim(),
    item.date,
    item.time,
    item.priority !== 'normal' && '!' + item.priority,
    item.column === 'Doing' && '@doing',
    repeat,
  ]
    .filter(Boolean)
    .join(' ');
}

const check = /^(\s*(?:[-*+]|\d+[.)])\s+)\[([ xX])\]\s+(.+)$/;
const when = /(?:^|\s)(?:📅\s*)?(\d{4}-\d{2}-\d{2})(?:[ T]((?:[01]\d|2[0-3]):[0-5]\d))?(?=\s|$)/;
const repeat = /(?:^|\s)@(daily|weekdays|weekly|monthly)(?::([12]?\d|3[01]))?(?=\s|$)/;
const priority = /(?:^|\s)!(high|low)(?=\s|$)/;
const doing = /(?:^|\s)@doing(?=\s|$)/;
export function readTasks(note: Pick<NoteFile, 'id' | 'title' | 'text' | 'revision'>) {
  const result: Task[] = [];
  const stack: { indent: number; task: Task }[] = [];
  const fence = new Fence();
  for (const row of note.text.matchAll(/[^\n\r]+/g)) {
    const line = row[0];
    if (fence.holds(line)) continue;
    const match = check.exec(line);
    if (!match) continue;
    const text = match[3]!,
      date = when.exec(text),
      due = date && valid(date[1]!) ? date : null;
    const rule = repeat.exec(text);
    const title = (due ? text.replace(when, '') : text).replace(doing, '').replace(priority, '').replace(repeat, '').trim();
    const indent = line.search(/\S/);
    while (stack.length && stack.at(-1)!.indent >= indent) stack.pop();
    const column = match[2] !== ' ' ? 'Done' : doing.test(text) ? 'Doing' : 'To do';
    const offset = row.index;
    const task: Task = {
      key: note.id + '-' + offset,
      note: note.id,
      source: note.title.trim() || 'Untitled',
      revision: note.revision,
      line,
      offset,
      end: offset + line.length,
      depth: stack.length,
      total: 0,
      completed: 0,
      title: title || 'Untitled task',
      date: due?.[1] ?? '',
      time: due?.[2] ?? '',
      column,
      priority: (priority.exec(text)?.[1] as Priority) || 'normal',
      repeat: due && rule ? (rule[1] as RepeatRule) : 'once',
      anchor: Number(rule?.[2] || 0),
    };
    if (stack.length) {
      const parent = stack.at(-1)!.task;
      parent.total++;
      if (column === 'Done') parent.completed++;
    }
    stack.push({ indent, task });
    result.push(task);
  }
  return result;
}
export function following(task: Task) {
  if (task.repeat === 'monthly') {
    const when = new Date(task.date),
      anchor = task.anchor || when.getUTCDate();
    const next = new Date(Date.UTC(when.getUTCFullYear(), when.getUTCMonth() + 2, 0));
    next.setUTCDate(Math.min(anchor, next.getUTCDate()));
    return { date: next.toISOString().slice(0, 10), anchor };
  }
  return { date: nextDates({ date: task.date, repeat: task.repeat, time: null, zone: 'UTC' }, task.date, 1)[0]!, anchor: 0 };
}
/** The line for the next date of a task that repeats. Ticking it anywhere puts this one below it. */
export function nextLine(line: string, task = readTasks({ text: line, title: '', id: '', revision: '' })[0]): string | null {
  if (!task?.date || task.repeat === 'once') return null;
  const next = following(task);
  return check.exec(line)![1]! + taskLine({ ...task, date: next.date, column: 'To do' }, next.anchor).slice(2);
}
export function update(note: NoteFile, task: Task, changes: Partial<Entry>) {
  if (task.note !== note.id || task.revision !== note.revision || note.text.slice(task.offset, task.end) !== task.line)
    throw new Error('This note changed. Refresh the board and try again.');
  const next = { ...task, ...changes };
  const prefix = check.exec(task.line)![1]!;
  let line = task.line;
  if (
    changes.title !== undefined ||
    changes.time !== undefined ||
    changes.priority !== undefined ||
    changes.repeat !== undefined
  ) {
    line = prefix + taskLine(next, next.date === task.date ? task.anchor : 0).slice(2);
  } else {
    if (changes.date && next.date !== task.date) {
      if (!valid(changes.date)) throw new Error('Choose a valid date.');
      line = task.date ? line.replace(when, (s) => s.replace(task.date, next.date)) : line + ' ' + next.date;
      if (task.anchor) line = line.replace(repeat, ' @monthly');
    }
    if (changes.column && task.column !== next.column) {
      line = line.replace(/\[([ xX])\]/, next.column === 'Done' ? '[x]' : '[ ]').replace(doing, '');
      if (next.column === 'Doing') line += ' @doing';
    }
  }
  const before = note.text.slice(0, task.offset),
    end = lineEnd(note.text);
  let after = note.text.slice(task.end);
  if ((task.column === 'Done') !== (next.column === 'Done')) {
    const added = nextLine(line);
    if (added && next.column === 'Done') line += end + added;
    // Opened again, a task takes back the next one that its tick made, as long as nobody changed that.
    else if (added && (after + end).startsWith(end + added + end)) after = after.slice(end.length + added.length);
  }
  return { ...note, text: before + line + after };
}
export const lineEnd = (text: string) => text.match(/\r\n|\n|\r/)?.[0] ?? '\n';
export const byDate = (a: Task, b: Task) => a.date.localeCompare(b.date) || a.time.localeCompare(b.time);
export function groups(tasks: Task[], now: string) {
  const tomorrow = shift(now, 1);
  const result = ['Overdue', 'Today', 'Tomorrow', 'Later'].map((name) => ({ name, tasks: [] as Task[] }));
  for (const task of tasks.filter((t) => t.date && t.column !== 'Done').sort(byDate)) {
    result[task.date < now ? 0 : task.date === now ? 1 : task.date === tomorrow ? 2 : 3]!.tasks.push(task);
  }
  return result;
}
